use super::{Dispatch, Layout, Network, outage_flows};

/// A rank-one update is a sufficient witness only. Return to the elastic LP
/// for bridges, DC outages, ill-conditioned cases and all violated limits.
#[derive(Default)]
pub(super) struct Screen {
    ids: Vec<usize>,
    angle: Vec<f64>,
    factors: Vec<f64>,
    flows: Vec<f64>,
    delta: Vec<f64>,
}

impl Screen {
    pub fn new(n: &Network, d: &Layout, x: &[f64]) -> Self {
        let mut screen = Self::default();
        let size = n.buses - 1;
        let m = n.lines.len();
        // Bound dense work space. Larger or disconnected grids keep exact LP checks.
        if !n.n1 || size == 0 || size > 1024 || m > 2048 {
            return screen;
        }
        let ac: Vec<_> = n
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.b.filter(|_| d.active(n, i, x)).map(|b| (i, l, b)))
            .collect();
        if ac.len() <= size {
            return screen;
        }
        let mut lower = vec![0.; size * size];
        for &(_, l, b) in &ac {
            for (i, j) in [(l.from, l.to), (l.to, l.from)] {
                if i != 0 {
                    lower[(i - 1) * size + i - 1] += b;
                    if j != 0 {
                        lower[(i - 1) * size + j - 1] -= b;
                    }
                }
            }
        }
        // Ground bus zero and factor the intact weighted Laplacian once.
        for i in 0..size {
            for j in 0..=i {
                let mut a = lower[i * size + j];
                for k in 0..j {
                    a -= lower[i * size + k] * lower[j * size + k];
                }
                lower[i * size + j] = if i == j {
                    if a <= 1e-10 * lower[i * size + i] {
                        return screen;
                    }
                    a.sqrt()
                } else {
                    a / lower[j * size + j]
                };
            }
        }
        let mut v = vec![0.; n.buses];
        for &(id, line, b) in &ac {
            v.fill(0.);
            if line.from != 0 {
                v[line.from] = 1.;
            }
            if line.to != 0 {
                v[line.to] = -1.;
            }
            for i in 0..size {
                let mut rhs = v[i + 1];
                for j in 0..i {
                    rhs -= lower[i * size + j] * v[j + 1];
                }
                v[i + 1] = rhs / lower[i * size + i];
            }
            for i in (0..size).rev() {
                let mut rhs = v[i + 1];
                for j in i + 1..size {
                    rhs -= lower[j * size + i] * v[j + 1];
                }
                v[i + 1] = rhs / lower[i * size + i];
            }
            let denom = 1. - b * (v[line.from] - v[line.to]);
            if denom <= 1e-8 || !denom.is_finite() {
                continue;
            }
            screen.ids.push(id);
            screen.angle.extend(v.iter().map(|a| a / denom));
            let start = screen.factors.len();
            screen.factors.resize(start + m, 0.);
            for &(k, l, slope) in &ac {
                screen.factors[start + k] = if k == id {
                    -1.
                } else {
                    slope * (v[l.from] - v[l.to]) / denom
                };
            }
        }
        screen.flows.resize(screen.factors.len(), 0.);
        screen.delta.resize(n.buses, 0.);
        screen
    }

    pub fn certify(&mut self, n: &Network, base: &Dispatch, passed: &mut [bool]) {
        passed.fill(false);
        if self.ids.is_empty() {
            return;
        }
        outage_flows(&base.flows, &self.ids, &self.factors, &mut self.flows);
        for (r, &id) in self.ids.iter().enumerate() {
            let v = &self.angle[r * n.buses..][..n.buses];
            let lost = base.flows[id];
            if !v
                .iter()
                .zip(&base.angles)
                .all(|(a, t)| (t + lost * a).abs() <= n.angle)
            {
                continue;
            }
            self.delta.fill(0.);
            let flows = &self.flows[r * n.lines.len()..][..n.lines.len()];
            let ok = n
                .lines
                .iter()
                .zip(flows)
                .zip(&base.flows)
                .all(|((l, &f), old)| {
                    self.delta[l.from] += f - old;
                    self.delta[l.to] -= f - old;
                    f.abs() <= l.mw
                });
            passed[id] = ok && self.delta.iter().all(|a| a.abs() < 1e-9);
        }
    }
}
