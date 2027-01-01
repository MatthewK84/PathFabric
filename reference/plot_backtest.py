"""Plot how often each Value at Risk method was breached.

Run from anywhere: python reference/plot_backtest.py
Reads docs/backtest.json and writes docs/backtest.png.
"""

import json
import sys
from dataclasses import dataclass

from matplotlib.axes import Axes
from matplotlib.ticker import MultipleLocator

from chart_style import DOCS, GRID, INK, MUTED, new_figure, style

# A gap separates methods that read raw losses from those that read filtered ones.
METHODS: dict[str, tuple[str, float]] = {
    "normal": ("Normal", 0),
    "historical": ("Historical simulation", 1),
    "conformal": ("Conformal", 2),
    "recency_conformal": ("Recency-weighted conformal", 3),
    "adaptive_conformal": ("Adaptive conformal", 4),
    "fast_normal": ("Normal", 6),
    "filtered_historical": ("Historical simulation", 7),
    "filtered_conformal": ("Conformal", 8),
    "filtered_recency_conformal": ("Recency-weighted conformal", 9),
    "filtered_adaptive_conformal": ("Adaptive conformal", 10),
}
GROUPS: dict[str, float] = {"Raw losses": -1, "Filtered by fast volatility": 5}
SERIES: dict[str, str] = {"eurusd": "Euro", "brent": "Brent crude"}
LEVELS: tuple[float, float] = (0.95, 0.99)
SOURCES: str = (
    "Sources: European Central Bank (ECB), euro foreign exchange reference rates, US dollar only. "
    "U.S. Energy Information Administration, Crude Oil Prices:\n"
    "Brent - Europe [DCOILBRENTEU], retrieved from FRED, Federal Reserve Bank of St. Louis, "
    "January 1, 2027. Underlying Brent prices from Refinitiv,\n"
    "an LSEG business. Returns and results calculated by this project."
)


@dataclass(frozen=True)
class Mark:
    """How one period is drawn."""

    period: str
    color: str
    marker: str
    size: float
    shift: float


MARKS: tuple[Mark, ...] = (
    Mark("2008", "#c2681f", "D", 52, 0.17),
    Mark("2020", "#2865bb", "s", 52, -0.17),
    Mark("2008 to 2026", INK, "o", 74, 0.0),
)


def load() -> dict[tuple[str, float, str, str], float]:
    """Return breaches as a multiple of the expected number."""
    rows = json.loads((DOCS / "backtest.json").read_text(encoding="utf-8"))["results"]
    return {
        (row["series"], row["level"], row["method"], row["period"]): row["breaches"]
        / (row["days"] * (1 - row["level"]))
        for row in rows
    }


def draw(
    axes: Axes, ratios: dict[tuple[str, float, str, str], float], series: str, level: float
) -> None:
    """Draw one panel, with a row per method."""
    for method, (_, row) in METHODS.items():
        values = [ratios[series, level, method, mark.period] for mark in MARKS]
        axes.plot([min(values), max(values)], [-row, -row], color=GRID, linewidth=2, zorder=1)
        for order, (mark, value) in enumerate(zip(MARKS, values, strict=True)):
            axes.scatter(
                value,
                mark.shift - row,
                s=mark.size,
                color=mark.color,
                marker=mark.marker,
                edgecolors="white",
                linewidths=1.2,
                zorder=3 + order,
            )
    axes.axvline(1, color=MUTED, linewidth=1, linestyle=(0, (4, 3)), zorder=0)
    names = {-row: name for name, row in (*METHODS.values(), *GROUPS.items())}
    axes.set_yticks(list(names), list(names.values()))
    axes.set_ylim(-10.6, 1.5)
    axes.set_xlim(left=0)
    axes.xaxis.set_major_locator(MultipleLocator(1))
    title = f"{SERIES[series]}, {100 * level:.0f}% limit"
    axes.set_title(title, fontsize=12, fontweight="bold", color=INK, loc="left")
    axes.xaxis.set_major_formatter(lambda value, _: f"{value:.0f}x")


def main() -> int:
    """Draw every panel and save the image."""
    figure = new_figure(10.4)
    ratios = load()
    panels = figure.subplots(len(SERIES), len(LEVELS), sharex="col", sharey=True)
    for line, series in zip(panels, SERIES, strict=True):
        for axes, level in zip(line, LEVELS, strict=True):
            draw(axes, ratios, series, level)
            style(axes)
            for label in axes.get_yticklabels():
                if label.get_text() in GROUPS:
                    label.set(fontweight="bold", color=INK)
    figure.text(
        0.03,
        0.966,
        "Loss limits breached, compared with the expected number",
        fontsize=15,
        fontweight="bold",
        color=INK,
    )
    figure.text(
        0.03,
        0.943,
        "1x is on target. To the right, limits were too low. To the left, too cautious.",
        fontsize=10.5,
        color=MUTED,
    )
    handles = [
        panels[0][0].scatter([], [], s=m.size, color=m.color, marker=m.marker, label=m.period)
        for m in MARKS
    ]
    figure.legend(
        handles=handles,
        loc="upper right",
        bbox_to_anchor=(0.985, 0.958),
        ncols=3,
        frameon=False,
        fontsize=10.5,
        labelcolor=INK,
    )
    figure.text(0.03, 0.02, SOURCES, fontsize=7.5, color=MUTED, linespacing=1.4)
    figure.subplots_adjust(left=0.215, right=0.98, top=0.885, bottom=0.1, wspace=0.06, hspace=0.18)
    figure.savefig(DOCS / "backtest.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
