# teplan-rs

Choose which transmission projects to build and when. A Rust investment model and HiGHS dispatch subproblems minimize discounted build, firm capacity and operating costs under lossless DC power flow. One stage gives a static plan. Multiple stages share irreversible build decisions.

## Run

Use stable Rust with edition 2024 support, CMake, a C++ toolchain and libclang for the bundled HiGHS build. Local verification needs Bash, Git, curl, Clang and Python 3.11+ with NumPy and SciPy. Set `PYTHON` to select an interpreter. The default is the staged scientific environment if available, otherwise `python3`.

~~~sh
./scripts/verify.sh
target/release/teplan target/study.json
target/release/teplan target/study.json --profile data/ercot_hourly_2025.csv 24
target/release/teplan target/study.json --profile data/eia930_net_2025.csv 24 MISO
~~~

Verification creates a runnable [MATPOWER case9](https://github.com/MATPOWER/matpower/blob/8.1/data/case9.m) variation in `target/study.json`. It uses the linear terms of the generator costs, sets minimum generation to zero and lets the solver buy generator 3's tie. The generated template enforces single-link security. The test sets the tie price to half the one-hour dispatch saving. This is a numerical experiment, not an estimate of construction cost.

The CLI reads a JSON network and prints the selected plan, no-build baseline and benefits. A proven infeasible baseline gives null baseline and benefits. An infeasible expansion or solver failure exits nonzero.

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

## Hourly CSV profiles

`--profile FILE BINS [BA]` expects one peak snapshot per stage. Use consecutive zero-based `hour_idx` and either `net_mw` or `demand_mw`, `wind_mw` and `solar_mw`. An optional `vre_mw` must agree with wind plus solar. Supply the authority code for files with a `ba` column. The reader uses the hour index for ordering. Timestamps are labels.

Blank, NA, NaN and null components mark a missing residual. The reader linearly interpolates internal gaps and reports the count in `profile.interpolated_hours`. Missing endpoints, duplicate or skipped indices, infinities, negative residuals and all-zero series fail. JSON quantities must be finite. In Rust, call `Profile::from_csv(reader, authority)?` and `profile.apply(&mut grid, bins)?` before `grid.study()?`.

The profile replaces template hours. It preserves generator availability and scales each bus load by residual demand divided by the profile peak. Each stage uses the same shape with its own peak template. One bin contains a single peak hour. The other bins divide the remaining sorted observations into nearly equal counts and use their means. Use 2 through the number of hours as the bin count. Output `snapshot_hours` gives the weights in dispatch order. This preserves scaled energy and the peak, but loses chronology and can smooth congestion. Avoid counting the same renewable output again as available generation.

## Formulation

Binary status $x_{js}$ is nondecreasing over stages. Investment charges $C_{js}(x_{js}-x_{j,s-1})$ with initial status zero. At most one replacement can retire each original circuit. Its availability $z$ is one minus the sum of its replacement statuses. A candidate has $z=x$.

With angle bound $A$, rating $F$, susceptance $b$ and phase range $S$, let $D=A$ if the line touches the reference bus and $D=2A$ otherwise. The AC disjunction is

$$
|f| \le Fz, \qquad
|f-b(\theta_i-\theta_j)| \le bD(1-z)+bSz.
$$

The off-state bound follows from the two angle bounds. At zero status the line carries no power and imposes no angle relation. At unit status the second inequality eliminates the continuous phase control exactly. DC arcs use only the rating constraint. Every bus balances generation, load and net exports.

The Benders master holds investment, rental and one hourly cost estimate per snapshot. For a master point $u$ and dispatch value $Q(u)$, duals $g$ of the fixed master copies give the cut $\eta \ge Q(u)+g^T(x-u)$. Infeasible dispatch instead minimizes unserved MW and cuts its supporting plane at zero. Unserved energy is never a purchasable option. HiGHS retains the master and appends cuts. The report separates optimality, intact feasibility and security cuts.

For AC outage $k$, a grounded Laplacian solve gives line outage distribution factors. The screen evaluates $f'_i=f_i+L_{ik}f_k$ and checks ratings, angles and balance. Zero-flow removals preserve dispatch. Uncertified outages, including loaded bridges and DC arcs, go to a corrective LP with the failed link removed. This covers active replacements and new builds. The LP permits full redispatch within available capacity. Only intact operating costs enter the objective.

The screen grounds each AC island separately, factors its reduced system with Cholesky and uses column-pivoted QR for weak pivots. Numerically rank-deficient systems fall back to LPs. It reuses the last topology when only operating decisions change. Within one stage, a secure dispatch for every outage also certifies a proportional reduction in load if available generation supports the same scaling. Scaling flows, angles, phase controls and generation together preserves balance and KVL. `certified_by_scaling` is included in `certified_without_lp`. The intact cost LP still runs for every snapshot.

## Benefit accounting

The no-build case reoptimizes firm capacity under the same security rules. System adjusted production cost (APC) equals generation cost within this closed network. Nodal APC adds net imports valued at the local balance dual. Nodal savings can include congestion rents and need not sum to system savings. Capacity deferral is avoided discounted rental expense. Curtailment reduction is reported separately in undiscounted MWh to avoid double counting energy savings. The ratio divides system APC savings plus capacity deferral by discounted investment and is null for zero investment.

For regulatory context see the [FERC explainer on Orders 1920 and 1920-A, pages 7–8](https://www.ferc.gov/sites/default/files/2025-05/Explainer_Transmission%20Planning%20and%20Cost%20Allocation%20Final%20Rule%20April%202025_0.pdf#page=7). Production cost is one benefit category. The rental and curtailment measures here are model outputs. They do not establish regulatory compliance, value transmission losses or allocate costs to beneficiaries.

## 2025 empirical findings

[Source files and transformations](data/MANIFEST.md) trace the hourly records to EIA-930 adjusted demand, wind and solar. The year includes 24 interpolated ERCOT hours and one interpolated PJM hour. All timestamps below are local standard hour starts. Residual demand subtracts observed wind and solar output.

| System | Demand (MWh) | Wind + solar (MWh) | Residual (MWh) | Peak demand (MW, LST) | Peak residual (MW, LST) |
| --- | ---: | ---: | ---: | --- | --- |
| ERCOT | 487,957,087 | 182,609,250 | 305,347,837 | 83,597, 2025-08-18 16:00 | 69,167, 2025-02-20 07:00 |
| PJM | 843,194,057 | 56,796,731 | 786,397,326 | 160,560, 2025-06-23 16:00 | 150,466, 2025-06-24 18:00 |

ERCOT's highest residual demand fell in February despite an August demand peak. PJM's two peaks fell on successive June days.

The planning experiment maps each of 14 separate authority profiles onto MATPOWER case9 at a common 315 MW peak. With 24 representative snapshots per profile, all studies require the optional tie for security. In each final plan, scaling certifies 207 of 216 outage checks. One more passes the intact-dispatch screen and eight require corrective LPs. The no-build case is infeasible, so no benefit ratio is reported. These are results for the test network. They say nothing about the need for a specific project in the observed systems.

## Same-host thermal screening

The [recorded run](benchmarks/results.json) uses all 122,640 authority-hours without binning. Linear merit-order dispatch meets case9 intact line and angle limits. Each engine receives the same branch flows, inverse ratings and line outage distribution factors. The kernel computes the highest surviving branch loading for each of six non-islanding outages per hour. Of 735,840 outage-hours, 202,668 exceed a rating by more than 1e-10 per unit before redispatch. The maximum is 1.80 per unit. This screen omits the three islanding outages and cannot establish corrective infeasibility.

Apple M5 Max, Darwin arm64, 2026-12-31. Times are medians per full replay across nine in-process batches of eight calls after three warmup batches. The ratio divides each median by Rust's time at the same worker count.

| Engine | Workers | Median ms | Ratio | Max absolute difference vs Rust | Max absolute difference vs direct solve |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rust release | 1 | 0.894990 | 1.000× | 0 | 2.6645e-15 |
| Clang C11 | 1 | 0.950500 | 1.062× | 0 | 2.6645e-15 |
| Python / NumPy | 1 | 3.946276 | 4.409× | 0 | 2.6645e-15 |
| Rust release | 6 | 0.256385 | 1.000× | 0 | 2.6645e-15 |
| Clang C11 | 6 | 0.267000 | 1.041× | 0 | 2.6645e-15 |
| Python / NumPy | 6 | 1.166271 | 4.549× | 0 | 2.6645e-15 |

The six output files are byte-identical. Six-worker Rust was 15.39× faster than serial NumPy. At equal worker counts the gain stayed below 10×. The small Rust and Clang differences can vary between runs. Rscript was absent from PATH.

Rust uses native CPU code generation, optimization level 3, fat LTO and one codegen unit. Clang uses `-O3 -mcpu=native -ffp-contract=off` on this host. Both use 512-hour blocks. Native parallel calls include thread creation and joins. NumPy uses preallocated buffers and a persistent thread pool for parallel runs. Timing excludes CSV parsing, dispatch, matrix factorization, output serialization and process startup. It measures thermal screening alone.

SciPy independently enumerates case9 build dates and solves each retained outage directly. A separate [IEEE 300 case](https://github.com/MATPOWER/matpower/blob/8.1/data/case300.m) checks 322 outage rows across 411 branches against direct solves. Maximum absolute flow error was 5.6730e-11 MW.

## Limits and verification

The lossless DC model omits reactive power, voltage magnitude, unit commitment, ramping, converter losses, DC voltage physics and common-mode failures. Degenerate dispatch can change prices and renewable attribution. The dense screen defaults to corrective LPs above 1,025 buses or 2,048 links. Recourse still constructs LPs. The solver reports an error after 10,000 master iterations. Optimality depends on solver tolerances. No end-to-end speedup over commercial planners is established.

Run `./scripts/verify.sh` locally. It downloads hash-pinned MATPOWER 8.1 cases on first use, runs the release gates and writes fresh measurements to `target/results.json`. Use `./scripts/verify.sh --record` to replace the tracked measurements and refresh the table from that file before publishing. No hosted CI.

MIT licensed.
