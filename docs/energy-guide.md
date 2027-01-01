# Measure energy per price on a Windows laptop

The FPGA board spends 4.9 mJ on one price, [as measured](board-results.md). This test finds the same
figure for the Rust engine on a laptop. [energy-results.md](energy-results.md) has one laptop's result. It takes about 50 minutes, on battery.

## Before you start

- **Charge the battery to at least 60%.** Full is better.
- **Unplug the FPGA board** and anything else on USB. They draw power from the laptop.

## 1. Install Rust

Skip this if `cargo --version` already works. Otherwise, in a Command Prompt:

```bat
curl -L -o "%TEMP%\rustup-init.exe" https://win.rustup.rs/x86_64
"%TEMP%\rustup-init.exe" -y --default-host x86_64-pc-windows-gnu --profile minimal
```

This is the official installer. The `gnu` version brings its own linker, so you do not need Visual
Studio.

## 2. Get the project

```bat
curl -L -o "%TEMP%\pathfabric.zip" https://github.com/MatthewK84/PathFabric/archive/refs/heads/main.zip
mkdir C:\pathfabric-energy
tar -xf "%TEMP%\pathfabric.zip" -C C:\pathfabric-energy --strip-components=1
cd /d C:\pathfabric-energy
```

## 3. Check

Unplug the charger, then:

```bat
powershell -ExecutionPolicy Bypass -File reference\energy.ps1 check
```

It builds the engine and takes a few readings, which needs about three minutes the first time. It
should end with `The check step passed.` A line that starts with `NOT READY` says what to fix. Ignore
the battery figures here: most batteries update too slowly for such a short test.

## 4. Run

1. Turn **Energy saver** off, in Settings, under System, then Power & battery.
2. Set the screen to a low brightness, and do not change it again.
3. Turn on airplane mode, and close every other program.

```bat
powershell -ExecutionPolicy Bypass -File reference\energy.ps1 run
```

Leave the laptop alone until it says `The run step passed.` The fan will get loud while every thread
is busy, which is normal. The results are in `C:\pathfabric-energy\energy-results.zip`.

## What it measures

Each of three rounds has three phases: idle, pricing on one thread, and pricing on every thread. Every
phase runs for 90 seconds to settle and is then measured for four minutes. The phases are long because
a battery may update its reading only once a minute.

| Column | Meaning |
|---|---|
| `laptop W` | Power of the whole laptop, as the battery reports it |
| `drained W` | The same, worked out from the energy that left the battery |
| `package W` | Power of the processor alone, if Windows reports it |
| `ms/price` | Time for one price at a 0.001 standard error |

- **The engine is built for your exact processor.** The CPU should get its best chance, and the prices
  do not change.
- **Two figures matter.** The whole laptop compares with the whole FPGA board, but it includes a
  screen. The processor alone is kinder to the CPU, because the board's figure covers everything.
- **The two laptop columns should roughly agree.** Batteries report in steps, so a gap of a few percent
  is normal.

## If something goes wrong

| What you see | What to do |
|---|---|
| `Rust was not found` | Close the Command Prompt, open a new one and try again |
| `NOT READY: the charger is plugged in` | Unplug it, wait 30 seconds and repeat |
| `NOT READY: Windows gives no battery readings here` | Right-click Command Prompt, choose Run as administrator and repeat |
| `Processor power: none W` | Nothing to fix. The battery readings are enough |
