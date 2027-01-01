"""Vectorized NumPy Monte Carlo, with and without a control variate."""

import math
from statistics import NormalDist

import numpy as np
import numpy.typing as npt

from contract import AsianCall, Result

type Array = npt.NDArray[np.float64]


def geometric_price(option: AsianCall) -> float:
    """Closed-form price of the geometric-average call, the control's mean."""
    m: int = option.steps
    drift: float = option.rate - 0.5 * option.vol**2
    mean: float = drift * option.maturity * (m + 1) / (2 * m)
    variance: float = option.vol**2 * option.maturity * (m + 1) * (2 * m + 1) / (6 * m * m)
    deviation: float = math.sqrt(variance)
    forward: float = option.spot * math.exp(mean + 0.5 * variance)
    d1: float = math.log(forward / option.strike) / deviation + 0.5 * deviation
    cdf = NormalDist().cdf
    value: float = forward * cdf(d1) - option.strike * cdf(d1 - deviation)
    return math.exp(-option.rate * option.maturity) * value


def simulate_logs(option: AsianCall, paths: int, seed: int) -> Array:
    """Return log prices relative to spot, one row per path."""
    dt: float = option.maturity / option.steps
    logs: Array = np.random.default_rng(seed).standard_normal((paths, option.steps))
    logs *= option.vol * math.sqrt(dt)
    logs += (option.rate - 0.5 * option.vol**2) * dt
    np.cumsum(logs, axis=1, out=logs)
    return logs


def price(option: AsianCall, paths: int, seed: int, *, control: bool) -> Result:
    """Price the option. The control variate is the geometric-average call."""
    if paths <= 2:
        raise ValueError(f"paths must exceed 2; got {paths}")
    logs: Array = simulate_logs(option, paths, seed)
    geometric: Array = option.spot * np.exp(logs.mean(axis=1)) if control else np.empty(0)
    np.exp(logs, out=logs)
    arithmetic: Array = option.spot * logs.mean(axis=1)
    discount: float = math.exp(-option.rate * option.maturity)
    values: Array = discount * np.maximum(arithmetic - option.strike, 0.0)
    if not control:
        return Result(float(values.mean()), float(values.std(ddof=1)) / math.sqrt(paths))
    controls: Array = discount * np.maximum(geometric - option.strike, 0.0)
    covariance: Array = np.cov(values, controls)
    beta: float = float(covariance[0, 1] / covariance[1, 1])
    residual: Array = values - beta * controls
    estimate: float = float(residual.mean()) + beta * geometric_price(option)
    return Result(estimate, float(residual.std(ddof=2)) / math.sqrt(paths))
