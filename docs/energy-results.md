# Time and energy for one price

**The laptop is faster. The FPGA uses much less energy.** With every thread busy, the laptop takes
1.6 ms and the FPGA board 2.5 ms. The board then needs less than a sixth of the whole laptop's energy,
and less than a quarter of what the laptop's processor uses alone.

Both price the same arithmetic Asian call, with 50,000 paths and a control variate, to a standard
error of 0.001. Every figure is measured.

| Setup | Time | Power, whole machine | Power, processor | Energy, whole machine | Energy, processor |
|---|---|---|---|---|---|
| Laptop, one thread | 6.6 ms | 10.6 W | 6.1 W | 70 mJ | 40 mJ |
| Laptop, all 12 threads | 1.6 ms | 20.2 W | 14.2 W | 32 mJ | 22 mJ |
| **FPGA board** | 2.5 ms | 2.0 W | | **4.9 mJ** | |

- **Whole machine against whole machine** is the plainest comparison, but the laptop's figure includes
  its screen.
- **The processor column is kind to the laptop.** It leaves out the screen, storage and power losses,
  while the board's figure covers everything on it. The FPGA still needs 4.6 times less.
- **Taking idle power away does not change the answer.** The processor uses 19 mJ above its idle
  level, about four times the whole board's total.

## What this does not show

- **The FPGA figures leave out loading the contract.** Over the board's USB debug cable, one pricing
  takes about half a second from start to finish. The board would use about 1 J in that time, far more
  than the laptop. The saving is real only if the contract arrives over a fast link, which this design
  does not have yet.
- **The laptop ran on battery.** Over four minutes it settled at 6.6 and 1.6 ms. A 15-second check on
  the same laptop gave 4.7 and 1.2 ms, at 44 and 25 mJ for the processor. So it can go faster, for
  slightly more energy.
- **One laptop and one board.** A processor built for servers, or a newer FPGA, would give other
  figures. The FPGA chip comes from a much older generation than the laptop's processor.
- **The board's 5.0 V is assumed.** A USB port can be about 5% off, and its energy moves with it.

## How it was measured

- **Laptop:** Dell Inspiron 14 7420 with an Intel Core i7-1255U, running Windows 11 on battery on
  January 1, 2027. The engine was built for that exact processor, AVX2 included.
- **Phases:** idle, one thread and every thread, for four minutes each, three times over. The first 90
  seconds of each were left out.
- **Processor:** the energy counter that Intel builds into the chip, as Windows 11 reports it.
- **Whole laptop:** the battery's own discharge rate. Counting the energy that left the battery gives
  the same power to within 2%.
- **Repeatability:** the processor's energy per price stayed within 2% over the three rounds. The whole
  laptop varied by about 10% on one thread, and 2% on every thread.
- **FPGA board:** described in [board-results.md](board-results.md#power-and-energy).

[energy-guide.md](energy-guide.md) repeats the test on any Windows laptop. The readings are in
[`hw/results`](../hw/results), and this rebuilds the table from them:

```sh
python3 reference/check_energy.py
```
