#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if (( $# > 1 )) || [[ $# == 1 && $1 != --record ]]; then
  echo "usage: scripts/verify.sh [--record]" >&2
  exit 1
fi
shopt -s nullglob dotglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
if (( ${#workflows[@]} )); then echo "Hosted workflows forbidden" >&2; exit 1; fi
if git ls-files | grep -E '(^|/)(\.(status|prompt\.txt|runner\.sh|run\.log|events\.jsonl|last\.md)|[^/]*\.(DONE|dta|log)|target/.*|__pycache__/.*)$'; then
  echo "Tracked runner artifact" >&2; exit 1
fi
export RUSTFLAGS="-C target-cpu=native"
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo build --release --locked --bins
case "$(uname -m)" in
  arm64|aarch64) cpu=-mcpu=native ;;
  *) cpu=-march=native ;;
esac
export BENCH_CFLAGS="-O3 $cpu -ffp-contract=off -pthread"
clang -std=c11 -Wall -Wextra -Werror $BENCH_CFLAGS benchmarks/reference.c -lm -o target/reference
for case in case9 case300; do
  if [[ ! -s target/$case.m ]]; then
    curl --fail --silent --show-error --location --max-time 30 "https://raw.githubusercontent.com/MATPOWER/matpower/8.1/data/$case.m" -o "target/$case.m.tmp"
    mv "target/$case.m.tmp" "target/$case.m"
  fi
done
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 VECLIB_MAXIMUM_THREADS=1
python=${PYTHON:-/tmp/sota-venv/bin/python}
if [[ ! -x "$python" ]]; then python=python3; fi
"$python" benchmarks/check.py "$@"
