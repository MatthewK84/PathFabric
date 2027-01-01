#!/usr/bin/env bash
# Simulate every VHDL block against vectors from the Rust model.
# Needs GHDL and Rust. Run from anywhere.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
build="$root/target/ghdl"
mkdir -p "$build"
cd "$root"

cargo run --quiet --release --bin hardware -- vectors "$build"
cargo run --quiet --release --bin hardware -- tables "$build/tables_pkg.vhd"
if ! cmp --quiet "$build/tables_pkg.vhd" hw/rtl/tables_pkg.vhd; then
  echo "hw/rtl/tables_pkg.vhd is out of date. Run: cargo run --release --bin hardware -- tables hw/rtl/tables_pkg.vhd" >&2
  exit 1
fi

cargo run --quiet --release --bin hardware -- board "$build/board_jobs.txt"
if ! cmp --quiet "$build/board_jobs.txt" hw/vivado/board_jobs.txt; then
  echo "hw/vivado/board_jobs.txt is out of date. Run: cargo run --release --bin hardware -- board hw/vivado/board_jobs.txt" >&2
  exit 1
fi

flags=(--std=08 --workdir="$build")
ghdl -a "${flags[@]}" hw/rtl/{pathfabric_pkg,tables_pkg,random,normal,power,lane,pricer,zybo_top}.vhd hw/sim/{vectors_pkg,tb_units,tb_lane,tb_pricer}.vhd
for bench in units lane pricer; do
  ghdl --elab-run "${flags[@]}" "tb_$bench" -gFOLDER="$build" --assert-level=error
done
