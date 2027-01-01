#!/usr/bin/env bash
# Compile the engine to Wasm and generate typed bindings in web/src/wasm.
# Set CARGO and RUSTC to use a toolchain other than the default.
# Vector instructions make Asian options about 20% faster, with the same digits.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
target="${WASM_TARGET_DIR:-$root/target/wasm}"

RUSTFLAGS="-C target-feature=+simd128" "${CARGO:-cargo}" build --release --locked \
  --manifest-path "$root/Cargo.toml" \
  --package pathfabric-wasm \
  --target wasm32-unknown-unknown \
  --target-dir "$target"

wasm-bindgen --target web --out-dir "$root/web/src/wasm" \
  "$target/wasm32-unknown-unknown/release/pathfabric_wasm.wasm"
