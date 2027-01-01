"""Pure-Python baseline for the Rust benchmark.

Prices the same arithmetic Asian call as the Criterion bench, using only the
standard library, and prints the price, its standard error and the time taken.
"""

import math
import random
import sys
import time
from dataclasses import dataclass


@dataclass(frozen=True)
class AsianCall:
    """Market, contract and simulation settings."""

    spot: float
    strike: float
    rate: float
    vol: float
    maturity: float
    steps: int


@dataclass(frozen=True)
class Result:
    """Price estimate with its standard error."""

    price: float
    std_error: float


def simulate_average(option: AsianCall, rng: random.Random) -> float:
    """Return the arithmetic mean of one simulated price path."""
    dt: float = option.maturity / option.steps
    drift: float = (option.rate - 0.5 * option.vol**2) * dt
    diffusion: float = option.vol * math.sqrt(dt)
    log_price: float = math.log(option.spot)
    total: float = 0.0
    for _ in range(option.steps):
        log_price += drift + diffusion * rng.gauss(0.0, 1.0)
        total += math.exp(log_price)
    return total / option.steps


def price(option: AsianCall, paths: int, seed: int) -> Result:
    """Price the option by plain Monte Carlo."""
    if paths < 2:
        raise ValueError(f"paths must be at least 2; got {paths}")
    rng: random.Random = random.Random(seed)
    discount: float = math.exp(-option.rate * option.maturity)
    total: float = 0.0
    squares: float = 0.0
    for _ in range(paths):
        value: float = discount * max(simulate_average(option, rng) - option.strike, 0.0)
        total += value
        squares += value * value
    mean: float = total / paths
    variance: float = (squares / paths - mean * mean) * paths / (paths - 1)
    return Result(price=mean, std_error=math.sqrt(variance / paths))


def main() -> int:
    """Run the baseline and report throughput."""
    option: AsianCall = AsianCall(100.0, 100.0, 0.05, 0.2, 1.0, 50)
    paths: int = 20_000
    start: float = time.perf_counter()
    result: Result = price(option, paths, seed=7)
    elapsed: float = time.perf_counter() - start
    print(f"price {result.price:.4f} +/- {result.std_error:.4f}")
    print(f"{elapsed * 1e3:.1f} ms, {paths * option.steps / elapsed / 1e6:.2f} M steps/s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
