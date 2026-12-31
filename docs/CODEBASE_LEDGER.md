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
