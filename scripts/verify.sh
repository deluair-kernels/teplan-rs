#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s nullglob dotglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
if (( ${#workflows[@]} )); then echo "Hosted workflows forbidden" >&2; exit 1; fi
if git ls-files | grep -E '(^|/)(\.(status|prompt\.txt|runner\.sh|run\.log|events\.jsonl|last\.md)|[^/]*\.DONE)$'; then
  echo "Tracked runner artifact" >&2; exit 1
fi
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo build --release --locked --bins
clang -std=c11 -Wall -Wextra -Werror -O3 -ffp-contract=off benchmarks/reference.c -o target/reference
for case in case9 case300; do
  if [[ ! -s target/$case.m ]]; then
    curl --fail --silent --show-error --location --max-time 30 "https://raw.githubusercontent.com/MATPOWER/matpower/8.1/data/$case.m" -o "target/$case.m.tmp"
    mv "target/$case.m.tmp" "target/$case.m"
  fi
done
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 VECLIB_MAXIMUM_THREADS=1
export UV_CACHE_DIR="${UV_CACHE_DIR:-$PWD/target/uv}"
uv run --no-project --python 3.12 --with numpy --with scipy python benchmarks/check.py
