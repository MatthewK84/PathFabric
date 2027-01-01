"""Compare every implementation and print a Markdown table.

Each runs on one thread. This engine also runs on every thread, in a row of its own.

Run from anywhere: python reference/benchmark.py
"""

import argparse
import os
import platform
import subprocess
import sys
from dataclasses import dataclass
from importlib.metadata import version
from pathlib import Path

from contract import TRUE_PRICE

HERE: Path = Path(__file__).resolve().parent
ONE_THREAD: dict[str, str] = {
    "OMP_NUM_THREADS": "1",
    "OPENBLAS_NUM_THREADS": "1",
    "MKL_NUM_THREADS": "1",
    "RAYON_NUM_THREADS": "1",
}
LABELS: dict[str, str] = {
    "python": "Pure Python",
    "quantlib": "QuantLib",
    "numpy": "NumPy, vectorized",
    "rust": "**This engine**",
    "rust_all": "**This engine**, all threads",
}
TARGET_ERROR: float = 0.001
MAX_DEVIATIONS: float = 4.0


@dataclass(frozen=True)
class Row:
    """One timed implementation and method."""

    name: str
    method: str
    price: float
    std_error: float
    milliseconds: float

    def milliseconds_to_target(self) -> float:
        """Run time needed to reach TARGET_ERROR, since error falls as 1/sqrt(time)."""
        return self.milliseconds * (self.std_error / TARGET_ERROR) ** 2


def run(command: list[str], limits: dict[str, str] | None = None) -> list[str]:
    """Run a command, on one thread unless told otherwise, and return its output lines."""
    environment: dict[str, str] = {**os.environ, **(ONE_THREAD if limits is None else limits)}
    done = subprocess.run(
        command, cwd=HERE.parent, env=environment, check=True, capture_output=True, text=True
    )
    return done.stdout.splitlines()


def parse(line: str) -> Row:
    """Read one output line and reject a price that misses the reference."""
    name, method, price, std_error, elapsed = line.split()
    row: Row = Row(name, method, float(price), float(std_error), float(elapsed))
    if abs(row.price - TRUE_PRICE) > MAX_DEVIATIONS * row.std_error:
        raise ValueError(f"{name} {method} priced {row.price}, not {TRUE_PRICE}")
    return row


def duration(milliseconds: float) -> str:
    """Format a run time with a readable unit."""
    if milliseconds >= 1e4:
        return f"{milliseconds / 1e3:,.0f} s"
    return f"{milliseconds:,.0f} ms" if milliseconds >= 20 else f"{milliseconds:.1f} ms"


def table(rows: list[Row]) -> str:
    """Render the comparison as Markdown."""
    columns: list[str] = ["Implementation", "Control variate", "20,000 paths"]
    columns += ["Standard error", "Time to reach a 0.001 standard error"]
    lines: list[str] = [f"| {' | '.join(columns)} |", "|---" * len(columns) + "|"]
    for row in rows:
        control: str = "Yes" if row.method == "control" else "No"
        lines.append(
            f"| {LABELS[row.name]} | {control} | {duration(row.milliseconds)} "
            f"| {row.std_error:.4f} | {duration(row.milliseconds_to_target())} |"
        )
    return "\n".join(lines)


def processor() -> str:
    """Return the CPU model where the system reports one."""
    info: Path = Path("/proc/cpuinfo")
    if not info.exists():
        return platform.processor() or platform.machine()
    names: list[str] = [
        line.split(":", 1)[1].strip()
        for line in info.read_text(encoding="utf-8").splitlines()
        if line.startswith("model name")
    ]
    return names[0] if names else platform.machine()


def main() -> int:
    """Run both halves of the benchmark and print the result."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=31, help="timed runs per method")
    repeats: int = parser.parse_args().repeats
    if repeats < 1:
        parser.error("--repeats must be at least 1")
    rust: list[str] = ["cargo", "run", "--quiet", "--release", "--locked", "--package"]
    rust += ["pathfabric", "--example", "benchmark", "--", str(repeats)]
    python: list[str] = [sys.executable, str(HERE / "time_python.py"), str(repeats)]
    lines: list[str] = run(python) + [f"rust {line}" for line in run(rust)]
    lines += [f"rust_all {line}" for line in run(rust, {})]
    print(table([parse(line) for line in lines]))
    compiler: str = run(["rustc", "--version"])[0]
    print(
        f"\n{processor()}, {os.cpu_count()} threads, median of {repeats} runs. "
        f"Python {platform.python_version()}, NumPy {version('numpy')}, "
        f"QuantLib {version('QuantLib')}, {compiler}."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
