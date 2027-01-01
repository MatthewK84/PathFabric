"""Work out energy per price from the raw readings in hw/results.

Run from anywhere: python reference/check_energy.py
Prints the table in docs/energy-results.md, and fails if the page differs.
"""

import csv
import sys
from dataclasses import dataclass
from pathlib import Path
from statistics import mean

ROOT: Path = Path(__file__).resolve().parent.parent
RESULTS: Path = ROOT / "hw" / "results"
PAGE: Path = ROOT / "docs" / "energy-results.md"
PHASES: dict[str, str] = {
    "one thread": "Laptop, one thread",
    "all threads": "Laptop, all 12 threads",
}
CLOCK_HZ: float = 125e6
JOULES_PER_PICOWATT_HOUR: float = 3600e-12


@dataclass(frozen=True)
class Phase:
    """Mean power and time per price of one phase in one round."""

    name: str
    laptop_watts: float
    processor_watts: float
    milliseconds: float


def read_times() -> dict[tuple[str, str], float]:
    """Milliseconds per price by round and phase. Idle phases have none."""
    times: dict[tuple[str, str], float] = {}
    for line in (RESULTS / "laptop_summary.txt").read_text(encoding="ascii").splitlines():
        for name in PHASES:
            if line[:1].isdigit() and line[6:18].strip() == name:
                times[line[0], name] = float(line.split()[-1])
    return times


def read_phases() -> list[Phase]:
    """Average each phase. The processor counts energy, so its ends are enough."""
    groups: dict[tuple[str, str], list[dict[str, str]]] = {}
    with (RESULTS / "laptop_samples.csv").open(encoding="ascii", newline="") as file:
        for row in csv.DictReader(file):
            groups.setdefault((row["round"], row["phase"]), []).append(row)
    times: dict[tuple[str, str], float] = read_times()
    phases: list[Phase] = []
    for key, rows in groups.items():
        first, last = rows[0], rows[-1]
        energy: float = float(last["processor_picowatt_hours"])
        energy -= float(first["processor_picowatt_hours"])
        seconds: float = float(last["processor_milliseconds"])
        seconds = (seconds - float(first["processor_milliseconds"])) / 1e3
        laptop: float = mean(float(row["battery_watts"]) for row in rows)
        processor: float = energy * JOULES_PER_PICOWATT_HOUR / seconds
        phases.append(Phase(key[1], laptop, processor, times.get(key, 0.0)))
    return phases


def average(phases: list[Phase], name: str) -> Phase:
    """Mean over the rounds."""
    own: list[Phase] = [phase for phase in phases if phase.name == name]
    return Phase(
        name,
        mean(phase.laptop_watts for phase in own),
        mean(phase.processor_watts for phase in own),
        mean(phase.milliseconds for phase in own),
    )


def board_row() -> str:
    """Time and energy of the FPGA board on the same contract, which is job 0."""
    log: list[str] = (RESULTS / "board_log.txt").read_text(encoding="ascii").splitlines()
    clocks: int = next(int(line.split()[2]) for line in log if line.startswith("0 0 "))
    power: list[str] = (RESULTS / "power.txt").read_text(encoding="ascii").splitlines()
    watts: float = mean(float(line.split()[4]) for line in power if line[:1].isdigit())
    milliseconds: float = clocks / CLOCK_HZ * 1e3
    energy: float = watts * milliseconds
    return f"| **FPGA board** | {milliseconds:.1f} ms | {watts:.1f} W | | **{energy:.1f} mJ** | |"


def laptop_row(phase: Phase) -> str:
    """Watts times milliseconds gives millijoules."""
    time: float = phase.milliseconds
    cells: list[str] = [
        PHASES[phase.name],
        f"{time:.1f} ms",
        f"{phase.laptop_watts:.1f} W",
        f"{phase.processor_watts:.1f} W",
        f"{phase.laptop_watts * time:.0f} mJ",
        f"{phase.processor_watts * time:.0f} mJ",
    ]
    return f"| {' | '.join(cells)} |"


def main() -> int:
    """Print the table and compare it with the page."""
    phases: list[Phase] = read_phases()
    idle: Phase = average(phases, "idle")
    rows: list[str] = [laptop_row(average(phases, name)) for name in PHASES]
    rows.append(board_row())
    print("\n".join(rows))
    print(f"Idle laptop: {idle.laptop_watts:.1f} W, processor {idle.processor_watts:.1f} W")
    page: str = PAGE.read_text(encoding="utf-8")
    missing: list[str] = [row for row in rows if row not in page]
    if missing:
        print("docs/energy-results.md is out of date", file=sys.stderr)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
