# Board results

Measured on a Digilent Zybo Z7-20 on January 1, 2027, with eight lanes at 125 MHz, powered over USB.
Built with Vivado 2025.2.

## Correctness

| Test | Result |
|---|---|
| 25 contracts, every running sum | Same integers as the Rust model on all eight lanes |
| 30-minute soak | 134 rounds, 3,350 pricings, no mismatches |
| Repeat after ten minutes switched off | Starts at 38.4 C, and every sum is the same again |
| Chip temperature | Level at 47.6 C after 30 minutes |

Every price is within two standard errors of its reference, which has no sampling noise. This table
comes from the board's raw sums:

| Strike | Volatility | Rate | Years | Dates | Paths | Board price | Standard error | Reference | Gap in errors | Time |
|---|---|---|---|---|---|---|---|---|---|---|
| 100.00 | 20.0% | 5.0% | 1.00 | 50 | 50000 | 5.85816 | 0.00100 | 5.85749 | +0.7 | 2.50 ms |
| 126.52 | 21.6% | 7.6% | 1.83 | 50 | 50000 | 1.71090 | 0.00217 | 1.71328 | -1.1 | 2.50 ms |
| 141.22 | 39.5% | 5.4% | 1.67 | 50 | 50000 | 3.04730 | 0.00645 | 3.04223 | +0.8 | 2.50 ms |
| 94.28 | 41.1% | 0.8% | 0.39 | 50 | 50000 | 9.16150 | 0.00157 | 9.15989 | +1.0 | 2.50 ms |
| 136.74 | 41.1% | 5.9% | 1.44 | 50 | 50000 | 3.24421 | 0.00585 | 3.24330 | +0.2 | 2.50 ms |
| 128.15 | 30.1% | 4.0% | 0.70 | 50 | 50000 | 0.44080 | 0.00111 | 0.44167 | -0.8 | 2.50 ms |
| 89.74 | 30.7% | 4.9% | 2.00 | 50 | 50000 | 17.55564 | 0.00545 | 17.54637 | +1.7 | 2.50 ms |
| 135.32 | 27.0% | 3.5% | 1.59 | 50 | 50000 | 0.96112 | 0.00240 | 0.96210 | -0.4 | 2.50 ms |
| 126.97 | 22.2% | 4.7% | 0.86 | 50 | 50000 | 0.21048 | 0.00067 | 0.21116 | -1.0 | 2.50 ms |
| 117.84 | 33.2% | 0.4% | 1.14 | 50 | 50000 | 2.87982 | 0.00270 | 2.87717 | +1.0 | 2.50 ms |
| 101.67 | 47.2% | 6.2% | 1.71 | 50 | 50000 | 15.29905 | 0.01121 | 15.29572 | +0.3 | 2.50 ms |
| 107.07 | 24.4% | 7.3% | 1.83 | 50 | 50000 | 7.36313 | 0.00298 | 7.36236 | +0.3 | 2.50 ms |
| 123.69 | 13.3% | 4.7% | 1.01 | 50 | 50000 | 0.02717 | 0.00020 | 0.02726 | -0.5 | 2.50 ms |
| 86.31 | 26.7% | 4.8% | 1.38 | 50 | 50000 | 17.39114 | 0.00288 | 17.39134 | -0.1 | 2.50 ms |
| 83.77 | 13.7% | 5.2% | 0.66 | 50 | 50000 | 17.38363 | 0.00042 | 17.38388 | -0.6 | 2.50 ms |
| 110.69 | 48.7% | 7.1% | 1.80 | 50 | 50000 | 13.08303 | 0.01234 | 13.09171 | -0.7 | 2.50 ms |
| 120.96 | 27.8% | 6.6% | 0.80 | 50 | 50000 | 1.07475 | 0.00128 | 1.07706 | -1.8 | 2.50 ms |
| 132.47 | 29.8% | 5.7% | 1.36 | 50 | 50000 | 1.42091 | 0.00273 | 1.42276 | -0.7 | 2.50 ms |
| 130.41 | 13.4% | 6.2% | 1.40 | 50 | 50000 | 0.03792 | 0.00037 | 0.03800 | -0.2 | 2.50 ms |
| 89.05 | 13.6% | 2.1% | 1.66 | 50 | 50000 | 12.70340 | 0.00089 | 12.70320 | +0.2 | 2.50 ms |
| 80.30 | 12.6% | 4.8% | 1.69 | 50 | 50000 | 22.09722 | 0.00094 | 22.09662 | +0.6 | 2.50 ms |
| 100.00 | 20.0% | 5.0% | 1.00 | 1 | 50000 | 10.45059 | 0.00001 | 10.45058 | +0.2 | 0.05 ms |
| 100.00 | 20.0% | 5.0% | 1.00 | 12 | 50000 | 6.15497 | 0.00105 | 6.15604 | -1.0 | 0.60 ms |
| 100.00 | 20.0% | 5.0% | 1.00 | 256 | 50000 | 5.78192 | 0.00099 | 5.78153 | +0.4 | 12.80 ms |
| 100.00 | 20.0% | 5.0% | 1.00 | 50 | 8000000 | 5.85741 | 0.00008 | 5.85749 | -1.0 | 400.00 ms |

To rebuild it:

```sh
cargo run --release --bin hardware -- price hw/results/board_log.txt
```

## Chip usage and timing

| Resource | Used | Available | Share |
|---|---|---|---|
| Lookup tables | 9,106 | 53,200 | 17% |
| Registers | 11,799 | 106,400 | 11% |
| Multipliers (DSP blocks) | 96 | 220 | 44% |
| Block RAM, 36 Kb | 18.5 | 140 | 13% |

These cover the whole design. AMD's JTAG parts take about 1,090 of the lookup tables.

**Timing is the tight limit.** The slowest path has 0.152 ns to spare out of 8 ns. It is not
arithmetic: it is the single start signal, crossing the chip to reload every random generator, and
92% of its delay is wiring. One more register there should allow a faster clock.

## Power and energy

Averages of three readings from the board's own current sensor, 60 seconds idle and 60 busy each:

| | Current | Power at 5.0 V |
|---|---|---|
| Idle | 0.371 A | 1.86 W |
| Pricing | 0.391 A | 1.96 W |

**One price at a 0.001 standard error costs 4.9 mJ.** That is the power of the whole board while
pricing, times 2.5 ms. It leaves out the time to load a contract. [energy-results.md](energy-results.md)
compares it with a laptop.

- **The voltage is assumed, not measured.** A USB port can be about 5% off 5.0 V, and the energy moves
  with it.
- **Do not read idle as switched off.** Between runs the random generators stop, but the adders behind
  them keep counting. The 0.1 W gap therefore understates what pricing uses. Vivado estimates 0.61 W
  for the chip, with medium confidence.

## Logs

- [`hw/results/board_log.txt`](../hw/results/board_log.txt): every sum and clock count.
- [`hw/results/board_log_cold.txt`](../hw/results/board_log_cold.txt): the same after a cold start.
- [`hw/results/soak.txt`](../hw/results/soak.txt): mismatches and temperature for each round.
- [`hw/results/power.txt`](../hw/results/power.txt): the three power readings.
