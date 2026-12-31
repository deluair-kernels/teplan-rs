//! Lossless, bounded-angle transmission expansion with corrective security.
mod profile;
mod screen;
use highs::{Col, HighsModelStatus, Model, RowProblem, Sense};
pub use profile::Profile;
use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-7;
type Result<T> = std::result::Result<T, String>;

/// Fixed-injection post-outage flows. Each row of factors is one non-islanding
/// outage, including -1 on the failed line. Supply only finite factors.
pub fn outage_flows(base: &[f64], outages: &[usize], factors: &[f64], out: &mut [f64]) {
    assert!(!base.is_empty());
    assert_eq!(factors.len(), base.len() * outages.len());
    assert_eq!(out.len(), factors.len());
    for ((row, dst), &k) in factors
        .chunks_exact(base.len())
        .zip(out.chunks_exact_mut(base.len()))
        .zip(outages)
    {
        let lost = base[k];
        for ((y, &x), &a) in dst.iter_mut().zip(base).zip(row) {
            *y = x + lost * a;
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub buses: usize,
    pub angle: f64,
    pub n1: bool,
    pub lines: Vec<Line>,
    pub generators: Vec<Generator>,
    #[serde(default)]
    pub firm: Vec<Firm>,
    pub stages: Vec<Stage>,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub from: usize,
    pub to: usize,
    pub mw: f64,
    /// MW/radian. Absent on controllable HVDC arcs.
    pub b: Option<f64>,
    #[serde(default)]
    pub shift: f64,
    /// Present on candidates only, in stage order.
    pub cost: Option<Vec<f64>>,
    pub replaces: Option<usize>,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Generator {
    pub bus: usize,
    pub marginal: f64,
    pub renewable: bool,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Firm {
    pub bus: usize,
    pub mw: f64,
    pub rental: f64,
    pub marginal: f64,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub discount: f64,
    pub snapshots: Vec<Snapshot>,
}
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub hours: f64,
    pub load: Vec<f64>,
    pub available: Vec<f64>,
}

#[derive(Serialize, Debug)]
pub struct Dispatch {
    pub generation: Vec<f64>,
    pub firm_generation: Vec<f64>,
    pub flows: Vec<f64>,
    pub angles: Vec<f64>,
    pub prices: Vec<f64>,
    pub cost_per_hour: f64,
}
#[derive(Serialize, Debug)]
pub struct Period {
    pub active_candidates: Vec<usize>,
    pub firm_mw: Vec<f64>,
    pub snapshot_hours: Vec<f64>,
    pub dispatch: Vec<Dispatch>,
    pub outages_checked: usize,
    pub certified_without_lp: usize,
    pub certified_by_scaling: usize,
}
#[derive(Serialize, Debug)]
pub struct Plan {
    pub stages: Vec<Period>,
    pub investment: f64,
    pub production: f64,
    pub nodal_apc: Vec<f64>,
    pub capacity: f64,
    pub curtailed_mwh: f64,
    pub total: f64,
    pub lower_bound: f64,
    pub iterations: usize,
    pub optimality_cuts: usize,
    pub feasibility_cuts: usize,
    pub security_cuts: usize,
}
#[derive(Serialize, Debug)]
pub struct Benefits {
    pub apc_savings: f64,
    pub nodal_apc_savings: Vec<f64>,
    pub curtailment_reduction_mwh: f64,
    pub capacity_deferral: f64,
    pub net: f64,
    pub benefit_cost: Option<f64>,
}
#[derive(Serialize, Debug)]
pub struct Study {
    pub plan: Plan,
    pub baseline: Option<Plan>,
    pub benefits: Option<Benefits>,
}

fn positive(x: f64) -> bool {
    x > 0. && x < 1e20
}
fn nonnegative(x: f64) -> bool {
    (0.0..1e20).contains(&x)
}

impl Line {
    fn angle_span(&self, angle: f64) -> f64 {
        if self.from == 0 || self.to == 0 {
            angle
        } else {
            2. * angle
        }
    }
}

impl Network {
    fn validate(&self) -> Result<()> {
        if self.buses == 0 || !positive(self.angle) || self.stages.is_empty() {
            return Err("expected buses, positive angle bound and stages".into());
        }
        for (i, l) in self.lines.iter().enumerate() {
            if l.from >= self.buses
                || l.to >= self.buses
                || l.from == l.to
                || !(1e-9 < l.mw && l.mw < 1e15)
                || !nonnegative(l.shift)
                || l.b.is_some_and(|b| {
                    let m = l.angle_span(self.angle) * b;
                    let shift = b * l.shift;
                    !(1e-9 < b && b < 1e15 && 1e-9 < m && m < 1e15 && shift < 1e15)
                })
                || (l.b.is_none() && l.shift != 0.)
                || l.cost.as_ref().is_some_and(|c| {
                    c.len() != self.stages.len()
                        || !c.iter().zip(&self.stages).all(|(&v, p)| {
                            nonnegative(v)
                                && nonnegative(v * p.discount)
                                && (v == 0. || v * p.discount > 0.)
                        })
                })
                || l.replaces.is_some_and(|r| {
                    l.cost.is_none()
                        || self.lines.get(r).is_none_or(|old| {
                            old.cost.is_some()
                                || !((old.from == l.from && old.to == l.to)
                                    || (old.to == l.from && old.from == l.to))
                        })
                })
            {
                return Err(format!("invalid line {i}"));
            }
        }
        if self
            .generators
            .iter()
            .any(|g| g.bus >= self.buses || !nonnegative(g.marginal))
            || self.firm.iter().any(|g| {
                g.bus >= self.buses
                    || !positive(g.mw)
                    || !positive(g.rental)
                    || !nonnegative(g.marginal)
            })
        {
            return Err("invalid generation or firm capacity".into());
        }
        for (s, p) in self.stages.iter().enumerate() {
            if !positive(p.discount)
                || self.firm.iter().any(|g| !positive(g.rental * p.discount))
                || p.snapshots.is_empty()
                || p.snapshots.iter().any(|h| {
                    !positive(h.hours)
                        || !positive(h.hours * p.discount)
                        || h.load.len() != self.buses
                        || h.available.len() != self.generators.len()
                        || !h.load.iter().chain(&h.available).copied().all(nonnegative)
                })
            {
                return Err(format!("invalid stage {s}"));
            }
        }
        Ok(())
    }

    pub fn study(&self) -> Result<Study> {
        let plan = self.optimize(true)?.ok_or("no feasible expansion")?;
        let baseline = self.optimize(false)?;
        let benefits = baseline.as_ref().map(|b| {
            let apc_savings = b.production - plan.production;
            let capacity_deferral = b.capacity - plan.capacity;
            Benefits {
                nodal_apc_savings: b
                    .nodal_apc
                    .iter()
                    .zip(&plan.nodal_apc)
                    .map(|(a, b)| a - b)
                    .collect(),
                apc_savings,
                capacity_deferral,
                curtailment_reduction_mwh: b.curtailed_mwh - plan.curtailed_mwh,
                net: b.total - plan.total,
                benefit_cost: (plan.investment > 0.)
                    .then(|| (apc_savings + capacity_deferral) / plan.investment),
            }
        });
        Ok(Study {
            plan,
            baseline,
            benefits,
        })
    }
}

impl Snapshot {
    // With zero minimum output, scaling the entire corrective solution
    // preserves balance and KVL, and weakens every symmetric limit.
    fn covered_by(&self, secure: &Self) -> bool {
        let Some((i, &peak)) = secure
            .load
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .filter(|(_, v)| **v > 0.)
        else {
            return false;
        };
        let scale = self.load[i] / peak;
        scale <= 1.
            && self
                .load
                .iter()
                .zip(&secure.load)
                .map(|(v, w)| (v - scale * w).abs())
                .sum::<f64>()
                <= 1e-10
            && self
                .available
                .iter()
                .zip(&secure.available)
                .all(|(v, w)| *v >= scale * w)
    }
}

struct Point {
    x: Vec<f64>,
    eta: Vec<f64>,
}
struct Recourse {
    value: f64,
    gradient: Vec<f64>,
    dispatch: Option<Dispatch>,
}

fn configure(p: RowProblem, mip: bool) -> Result<Model> {
    let mut m = p
        .try_optimise(Sense::Minimise)
        .map_err(|e| format!("invalid model {e:?}"))?;
    m.make_quiet();
    m.set_option("primal_feasibility_tolerance", 1e-9);
    m.set_option("dual_feasibility_tolerance", 1e-9);
    if mip {
        m.set_option("mip_rel_gap", 0.);
        m.set_option("mip_abs_gap", 0.);
        m.set_option("mip_feasibility_tolerance", 1e-9);
    }
    Ok(m)
}

fn solve(m: Model) -> Result<Option<highs::SolvedModel>> {
    let sol = m.try_solve().map_err(|e| format!("solver failure {e:?}"))?;
    match sol.status() {
        HighsModelStatus::Optimal if sol.objective_value().is_finite() => Ok(Some(sol)),
        HighsModelStatus::Infeasible => Ok(None),
        status => Err(format!("unexpected solver status {status:?}")),
    }
}

struct Layout {
    candidates: Vec<usize>,
    switches: Vec<Vec<(usize, f64)>>,
}
impl Layout {
    fn new(n: &Network) -> Self {
        let candidates: Vec<_> = n
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.cost.as_ref().map(|_| i))
            .collect();
        let mut switches = vec![vec![]; n.lines.len()];
        for (j, &i) in candidates.iter().enumerate() {
            switches[i].push((j, 1.));
            if let Some(r) = n.lines[i].replaces {
                switches[r].push((j, -1.));
            }
        }
        Self {
            candidates,
            switches,
        }
    }
    fn active(&self, n: &Network, i: usize, x: &[f64]) -> bool {
        let z = if n.lines[i].cost.is_none() { 1. } else { 0. };
        z + self.switches[i].iter().map(|&(j, a)| x[j] * a).sum::<f64>() > 0.5
    }
}

impl Network {
    // Fix master copies by equality rows. Their duals are subgradients even
    // for absent edges, whose thermal and KVL rows must remain in the LP.
    fn operate(
        &self,
        d: &Layout,
        h: &Snapshot,
        x: &[f64],
        outage: Option<usize>,
        phase_one: bool,
    ) -> Result<Recourse> {
        let mut p = RowProblem::new();
        let mut balance = vec![Vec::new(); self.buses];
        let vars: Vec<_> = x
            .iter()
            .map(|&v| {
                let c = p.add_column::<f64, _>(0., ..);
                p.add_row(v..=v, [(c, 1.)]);
                c
            })
            .collect();
        let theta: Vec<_> = (0..self.buses)
            .map(|i| {
                let a = if i == 0 { 0. } else { self.angle };
                p.add_column(0., -a..=a)
            })
            .collect();
        let gen_cols: Vec<_> = self
            .generators
            .iter()
            .zip(&h.available)
            .map(|(g, &mw)| {
                let c = p.add_column(if phase_one { 0. } else { g.marginal }, 0.0..=mw);
                balance[g.bus].push((c, 1.));
                c
            })
            .collect();
        let firm: Vec<_> = self
            .firm
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let c = p.add_column(if phase_one { 0. } else { g.marginal }, 0..);
                p.add_row(..=0., [(c, 1.), (vars[d.candidates.len() + i], -1.)]);
                balance[g.bus].push((c, 1.));
                c
            })
            .collect();
        let mut flows = Vec::with_capacity(self.lines.len());
        for (i, l) in self.lines.iter().enumerate() {
            if Some(i) == outage {
                flows.push(None);
                continue;
            }
            let f = p.add_column::<f64, _>(0., ..);
            flows.push(Some(f));
            balance[l.from].push((f, -1.));
            balance[l.to].push((f, 1.));
            let fixed = if l.cost.is_none() { 1. } else { 0. };
            let terms = |a: f64| {
                d.switches[i]
                    .iter()
                    .map(move |&(j, v)| (j, a * v))
                    .map(|(j, v)| (vars[j], v))
            };
            for sign in [-1., 1.] {
                p.add_row(..=l.mw * fixed, [(f, sign)].into_iter().chain(terms(-l.mw)));
            }
            if let Some(b) = l.b {
                let m = l.angle_span(self.angle) * b;
                let shift = b * l.shift;
                for sign in [-1., 1.] {
                    p.add_row(
                        ..=m * (1. - fixed) + shift * fixed,
                        [
                            (f, sign),
                            (theta[l.from], -sign * b),
                            (theta[l.to], sign * b),
                        ]
                        .into_iter()
                        .chain(terms(m - shift)),
                    );
                }
            }
        }
        let offset = p.num_rows();
        for (mut row, &load) in balance.into_iter().zip(&h.load) {
            if phase_one && load > 0. {
                row.push((p.add_column(1., 0.0..=load), 1.));
            }
            p.add_row(load..=load, row);
        }
        let Some(sol) = solve(configure(p, false)?)? else {
            if phase_one {
                return Err("infeasible elastic dispatch".into());
            }
            return self.operate(d, h, x, outage, true);
        };
        let value = sol.objective_value();
        let y = sol.get_solution();
        if !y
            .columns()
            .iter()
            .chain(y.dual_rows())
            .all(|v| v.is_finite())
        {
            return Err("nonfinite dispatch solution".into());
        }
        let read = |cols: &[Col]| cols.iter().map(|&c| y[c]).collect();
        let dispatch = (!phase_one).then(|| Dispatch {
            generation: read(&gen_cols),
            firm_generation: read(&firm),
            flows: flows.iter().map(|f| f.map_or(0., |c| y[c])).collect(),
            angles: read(&theta),
            prices: y.dual_rows()[offset..].to_vec(),
            cost_per_hour: value,
        });
        Ok(Recourse {
            value,
            gradient: y.dual_rows()[..x.len()].to_vec(),
            dispatch,
        })
    }
}

struct Columns {
    x: Vec<Col>,
    eta: Vec<Col>,
}

impl Recourse {
    fn cut(&self, p: &mut Model, c: &Columns, x: &[f64], eta: Option<Col>) -> Result<()> {
        let rhs = self.gradient.iter().zip(x).map(|(g, v)| g * v).sum::<f64>() - self.value;
        if !nonnegative(rhs.abs()) || self.gradient.iter().any(|v| v.abs() >= 1e15) {
            return Err("rescale model: cut exceeds solver limits".into());
        }
        p.try_add_row(
            ..=rhs,
            c.x.iter()
                .copied()
                .zip(self.gradient.iter().copied())
                .filter(|&(_, g)| g != 0.)
                .chain(eta.map(|v| (v, -1.))),
        )
        .map_err(|e| format!("invalid Benders cut {e:?}"))?;
        Ok(())
    }
}

impl Network {
    fn master(&self, d: &Layout, expand: bool) -> (RowProblem, Vec<Columns>) {
        let mut p = RowProblem::new();
        let mut stages: Vec<Columns> = Vec::new();
        for (s, period) in self.stages.iter().enumerate() {
            let mut x = Vec::new();
            for (j, &i) in d.candidates.iter().enumerate() {
                let cost = self.lines[i].cost.as_ref().unwrap();
                // Telescope discounted payments to charge only the first build.
                let price = period.discount * cost[s]
                    - self
                        .stages
                        .get(s + 1)
                        .map_or(0., |next| next.discount * cost[s + 1]);
                let v = p.add_integer_column(price, 0..=i32::from(expand));
                if s > 0 {
                    p.add_row(0.., [(v, 1.), (stages[s - 1].x[j], -1.)]);
                }
                x.push(v);
            }
            for group in &d.switches {
                if group.len() > 1 {
                    p.add_row(..=1, group.iter().map(|&(j, _)| (x[j], 1.)));
                }
            }
            x.extend(
                self.firm
                    .iter()
                    .map(|g| p.add_column(period.discount * g.rental, 0.0..=g.mw)),
            );
            let eta = period
                .snapshots
                .iter()
                .map(|h| p.add_column(period.discount * h.hours, 0..))
                .collect();
            stages.push(Columns { x, eta });
        }
        (p, stages)
    }

    /// Returns None only when the master proves infeasibility.
    pub fn optimize(&self, expand: bool) -> Result<Option<Plan>> {
        self.validate()?;
        let d = Layout::new(self);
        let k = d.candidates.len();
        let (problem, cols) = self.master(&d, expand);
        let mut master = configure(problem, true)?;
        let mut screen = screen::Screen::default();
        let mut passed = vec![false; self.lines.len()];
        let (mut optimality_cuts, mut feasibility_cuts, mut security_cuts) = (0, 0, 0);
        for iterations in 1..=10000 {
            let Some(sol) = solve(master)? else {
                return Ok(None);
            };
            let y = sol.get_solution();
            let mut plan = Plan {
                stages: vec![],
                investment: 0.,
                production: 0.,
                nodal_apc: vec![0.; self.buses],
                capacity: 0.,
                curtailed_mwh: 0.,
                total: 0.,
                lower_bound: sol.objective_value(),
                iterations,
                optimality_cuts,
                feasibility_cuts,
                security_cuts,
            };
            master = sol.into();
            let before = master.num_rows();
            for (s, (period, c)) in self.stages.iter().zip(&cols).enumerate() {
                let point = Point {
                    x: c.x
                        .iter()
                        .enumerate()
                        .map(|(j, &v)| if j < k { y[v].round() } else { y[v].max(0.) })
                        .collect(),
                    eta: c.eta.iter().map(|&v| y[v]).collect(),
                };
                let x = &point.x;
                let mut stage = Period {
                    active_candidates: vec![],
                    firm_mw: x[k..].to_vec(),
                    snapshot_hours: period.snapshots.iter().map(|h| h.hours).collect(),
                    dispatch: Vec::with_capacity(period.snapshots.len()),
                    outages_checked: 0,
                    certified_without_lp: 0,
                    certified_by_scaling: 0,
                };
                for (j, &i) in d.candidates.iter().enumerate() {
                    if x[j] > 0.5 {
                        stage.active_candidates.push(i);
                        if s == 0 || y[cols[s - 1].x[j]] < 0.5 {
                            plan.investment +=
                                period.discount * self.lines[i].cost.as_ref().unwrap()[s];
                        }
                    }
                }
                plan.capacity += period.discount
                    * self
                        .firm
                        .iter()
                        .zip(&stage.firm_mw)
                        .map(|(g, v)| g.rental * v)
                        .sum::<f64>();
                screen.prepare(self, &d, x);
                let mut witness: Option<&Snapshot> = None;
                let active = if self.n1 {
                    (0..self.lines.len())
                        .filter(|&i| d.active(self, i, x))
                        .count()
                } else {
                    0
                };
                // Load-duration profiles put the peak last. Restore input order below.
                for (t, h) in period.snapshots.iter().enumerate().rev() {
                    let base = self.operate(&d, h, x, None, false)?;
                    if base.dispatch.is_none() {
                        base.cut(&mut master, c, x, None)?;
                        feasibility_cuts += 1;
                        continue;
                    }
                    if base.value > point.eta[t] + EPS {
                        base.cut(&mut master, c, x, Some(c.eta[t]))?;
                        optimality_cuts += 1;
                    }
                    let dispatch = base.dispatch.unwrap();
                    let weight = period.discount * h.hours;
                    plan.production += weight * base.value;
                    for ((apc, price), load) in
                        plan.nodal_apc.iter_mut().zip(&dispatch.prices).zip(&h.load)
                    {
                        *apc += weight * price * load;
                    }
                    for (g, mw) in self.firm.iter().zip(&dispatch.firm_generation) {
                        plan.nodal_apc[g.bus] +=
                            weight * mw * (g.marginal - dispatch.prices[g.bus]);
                    }
                    for (j, g) in self.generators.iter().enumerate() {
                        plan.nodal_apc[g.bus] +=
                            weight * dispatch.generation[j] * (g.marginal - dispatch.prices[g.bus]);
                        if g.renewable {
                            plan.curtailed_mwh +=
                                h.hours * (h.available[j] - dispatch.generation[j]).max(0.);
                        }
                    }
                    if witness.is_some_and(|prior| h.covered_by(prior)) {
                        stage.outages_checked += active;
                        stage.certified_without_lp += active;
                        stage.certified_by_scaling += active;
                    } else if self.n1 {
                        let mut secure = true;
                        screen.certify(self, &dispatch, &mut passed);
                        for (i, &flow) in dispatch.flows.iter().enumerate() {
                            if !d.active(self, i, x) {
                                continue;
                            }
                            stage.outages_checked += 1;
                            // The intact dispatch itself certifies a zero-flow removal.
                            if flow == 0. || passed[i] {
                                stage.certified_without_lp += 1;
                                continue;
                            }
                            let check = self.operate(&d, h, x, Some(i), true)?;
                            secure &= check.value <= 1e-9;
                            if check.value > EPS {
                                check.cut(&mut master, c, x, None)?;
                                security_cuts += 1;
                            }
                        }
                        if secure && witness.is_none_or(|prior| prior.covered_by(h)) {
                            witness = Some(h);
                        }
                    }
                    stage.dispatch.push(dispatch);
                }
                stage.dispatch.reverse();
                plan.stages.push(stage);
            }
            if master.num_rows() == before {
                plan.total = plan.investment + plan.capacity + plan.production;
                let hours = self
                    .stages
                    .iter()
                    .flat_map(|p| p.snapshots.iter().map(|h| h.hours * p.discount))
                    .sum::<f64>();
                if !hours.is_finite()
                    || !plan.total.is_finite()
                    || !plan.curtailed_mwh.is_finite()
                    || !plan.nodal_apc.iter().all(|v| v.is_finite())
                    || (plan.total - plan.lower_bound).abs() > EPS * (1. + hours + plan.total.abs())
                {
                    return Err("master and dispatch objectives disagree".into());
                }
                return Ok(Some(plan));
            }
        }
        Err("Benders iteration limit".into())
    }
}

/// Maximum absolute post-outage loading as a fraction of rating, per outage-hour.
/// Inputs are finite. Base flows are line-major, LODFs and output outage-major.
/// Each retained outage must be non-islanding, with -1 on its failed line.
pub fn outage_loading(
    base: &[f64],
    outages: &[usize],
    factors: &[f64],
    inverse_mw: &[f64],
    out: &mut [f64],
) {
    let n = inverse_mw.len();
    assert!(n > 0 && !base.is_empty() && base.len().is_multiple_of(n));
    let hours = base.len() / n;
    assert_eq!(factors.len(), outages.len() * n);
    assert_eq!(out.len(), outages.len() * hours);
    const BLOCK: usize = 512;
    for start in (0..hours).step_by(BLOCK) {
        let width = BLOCK.min(hours - start);
        for ((&id, row), dest) in outages
            .iter()
            .zip(factors.chunks_exact(n))
            .zip(out.chunks_exact_mut(hours))
        {
            let lost = &base[id * hours + start..][..width];
            let peak = &mut dest[start..][..width];
            let mut lines = base
                .chunks_exact(hours)
                .zip(row)
                .zip(inverse_mw)
                .enumerate()
                .filter(|(j, _)| *j != id)
                .map(|(_, ((flow, &a), &inv))| (&flow[start..][..width], a, inv));
            // Reduce four lines in registers before touching the output again.
            peak.fill(0.);
            while let Some(first) = lines.next() {
                let group = [Some(first), lines.next(), lines.next(), lines.next()];
                if let [
                    Some((x, a, r)),
                    Some((y, b, s)),
                    Some((z, c, t)),
                    Some((w, d, u)),
                ] = group
                {
                    for i in 0..width {
                        let f = lost[i];
                        let p = (x[i] + f * a).abs() * r;
                        let q = (y[i] + f * b).abs() * s;
                        let h = (z[i] + f * c).abs() * t;
                        let k = (w[i] + f * d).abs() * u;
                        peak[i] = peak[i].max(p.max(q).max(h.max(k)));
                    }
                } else {
                    for (flow, coef, inv) in group.into_iter().flatten() {
                        for i in 0..width {
                            peak[i] = peak[i].max((flow[i] + lost[i] * coef).abs() * inv);
                        }
                    }
                }
            }
        }
    }
}

/// Split contiguous outage rows across at most `workers` threads.
pub fn outage_loading_parallel(
    base: &[f64],
    outages: &[usize],
    factors: &[f64],
    inverse_mw: &[f64],
    out: &mut [f64],
    workers: usize,
) {
    let n = inverse_mw.len();
    assert!(workers > 0 && n > 0 && !base.is_empty() && base.len().is_multiple_of(n));
    let hours = base.len() / n;
    assert_eq!(factors.len(), outages.len() * n);
    assert_eq!(out.len(), outages.len() * hours);
    if workers == 1 || outages.len() <= 1 {
        return outage_loading(base, outages, factors, inverse_mw, out);
    }
    let rows = outages.len().div_ceil(workers);
    let (first, rest) = out.split_at_mut(rows * hours);
    std::thread::scope(|scope| {
        for ((ids, f), dest) in outages[rows..]
            .chunks(rows)
            .zip(factors[rows * n..].chunks(rows * n))
            .zip(rest.chunks_mut(rows * hours))
        {
            scope.spawn(move || outage_loading(base, ids, f, inverse_mw, dest));
        }
        outage_loading(
            base,
            &outages[..rows],
            &factors[..rows * n],
            inverse_mw,
            first,
        );
    });
}
