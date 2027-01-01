"""Recompute the Value at Risk backtest without the Rust code.

Run from anywhere: python reference/check_backtest.py
Compares every result in docs/backtest.json with its own, and fails if any differ.
With both price files present, it also repeats the 99% tests under other settings.
"""

import csv
import json
import math
import sys
from dataclasses import dataclass
from datetime import date
from itertools import pairwise
from pathlib import Path
from statistics import NormalDist

import numpy as np
from numpy.typing import NDArray

type Floats = NDArray[np.float64]
type Row = dict[str, str | float]

ROOT: Path = Path(__file__).resolve().parent.parent
HALF_LIFE: float = 80.0
STEP: float = 0.005
TOLERANCE: float = 1e-5
SERIES: tuple[str, str] = ("eurusd", "brent")
RIVAL: str = "filtered_historical"
# Whether losses are divided by fast volatility first, then the quantile rule.
METHODS: dict[str, tuple[bool, str]] = {
    "normal": (False, "normal"),
    "historical": (False, "historical"),
    "conformal": (False, "conformal"),
    "recency_conformal": (False, "recency"),
    "adaptive_conformal": (False, "adaptive"),
    "fast_normal": (True, "normal"),
    "filtered_historical": (True, "historical"),
    "filtered_conformal": (True, "conformal"),
    "filtered_recency_conformal": (True, "recency"),
    "filtered_adaptive_conformal": (True, "adaptive"),
}


@dataclass(frozen=True)
class Settings:
    """Days in each window, and the daily decay of fast volatility."""

    window: int = 500
    decay: float = 0.94


OTHER_SETTINGS: tuple[Settings, ...] = (
    Settings(decay=0.92),
    Settings(decay=0.96),
    Settings(decay=0.97),
    Settings(window=250),
    Settings(window=750),
)


@dataclass(frozen=True)
class History:
    """Daily losses, and the year of each. Two windows come before the first test."""

    losses: Floats
    years: NDArray[np.int64]


def load(series: str, settings: Settings) -> History:
    """Return the losses behind every test from 2008 to 2026."""
    with (ROOT / "data" / f"{series}.csv").open(encoding="utf-8") as file:
        rows = [row for row in list(csv.reader(file))[1:] if row[1].strip()]
    prices = [(date.fromisoformat(day), float(price)) for day, price in rows]
    losses = [
        (day, 1 - price / before)
        for (previous, before), (day, price) in pairwise(prices)
        if (day - previous).days <= 5 and day.year <= 2026
    ]
    first = sum(day.year < 2008 for day, _ in losses) - 2 * settings.window
    kept = losses[first:]
    return History(np.array([x for _, x in kept]), np.array([day.year for day, _ in kept]))


def volatility(losses: Floats, settings: Settings) -> Floats:
    """Return the volatility known before each day, seeded by the first window."""
    variance = np.full(len(losses), np.mean(losses[: settings.window] ** 2))
    for day in range(settings.window + 1, len(losses)):
        newest = (1 - settings.decay) * losses[day - 1] ** 2
        variance[day] = settings.decay * variance[day - 1] + newest
    return np.sqrt(variance)


def ranked(past: Floats, rank: float) -> float:
    """Return the loss at a rank, rounded up, or infinity past the last one."""
    position = max(math.ceil(rank - 1e-9), 1)
    return float(np.sort(past)[position - 1]) if position <= len(past) else math.inf


def weighted(past: Floats, level: float) -> float:
    """Return the conformal quantile with weights that halve every 80 days."""
    weights = 0.5 ** (np.arange(len(past), 0, -1) / HALF_LIFE)
    order = np.argsort(past, kind="stable")
    enough = np.cumsum(weights[order]) >= level * (weights.sum() + 1) - 1e-9
    return float(past[order][np.argmax(enough)])


def quantile(past: Floats, level: float, target: float, method: tuple[bool, str]) -> float:
    """Return the limit on scaled losses."""
    filtered, rule = method
    days = len(past)
    if rule == "normal":
        z = NormalDist().inv_cdf(level)
        return z if filtered else float(past.mean() + z * past.std(ddof=1))
    if rule == "historical":
        return ranked(past, days * level)
    if rule == "conformal":
        return ranked(past, (days + 1) * level)
    if rule == "recency":
        return weighted(past, level)
    return ranked(past, (days + 1) * (1 - target))


def limits(losses: Floats, level: float, name: str, settings: Settings) -> Floats:
    """Return the loss limit for every tested day."""
    method = METHODS[name]
    scale = volatility(losses, settings) if method[0] else np.ones(len(losses))
    scaled = losses / scale
    target = 1 - level
    found: list[float] = []
    for day in range(2 * settings.window, len(losses)):
        past = scaled[day - settings.window : day]
        limit = min(1.0, quantile(past, level, target, method) * float(scale[day]))
        target += STEP * (1 - level - float(losses[day] > limit))
        found.append(limit)
    return np.array(found)


def likelihood(hits: int, misses: int, rate: float) -> float:
    """Return the log-likelihood of breaches at a rate."""
    return (hits * math.log(rate) if hits else 0.0) + (
        misses * math.log(1 - rate) if misses else 0.0
    )


def breach_tests(breached: NDArray[np.bool_], target: float) -> tuple[float, float, float]:
    """Return the Kupiec, clustering and joint p-values."""

    def fitted(hits: int, misses: int) -> float:
        rate = hits / (hits + misses) if hits + misses else 0.0
        return likelihood(hits, misses, rate)

    hits = int(breached.sum())
    misses = len(breached) - hits
    rate = max(0.0, 2 * (fitted(hits, misses) - likelihood(hits, misses, target)))
    before, after = breached[:-1], breached[1:]
    first, repeat = int((~before & after).sum()), int((before & after).sum())
    calm, last = int((~before & ~after).sum()), int((before & ~after).sum())
    split = fitted(first, calm) + fitted(repeat, last) - fitted(first + repeat, calm + last)
    cluster = max(0.0, 2 * split)
    return (
        math.erfc(math.sqrt(rate / 2)),
        math.erfc(math.sqrt(cluster / 2)),
        math.exp(-(rate + cluster) / 2),
    )


def scores(losses: Floats, limit: Floats, level: float) -> Floats:
    """Return the quantile loss of every day."""
    return np.where(losses > limit, level * (losses - limit), (1 - level) * (limit - losses))


def score_test(gaps: Floats) -> tuple[float, float]:
    """Return the average gap and its Diebold-Mariano p-value."""
    days = len(gaps)
    lags = math.floor(4 * (days / 100) ** (2 / 9))
    centered = gaps - gaps.mean()
    variance = float(centered @ centered) / days
    for lag in range(1, lags + 1):
        shared = float(centered[lag:] @ centered[:-lag]) / days
        variance += 2 * (1 - lag / (lags + 1)) * shared
    ratio = float(gaps.mean()) / math.sqrt(variance / days)
    return float(gaps.mean()), math.erfc(abs(ratio) / math.sqrt(2))


def holm(p_values: list[float]) -> list[float]:
    """Return p-values adjusted for running all of these tests."""
    return [
        min(
            1.0,
            max((sum(q >= other for q in p_values)) * other for other in p_values if other <= p),
        )
        for p in p_values
    ]


def results(history: History, series: str, level: float, settings: Settings) -> list[Row]:
    """Return every result and comparison for one series and level."""
    start = 2 * settings.window
    losses, years = history.losses[start:], history.years[start:]
    found: list[Row] = []
    daily: dict[str, Floats] = {}
    for name in METHODS:
        limit = limits(history.losses, level, name, settings)
        daily[name] = scores(losses, limit, level)
        key: Row = {"series": series, "level": level, "method": name}
        for period in ("2008 to 2026", "2008", "2020"):
            inside = np.array([period in {"2008 to 2026", str(year)} for year in years])
            breached = (losses > limit)[inside]
            kupiec, clustering, joint = breach_tests(breached, 1 - level)
            found.append(
                key
                | {
                    "period": period,
                    "days": int(inside.sum()),
                    "breaches": int(breached.sum()),
                    "kupiec": kupiec,
                    "clustering": clustering,
                    "joint": joint,
                    "average_limit": float(limit[inside].mean()),
                    "score": float(daily[name][inside].mean()),
                    "unlimited_days": int((limit[inside] >= 1).sum()),
                }
            )
        if METHODS[name][0] and name not in {"fast_normal", RIVAL}:
            gap, p_value = score_test(daily[name] - daily[RIVAL])
            found.append(key | {"gap": gap, "p_value": p_value})
    return found


def largest_gap(mine: list[Row], published: list[Row]) -> float:
    """Return the largest difference from the published numbers."""

    def label(row: Row) -> tuple[str, ...]:
        return tuple(str(row.get(name)) for name in ("series", "level", "method", "period"))

    theirs = {label(row): row for row in published}
    return max(
        abs(float(value) - float(theirs[label(row)][name]))
        for row in mine
        for name, value in row.items()
        if name not in {"series", "level", "method", "period"}
    )


def show_other_settings() -> None:
    """Repeat the 99% breach tests with settings that were not chosen in advance."""
    print("\n99% breaches in euro and Brent, and whether all six tests pass:")
    for settings in (Settings(), *OTHER_SETTINGS):
        parts: list[str] = []
        for name in (RIVAL, "filtered_conformal", "filtered_adaptive_conformal"):
            counts: list[int] = []
            lowest = 1.0
            for series in SERIES:
                losses = load(series, settings).losses
                breached = losses[2 * settings.window :] > limits(losses, 0.99, name, settings)
                counts.append(int(breached.sum()))
                lowest = min(lowest, *breach_tests(breached, 0.01))
            verdict = "pass" if lowest >= 0.05 else "fail"
            parts.append(f"{name} {counts[0]}, {counts[1]} {verdict}")
        print(f"  {settings.window} days, decay {settings.decay}: {'; '.join(parts)}")


def main() -> int:
    """Compare every result that the available price files allow."""
    published = json.loads((ROOT / "docs" / "backtest.json").read_text(encoding="utf-8"))
    rows: list[Row] = published["results"] + published["comparisons"]
    present = [name for name in SERIES if (ROOT / "data" / f"{name}.csv").exists()]
    mine = [
        row
        for series in present
        for level in (0.95, 0.99)
        for row in results(load(series, Settings()), series, level, Settings())
    ]
    worst = largest_gap(mine, rows)
    raw = [row["p_value"] for row in published["comparisons"]]
    adjusted = [row["adjusted_p_value"] for row in published["comparisons"]]
    # The published p-values are rounded, and Holm multiplies them by up to 12.
    holm_gap = max(abs(a - b) for a, b in zip(holm(raw), adjusted, strict=True))
    print(f"{len(mine)} rows from {', '.join(present)}: largest difference {worst:.1e}")
    print(f"Adjusted p-values: largest difference {holm_gap:.1e}")
    if len(present) == len(SERIES):
        show_other_settings()
    return int(worst > TOLERANCE or holm_gap > 12 * TOLERANCE)


if __name__ == "__main__":
    sys.exit(main())
