"""Time the Python implementations. Called by benchmark.py.

Prints `implementation method price std_error median_milliseconds` lines.
"""

import statistics
import sys
import time
from collections.abc import Callable
from functools import partial

import numpy_engine
import pure_python
import quantlib_engine
from contract import CONTRACT, PATHS, Result

SEED: int = 7
RUNS: dict[str, Callable[[], Result]] = {
    "python plain": partial(pure_python.price, CONTRACT, PATHS, SEED),
    "quantlib plain": partial(quantlib_engine.price, CONTRACT, PATHS, SEED, control=False),
    "quantlib control": partial(quantlib_engine.price, CONTRACT, PATHS, SEED, control=True),
    "numpy plain": partial(numpy_engine.price, CONTRACT, PATHS, SEED, control=False),
    "numpy control": partial(numpy_engine.price, CONTRACT, PATHS, SEED, control=True),
}


def median_milliseconds(run: Callable[[], Result], repeats: int) -> float:
    """Run twice `repeats` times and return the median of the second half.

    The first half warms caches and the processor clock.
    """
    times: list[float] = []
    for _ in range(2 * repeats):
        start: float = time.perf_counter()
        run()
        times.append((time.perf_counter() - start) * 1e3)
    return statistics.median(times[repeats:])


def main() -> int:
    """Time every implementation."""
    repeats: int = int(sys.argv[1])
    for name, run in RUNS.items():
        result: Result = run()
        elapsed: float = median_milliseconds(run, repeats)
        print(name, result.price, result.std_error, elapsed)
    return 0


if __name__ == "__main__":
    sys.exit(main())
