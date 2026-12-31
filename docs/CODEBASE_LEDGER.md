# Codebase ledger

## 2026-12-30 | Verified locally on macOS arm64

| Path | Responsibility and invariant |
| --- | --- |
| `crates/teplan-core/src/lib.rs` | Input validation, HiGHS master and recourse, dual cuts, dispatch and benefit accounting. Candidate status persists. Replacement groups are exclusive. Off-state flows vanish and KVL relaxes within the angle box. |
| `crates/teplan-core/src/screen.rs` | Grounded Cholesky and rank-one outage updates per stage topology. Fixed-dispatch certificates require angle, rating and balance checks. Uncertified active outages use elastic LPs. |
| `crates/teplan-cli/src/main.rs` | JSON file to study report. Infeasible baseline suppresses attribution. |
| `crates/teplan-cli/src/bin/kernel.rs`, `benchmarks/` | In-process flow timings, C and NumPy parity, independent SciPy dispatch and direct outage solves. |

`scripts/verify.sh` exited 0. Formatting, release Clippy with warnings denied, six release integration tests, binary builds and local-only CI checks passed. Rust tests cover inactive parallel AC, phase and reconductoring alternatives, new-line outages, MTDC balance, capacity and energy benefits, representative hours and invalid indices.

The case9 study matched SciPy enumeration at 862.25 discounted cost units. Security checks exercised direct certificates and corrective LPs. All 322 retained case300 outage rows matched direct solves. Rust, Clang and NumPy produced identical little-endian flow bytes. [Results and source digests](../benchmarks/results.json) record the measured run. Test cases are downloaded into the disposable target directory from MATPOWER 8.1 and verified before use.

Scope remains bounded-angle DC operation with corrective line security. The measurement covers the allocation-free flow update. Full optimization still builds solver models and allocates memory.

## 2026-12-31 | EIA-930 replay and corrective security

VERIFIED locally on Darwin arm64. [Input lineage](../data/MANIFEST.md) and [measurements](../benchmarks/results.json) supersede the fixed-flow timing above.

| Path | Change and verification |
| --- | --- |
| `data/`, `crates/teplan-core/src/profile.rs`, CLI | Verified staged ERCO and PJM components against both 2025 EIA balance files. Restoring 24 and one missing hours respectively reproduced the residual totals and representative production costs. Missing endpoints and nonfinite MW fail. The additional panel has 105,120 complete observations. Profile bins replace template hours and retain a one-hour peak. |
| `crates/teplan-core/src/lib.rs` | HiGHS master persists across cut additions. Report counts for optimality, intact feasibility and security cuts. Reference-bus lines use the tighter angle span. Checked coefficient and objective scales, including rejection of a cost at the solver infinity threshold. Staged case9 matches SciPy enumeration within 1e-10. |
| `crates/teplan-core/src/screen.rs` | Reuse the last binary topology. Ground each AC component. Cholesky uses a pivoted QR fallback. Check KVL, angle, rating and incremental balance before certifying. Adding an isolated zero-injection bus to the case9 study preserved cost and certificate count. Bridges and uncertain cases still use corrective LPs unless otherwise certified. |
| `Network::optimize` | A stage-local secure witness may be scaled down only with proportional demand and adequate generation. Revisit this proof if adding minimum output, fixed phase offsets or intertemporal constraints. All 14 case9 profile studies preserved dispatch order and weights, with 207 of 216 final outage checks per study certified by scaling. |
| `outage_loading`, `benchmarks/` | 122,640 authority-hours × six outages × eight surviving branches. Serial and six-worker Rust, Clang and NumPy produced identical bytes. Independent SciPy maximum absolute error was 2.665e-15 per unit for case9 loading and 5.673e-11 MW for case300 flows. Rscript was unavailable. |
| `scripts/verify.sh` | Local release formatting, Clippy, six integration tests, builds, input hashes, LP and outage comparisons passed. Default results are disposable. Only `--record` replaces the tracked run. |

**Open performance target, 2026-12-31.** The measured same-worker NumPy ratios were 4.409× serial and 4.549× parallel, below 10×. The six-worker Rust versus serial NumPy comparison uses different worker counts. These are screening times. Recourse LP construction and investment search remain outside the timing boundary.
