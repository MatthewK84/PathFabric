"""Monte Carlo with the standard library only."""

import math
import random

from contract import AsianCall, Result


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
