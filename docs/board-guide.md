# Test PathFabric on a Zybo Z7-20

This guide takes you from a bare board to measured prices, times and power on a Windows laptop. Work
in order: each test proves something that the next one relies on.

**Status:** these scripts have been rehearsed against a stand-in for the board, not in Vivado. If a
step fails, keep the message. It is useful.

## What you need

- A **Zybo Z7-20**. The Z7-10 has a smaller chip and will not work.
- A **micro USB data cable**. Some cables only charge.
- **Power.** The USB cable can power the board for every test, if the laptop's port supplies enough. A
  USB 3 or fast-charging port is best, because the board resets at about 0.75 A. A 5 V, 2.5 A supply
  with a 2.1 mm center-positive plug removes that limit.
- **Vivado**. You do not need a trial or paid license. Version 2025.2 and earlier are free for this
  chip with no license file. Version 2026.1 needs a free Basic license, renewed yearly. When you
  install, keep **Zynq-7000** and **Install Cable Drivers** ticked.

## The short way

One script runs every test and packs the results. Open an ordinary **Command Prompt**, then:

```bat
cd /d %USERPROFILE%\Downloads
tar -xf PathFabric-main.zip
move PathFabric-main C:\pathfabric
cd /d C:\pathfabric
powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 build
```

[Set up the board](#3-set-up-the-board) when that finishes, and then:

```bat
powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 board
```

That takes 40 minutes or more, mostly for the soak test. Switch the board off for ten minutes, switch
it on, and finish with:

```bat
powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 cold
```

Everything is then in `C:\pathfabric\pathfabric-results.zip`. The script updates that file after every
step, even when a step fails, and takes your computer and user names out of it.

- **If it cannot find Vivado,** add `-Vivado` and the full path of `vivado.bat` to each command.
- **`-ExecutionPolicy Bypass`** lets this one script run. It changes no settings on your computer.

The rest of this guide explains each step, and how to run them one at a time.

## 1. Get the files

1. On the [repository page](https://github.com/MatthewK84/PathFabric), choose **Code**, then
   **Download ZIP**. Or use `git clone`.
2. Put the files in `C:\pathfabric`. A short path matters, because Windows limits the length of
   Vivado's file names.

## 2. Build the design

1. Find Vivado's folder. In the Start menu, right-click **Vivado** and choose **Open file location**.
   Right-click the shortcut, choose **Properties**, and read **Target**. The folder you want contains
   `settings64.bat`, such as `C:\Xilinx\Vivado\2025.2`.
2. Open an ordinary **Command Prompt**, not the Vivado Tcl Shell. Load Vivado's settings, using your
   own folder:

   ```bat
   C:\Xilinx\Vivado\2025.2\settings64.bat
   ```

3. Check that it worked. This should print a version:

   ```bat
   vivado -version
   ```

4. Build the design:

   ```bat
   cd /d C:\pathfabric
   vivado -mode batch -source hw/vivado/build.tcl
   ```

5. Look for these two lines near the end:

   ```text
   PathFabric: 8 lanes, setup slack ... ns, hold slack ... ns
   PathFabric: wrote .../pathfabric.bit
   ```

**Pass:** both slack numbers are zero or more. That means the design meets 125 MHz.

**If timing fails:** stop here. Keep `hw/vivado/out/timing.txt`, which names the slowest stage. Do not
run a design that failed timing, because its answers could be wrong at random.

## 3. Set up the board

Do this with the power switch (SW4) **off**.

| Part | Setting |
|---|---|
| **JP5**, programming mode | **JTAG**: the two right-hand pins |
| **JP6**, power source | **USB** if the cable powers the board. **WALL** only with a 5 V supply in J17 |
| **J12**, marked PROG UART | The USB cable, straight to your laptop and not through a hub |
| **SW0 to SW3** | Any position. The design does not use them |
| Heat sink | Clear of anything that blocks air |

Switch SW4 on. The **PGOOD** light should come on and stay on. Keep the laptop plugged in, and stop it
from going to sleep during the soak test.

The board reads JP5 only when it powers up. After you move that jumper, switch the board off for at
least a second.

## 4. Run the tests

Use the same Command Prompt. If you open a new one, load `settings64.bat` and go to `C:\pathfabric`
again. Every test programs the board, compares
every sum with the Rust model, and stops if the chip reaches 85 C.

### Test 1: one contract

```bat
vivado -mode batch -source hw/vivado/run.tcl -tclargs quick
```

**Proves:** the cable, clock, registers and one full price all work.

**Pass:** the last line starts with `PASS: quick`. On the board, the **DONE** light is on and **LD0**
is lit, which means that a run has finished.

### Test 2: every contract

```bat
vivado -mode batch -source hw/vivado/run.tcl -tclargs full
```

**Proves:** all 25 contracts match bit for bit on all eight lanes. They cover the benchmark, 20 random
contracts, paths with 1, 12 and 256 dates, and one run of 8 million paths.

**Pass:** the last line starts with `PASS: full`. The results are in `hw/vivado/board_log.txt`.

### Test 3: soak

```bat
vivado -mode batch -source hw/vivado/run.tcl -tclargs soak 30
```

**Proves:** the answers stay right as the chip warms up. It repeats every contract for 30 minutes.

**Pass:** `0 mismatches` on every line, and a temperature that levels off well below 85 C.

One mismatch is a failure, even if the next round is clean. It usually means weak power or poor
timing.

### Test 4: power

Unplug anything else from the board. This works over USB or with the 5 V supply, but note which one
you used. The watts assume exactly 5 V, and a USB port can sit a few percent below that.

```bat
vivado -mode batch -source hw/vivado/run.tcl -tclargs power 60
```

**Measures:** the board's input current for 60 seconds idle, then 60 seconds busy. The board has its
own current sensor, so you need no meter.

**Pass:** the last line starts with `PASS: power`, and busy current is higher than idle. The results
are in `hw/vivado/power_log.txt`.

Run it three times and keep each log, because small differences are normal. The numbers cover the
whole board, including parts that PathFabric does not use.

### Test 5: start cold

Switch the board off for ten minutes, switch it on, and repeat test 2.

**Proves:** nothing depends on a warm chip or on what ran before.

## 5. Turn the results into prices

On any computer with Rust:

```sh
cargo run --release --bin hardware -- price hw/vivado/board_log.txt
```

Each row compares the board's price with a reference that has no sampling noise. **Gap in errors**
should sit between -3 and 3 on nearly every row, and about two-thirds should be between -1 and 1. The
first row is the benchmark, and its time should be 2.50 ms.

## 6. What to keep

| File in `hw/vivado` | Shows |
|---|---|
| `out/utilization.txt` | How much of the chip is used |
| `out/timing.txt` | Whether the design meets 125 MHz, and its slowest stage |
| `out/power.txt` | Vivado's power estimate, to compare with the measurement |
| `board_log.txt` | Every sum from the board |
| `power_log.txt` | Measured current, power and temperature |

Also note your Vivado version and the board revision, printed on the underside.

## If something goes wrong

| What you see | Likely cause | What to do |
|---|---|---|
| `vivado` is not recognized | Vivado's settings are not loaded | Run `settings64.bat` again in this window |
| An error about the license or part | Zynq-7000 support or the free license is missing | Add Zynq-7000 devices in the installer. For 2026.1, get the free Basic license |
| `No Zybo Z7-20 found` | Cable, power or driver | Check that PGOOD is on. Try another cable. Close any open Hardware Manager. Reinstall the cable drivers |
| `does not answer as PathFabric` or `did not finish` | No clock, or an old bitstream | Switch the board off and on, rebuild, and try again |
| PGOOD flickers, or DONE goes out | Not enough power | Try another USB port. If it happens again, set JP6 to WALL and use a 5 V supply |
| `MISMATCH` lines | Timing, heat or power | Check that the build passed timing. Repeat on a cool board, with a 5 V supply if you have one. Keep the output |
| `current readings make no sense` | The sensor was not read correctly | Keep the output. Use `out/power.txt` for now, and call it an estimate |
| `Stopped at ... C` | Too hot | Switch off. Fit the fan that Digilent sells for this board |

## Sources

Jumper settings, limits and the current formula come from Digilent's [Zybo Z7 Reference
Manual](https://digilent.com/reference/programmable-logic/zybo-z7/reference-manual). Sensor registers
come from AMD's UG480, and the scripting commands from UG835 and UG908. Neither company endorses this
project.
