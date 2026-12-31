use super::{Dispatch, Layout, Network};
use nalgebra::DMatrix;

/// One topology at a time. A failed certificate always goes to the elastic LP.
#[derive(Default)]
pub(super) struct Screen {
    topology: Option<Vec<f64>>,
    ids: Vec<usize>,
    angle: Vec<f64>,
    factors: Vec<f64>,
    active_ac: Vec<bool>,
    delta: Vec<f64>,
}

fn root(parent: &[usize], mut i: usize) -> usize {
    while parent[i] != i {
        i = parent[i];
    }
    i
}

impl Screen {
    pub fn prepare(&mut self, n: &Network, d: &Layout, x: &[f64]) {
        let status = &x[..d.candidates.len()];
        if !n.n1 || self.topology.as_deref() == Some(status) {
            return;
        }
        *self = Self::default();
        self.topology = Some(status.to_vec());
        let m = n.lines.len();
        if n.buses > 1025 || m > 2048 {
            return;
        }
        // Each AC component has a null direction, even when joined by DC arcs.
        let mut parent: Vec<_> = (0..n.buses).collect();
        self.active_ac = n
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| l.b.is_some() && d.active(n, i, x))
            .collect();
        let ac: Vec<_> = n
            .lines
            .iter()
            .enumerate()
            .filter(|(i, _)| self.active_ac[*i])
            .collect();
        for &(_, l) in &ac {
            let a = root(&parent, l.from);
            let b = root(&parent, l.to);
            parent[a.max(b)] = a.min(b);
        }
        let mut size = 0;
        let free: Vec<_> = parent
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                (i != p).then(|| {
                    size += 1;
                    size - 1
                })
            })
            .collect();
        if size == 0 || ac.len() <= size {
            return;
        }
        let mut lap = DMatrix::<f64>::zeros(size, size);
        let mut rhs = DMatrix::<f64>::zeros(size, ac.len());
        for (col, &(_, l)) in ac.iter().enumerate() {
            let b = l.b.unwrap();
            for (i, j, sign) in [(l.from, l.to, 1.), (l.to, l.from, -1.)] {
                if let Some(r) = free[i] {
                    lap[(r, r)] += b;
                    rhs[(r, col)] = sign;
                    if let Some(c) = free[j] {
                        lap[(r, c)] -= b;
                    }
                }
            }
        }
        let scale = lap.diagonal().max();
        if let Some(chol) = lap.clone().cholesky().filter(|c| {
            c.l_dirty()
                .diagonal()
                .iter()
                .all(|&v| v * v > scale * 1e-10)
        }) {
            chol.solve_mut(&mut rhs);
        } else {
            let qr = lap.col_piv_qr();
            if qr
                .r()
                .diagonal()
                .iter()
                .any(|v| v.abs() <= scale * size as f64 * f64::EPSILON)
                || !qr.solve_mut(&mut rhs)
            {
                return;
            }
        }
        for (col, &(id, l)) in ac.iter().enumerate() {
            let v = |bus: usize| free[bus].map_or(0., |r| rhs[(r, col)]);
            let denom = 1. - l.b.unwrap() * (v(l.from) - v(l.to));
            if denom <= 1e-8 || !denom.is_finite() {
                continue;
            }
            self.ids.push(id);
            self.angle.extend((0..n.buses).map(|i| v(i) / denom));
            let start = self.factors.len();
            self.factors.resize(start + m, 0.);
            for &(k, edge) in &ac {
                self.factors[start + k] = if k == id {
                    -1.
                } else {
                    edge.b.unwrap() * (v(edge.from) - v(edge.to)) / denom
                };
            }
        }
        self.delta.resize(n.buses, 0.);
    }

    pub fn certify(&mut self, n: &Network, base: &Dispatch, passed: &mut [bool]) {
        passed.fill(false);
        for (r, &id) in self.ids.iter().enumerate() {
            let lost = base.flows[id];
            if lost == 0. {
                continue;
            }
            let v = &self.angle[r * n.buses..][..n.buses];
            let theta = |i: usize| base.angles[i] + lost * v[i];
            if !(0..n.buses).all(|i| theta(i).abs() <= n.angle) {
                continue;
            }
            self.delta.fill(0.);
            let row = &self.factors[r * n.lines.len()..];
            let ok = n.lines.iter().enumerate().all(|(k, l)| {
                let old = base.flows[k];
                let f = old + lost * row[k];
                if !f.is_finite() || f.abs() > l.mw {
                    return false;
                }
                if k != id && self.active_ac[k] {
                    let b = l.b.unwrap();
                    let residual = f - b * (theta(l.from) - theta(l.to));
                    if !residual.is_finite() || residual.abs() > b * l.shift + 1e-8 {
                        return false;
                    }
                }
                self.delta[l.from] += f - old;
                self.delta[l.to] -= f - old;
                true
            });
            passed[id] = ok && self.delta.iter().all(|a| a.abs() < 1e-9);
        }
    }
}
