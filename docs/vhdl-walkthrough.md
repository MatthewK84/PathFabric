# A walk through the VHDL

This page follows one real random number through the chip, from 32 bits to a running sum. Reading it
with the code open takes about 30 minutes. [hardware.md](hardware.md) explains the design choices.

## Reading order

| Order | File | Lines | What to look for |
|---|---|---|---|
| 1 | `pathfabric_pkg.vhd` | 53 | The width of every number, and one rounding function |
| 2 | `random.vhd` | 47 | Shifts and exclusive ors, and nothing else |
| 3 | `lane.vhd` | 192 | The whole calculation. Spend most of your time here |
| 4 | `power.vhd` | 75 | A table and one multiplier |
| 5 | `normal.vhd` | 91 | The same idea with a curve, and a search for the leading one |
| 6 | `pricer.vhd` | 190 | Registers, a clock counter and a loop that copies the lane |
| 7 | `zybo_top.vhd` | 105 | Wiring to AMD's USB debug core |

Skip `tables_pkg.vhd`. The Rust model generates it.

## The idea

Software computes one path at a time. This chip works like an assembly line instead. On every clock,
each lane starts a new time step, while 28 earlier steps move through the later stages. Nothing ever
waits, so a run takes `steps * paths + 30` clocks.

**Every signal has an age**: the number of clocks since its random number was requested. The comments
in `lane.vhd` give it. Two signals can be combined only if they have the same age. That rule explains
every extra register in the file.

## One step, with real numbers

This is the first step of the benchmark contract on lane 0: spot and strike 100, volatility 20%, rate
5%, one year, 50 dates. The numbers come from a simulation of the same VHDL that runs on the board.

| Age | Signal | Value in the chip | Meaning |
|---|---|---|---|
| 1 | `draw` | `85EAEB60` | 32 random bits |
| 10 | `shock` | -32658 | Divide by 2^14: a normal draw of -1.9933 |
| 11 | `product` | `scale * shock` | Volatility per step times the draw |
| 12 | `increment` | `product + drift` | Plus the drift: the change in the log price |
| 13 | `position` | the same | First step of a path, so it starts afresh instead of adding |
| 14 | `log` | -5400356 | Divide by 2^26: a base-2 log of -0.08047 |
| 20 | `price` | 61981 | Divide by 2^16: 0.94576 of spot, or $94.58 |
| 21 | `price_sum` | 61981 | The first of 50 prices to add up |

**You can check this by hand.** The top bit of the draw is one, so the normal is negative. The other 31
bits give a probability of 0.023116, and a normal table gives -1.9933 for it. Then:

- The step is `0.2 * sqrt(1/50) / ln 2 = 0.040806` per unit of normal, and the drift is
  `(0.05 - 0.2^2 / 2) / 50 / ln 2 = 0.000866`.
- The log is `0.040806 * -1.9933 + 0.000866 = -0.08047`, and `2^-0.08047 = 0.94575`.

The chip's price is off by 0.00001, from rounding.

Forty-nine clocks later, the last step of the path arrives. By age 70 the sum is 3139472, which is an
average of $95.81. That is below the strike, so this path adds zero.

## The three clever parts

### 1. The last stages turn prices into one number per path

`lane.vhd` works out two averages side by side:

- **Arithmetic:** add 50 prices, and subtract 50 strikes. There is no division, because Rust divides
  once at the end.
- **Geometric:** add 50 logs, multiply by 1/50, and take the power of two once.

The geometric payoff has an exact price, so its error is known. Subtracting a multiple of it from each
path removes most of the noise. That is the control variate, and it cuts the number of paths needed by
more than 1,000 times.

The arithmetic payoff is ready at age 22, and the geometric one at age 25. So `payoff(22 to 25)` is a
short queue that holds the first until the second arrives.

### 2. Two to the power of a log needs no exponential

In `power.vhd`, the log has a whole part and a fraction. The whole part only moves the binary point, so
it is a shift. The fraction picks one of 512 table rows, and one multiplier draws a straight line to the
next row. This is why the design uses base-2 logs.

### 3. The normal draw spends its table where the curve bends

The inverse normal is nearly straight in the middle and steep in the tail. `normal.vhd` counts the
leading zeros of the draw, which says how deep in the tail it is. Each level has eight segments, and each
segment stores a small quadratic. The work is a leading-one search, one table read and two multipliers.

## Control: `first`, `last` and `active`

The data never stops, so the control bits travel beside it:

- `first` tells an adder to start a new path. It is read at ages 12, 13 and 20, where the sums are.
- `last` marks the end of a path, at age 29, when its result may be added.
- `active` blocks leftovers from before the run.

If a delay is ever added to the data, the same delay must be added here. A mismatch of one clock would
mix two paths, and the tests would fail at once.

## Questions a reviewer may ask

**How do you know it is right?** A Rust model computes the same integers. The tests compare every block
and 25 whole contracts, bit for bit, and then the board does it again. A bit-exact test needs no
tolerance, so no small error can hide.

**What limits the clock?** The `start` signal. It reaches every random generator at once, and 92% of that
path's delay is wiring. The fix is to give it one or two registers on the way, which costs a clock or two
per run.

**Why eight lanes?** They use 96 of 220 multipliers. Sixteen would fit by that count, but the timing has
only 0.15 ns to spare, so `start` must be fixed first.

**Can a sum overflow?** The price sum holds 31 bits. That covers 256 dates at the largest price the chip
can represent, 128 times spot. The totals hold 64 and 96 bits.

**What happens beyond 128 times spot?** `power.vhd` returns the largest price instead of wrapping round.
Rust refuses contracts that would plausibly get there.

**Is each lane's randomness independent?** Each lane gets its own 128-bit seed. The chance of two lanes
overlapping is negligible, but it is not proven to be zero.

**What would you change?**

- Register `start`, as above.
- Stop the adders between runs. They keep switching now, which wastes power.
- Replace the USB debug link with the chip's own ARM processor. Loading a contract takes far longer than
  pricing it today.
- Ignore register writes during a run. At present, the host must not send any.
