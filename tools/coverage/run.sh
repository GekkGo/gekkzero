#!/usr/bin/env bash
# Measures statement coverage of the Rust, Python and demo JavaScript sources. See docs/TESTING.md.
# Usage: tools/coverage/run.sh [rust|python|javascript]...   (all three without arguments)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
out="$root/target/coverage"
mkdir -p "$out"
[ $# -gt 0 ] || set -- rust python javascript

rust() {
  # Optimised like the released engine, or the scenario tests take very long. cargo-nextest runs
  # each test in its own process; threads of one process slow each other down on the counters.
  export CARGO_PROFILE_TEST_OPT_LEVEL=3 CARGO_PROFILE_DEV_OPT_LEVEL=3
  cargo llvm-cov clean --workspace
  cargo llvm-cov nextest --no-report --locked --workspace --exclude gekkzero-wasm
  cargo llvm-cov nextest --no-report --locked -p gekkzero --all-features
  cargo llvm-cov nextest --no-report --locked -p gekkzero-wasm
  cargo llvm-cov report --json --output-path "$out/rust.json"
  cargo llvm-cov report --lcov --output-path "$out/rust.lcov"
  cargo llvm-cov report --summary-only | tee "$out/rust-lines.txt"
  cargo run --quiet --locked --manifest-path tools/coverage/statement-counter/Cargo.toml \
    --target-dir "$out/statement-counter" -- $(git ls-files 'crates/*/src/*.rs') > "$out/statements.tsv"
  python3 -B tools/coverage/rust_statements.py "$out/rust.json" "$out/statements.tsv" --min 90 \
    | tee "$out/rust-statements.md"
}

python() {
  export COVERAGE_FILE="$out/.coverage"
  rm -f "$out"/.coverage*
  for tests in bench/urbannav bench/gsdc scripts tools/coverage; do
    python3 -B -m coverage run -p --include='bench/*,scripts/*,tools/*' --omit='*/test_*.py,*/synthetic.py' \
      -m unittest discover -s "$tests"
  done
  python3 -m coverage combine
  python3 -m coverage xml -o "$out/python.xml"
  python3 -m coverage report --show-missing --fail-under=90 | tee "$out/python.txt"
}

javascript() {
  [ -f demo/gekkzero_wasm.wasm ] || ./demo/build.sh
  rm -rf "$out/v8"
  NODE_V8_COVERAGE="$out/v8" node --test tests/web/*.test.js
  node --expose-internals tests/web/statements.js "$out/v8" 90 | tee "$out/javascript.txt"
}

for part in "$@"; do
  case "$part" in
    rust | python | javascript) "$part" ;;
    *) echo "unknown part: $part" >&2; exit 2 ;;
  esac
done
