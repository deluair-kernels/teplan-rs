# teplan-rs

Choose which transmission projects to build and when. A Rust investment model and HiGHS dispatch subproblems minimize discounted build, firm capacity and operating costs under lossless DC power flow. One stage gives a static plan. Multiple stages share irreversible build decisions.

## Run

Use stable Rust with edition 2024 support, CMake, a C++ toolchain and libclang for the bundled HiGHS build. Local verification also uses Bash, Git, curl, Clang and uv.

~~~sh
scripts/verify.sh
target/release/teplan target/study.json
~~~

Verification creates a runnable [MATPOWER case9](https://github.com/MATPOWER/matpower/blob/8.1/data/case9.m) variation in `target/study.json`. It uses the linear terms of the generator costs and lets the solver buy the generator 3 tie. The test sets the tie price to half the one-hour dispatch saving. This is a numerical experiment, not an estimate of construction cost.

The CLI accepts one JSON file and prints the selected plan, no-build baseline and benefits. A proven infeasible baseline gives null baseline and benefits. An infeasible expansion or solver failure exits nonzero.

For library use, add `teplan-core` from `crates/teplan-core` and `serde_json` to a Rust project.

~~~rust
use teplan_core::Network;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::fs::read_to_string("target/study.json")?;
    let grid: Network = serde_json::from_str(&input)?;
    let study = grid.study()?;
    println!("Discounted system cost {}", study.plan.total);
    Ok(())
}
~~~

Use `grid.optimize(true)?` for expansion alone or `grid.optimize(false)?` to prohibit construction. Both return `None` for proven infeasibility.

## Input conventions

All indices start at zero. Choose one currency throughout.

| Field | Meaning |
| --- | --- |
| `buses`, `angle`, `n1` | Bus count, positive absolute angle limit in radians, and whether to enforce each single active link outage. Bus 0 is the angle reference. |
| `lines[]` | `from`, `to`, bidirectional `mw` limit. Positive `b` in MW/radian gives AC. Omit `b` for a controllable DC link. Use an auxiliary zero-load bus and DC arcs for an MTDC junction. |
| Line options | `shift` is a symmetric phase control range in radians. Existing lines omit `cost`. Candidates give a `cost` array of one-time prices by build stage. `replaces` retires an existing line with the same endpoints when built. Use altered limits, susceptance or shift for upgrades. |
| `generators[]` | `bus`, nonnegative `marginal` cost per MWh, `renewable` flag for curtailment. |
| Optional `firm[]` | `bus`, maximum `mw`, positive `rental` per MW per stage, `marginal` per MWh. The stage rents one quantity shared by all snapshots and outages. |
| `stages[]` | Positive present-value multiplier `discount` and nonempty `snapshots`. Each snapshot has represented `hours`, `load` in MW by bus and `available` MW by generator. |

## Formulation

Binary status $x_{js}$ is nondecreasing over stages. Investment charges $C_{js}(x_{js}-x_{j,s-1})$ with initial status zero. At most one replacement can retire each original circuit. Its availability $z$ is one minus the sum of its replacement statuses. A candidate has $z=x$.

With angle bound $A$, rating $F$, susceptance $b$ and phase range $S$, the AC disjunction is

$$
|f| \le Fz, \qquad
|f-b(\theta_i-\theta_j)| \le 2bA(1-z)+bSz.
$$

The off-state bound follows from the two angle bounds. At zero status the line carries no power and imposes no angle relation. At unit status the second inequality eliminates the continuous phase control exactly. DC arcs use only the rating constraint. Every bus balances generation, load and net exports.

The Benders master holds investment, rental and one hourly cost estimate per snapshot. For a master point $u$ and dispatch value $Q(u)$, duals $g$ of the fixed master copies give the cut $\eta \ge Q(u)+g^T(x-u)$. Infeasible dispatch instead minimizes unserved MW and cuts its supporting plane at zero. Unserved energy is never a purchasable option.

For AC outage $k$, a grounded Laplacian solve gives line outage distribution factors. The screen evaluates $f'_i=f_i+L_{ik}f_k$ and checks ratings, angles and balance. Zero-flow removals preserve dispatch. Uncertified outages, including loaded bridges and DC arcs, go to a corrective LP with the failed link removed. This covers active replacements and new builds. The LP permits full redispatch within available capacity. Only intact operating costs enter the objective.

## Benefit accounting

The no-build case reoptimizes firm capacity under the same security rules. System adjusted production cost (APC) equals generation cost within this closed network. Nodal APC adds net imports valued at the local balance dual. Nodal savings can include congestion rents and need not sum to system savings. Capacity deferral is avoided discounted rental expense. Curtailment reduction is reported separately in undiscounted MWh to avoid double counting energy savings. The ratio divides system APC savings plus capacity deferral by discounted investment and is null for zero investment.

These measures cover part of the [FERC Order 1920 benefit framework](https://www.ferc.gov/sites/default/files/2025-05/Explainer_Transmission%20Planning%20and%20Cost%20Allocation%20Final%20Rule%20April%202025_0.pdf#page=7). The model does not determine regulatory compliance or allocate costs to beneficiaries.

## Measured outage kernel

[Recorded results](benchmarks/results.json) on Apple M5 Max, arm64, using [MATPOWER IEEE 300](https://github.com/MATPOWER/matpower/blob/8.1/data/case300.m). Each call writes 322 non-islanding outages × 411 branch flows. Times are per-call medians from nine in-process batches of 256 calls after three warmups. The inputs, factors and output buffers are prepared before timing.

| Implementation | Median µs | Time divided by Rust time |
| --- | ---: | ---: |
| Rust release | 17.09 | 1.00× |
| Clang -O3, contraction off | 17.20 | 1.01× |
| NumPy, preallocated output | 49.90 | 2.92× |

All three output buffers matched byte for byte. SciPy independently solves each retained outage and enumerates case9 investment dates. The C and NumPy comparison measures the flow update only. It excludes factorization, LPs, investment search, file I/O and process startup. The small Rust and C difference is within ordinary timing variation.

## Limits

Lossless, deterministic snapshots omit voltage magnitude, reactive power, commitment, ramping, converter losses, DC voltage physics and common-mode failures. Degenerate dispatch may change nodal prices and renewable attribution. The dense screen falls back to LPs on disconnected AC networks or above 1,025 buses or 2,048 links. The master is rebuilt each iteration and stops with an error after 10,000 iterations. Optimality is subject to floating-point solver tolerances. Large expansion portfolios have no demonstrated end-to-end speedup here.

MIT licensed. Run `scripts/verify.sh` locally to refresh results. No hosted CI.
