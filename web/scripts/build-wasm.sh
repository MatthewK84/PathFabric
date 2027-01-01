#!/usr/bin/env bash
# Compile the engine to Wasm and generate typed bindings in web/src/wasm.
# Set CARGO and RUSTC to use a toolchain other than the default.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
target="${WASM_TARGET_DIR:-$root/target/wasm}"

"${CARGO:-cargo}" build --release --locked \
  --manifest-path "$root/Cargo.toml" \
  --package mc-conformal-wasm \
  --target wasm32-unknown-unknown \
  --target-dir "$target"

wasm-bindgen --target web --out-dir "$root/web/src/wasm" \
  "$target/wasm32-unknown-unknown/release/mc_conformal_wasm.wasm"
