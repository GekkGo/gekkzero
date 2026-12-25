#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# --target-dir: with CARGO_TARGET_DIR set, cargo would build somewhere else than cp looks.
cargo build --target-dir "$ROOT/target" --manifest-path "$ROOT/Cargo.toml" --release --target wasm32-unknown-unknown -p gekkzero-wasm
cp "$ROOT/target/wasm32-unknown-unknown/release/gekkzero_wasm.wasm" "$ROOT/demo/gekkzero_wasm.wasm"
echo "Built $ROOT/demo/gekkzero_wasm.wasm ($(wc -c < "$ROOT/demo/gekkzero_wasm.wasm") bytes raw, $(gzip -c "$ROOT/demo/gekkzero_wasm.wasm" | wc -c) bytes gzipped)"
