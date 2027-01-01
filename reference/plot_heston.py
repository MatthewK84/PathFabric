"""Plot constant-volatility intervals in a market with random volatility.

Run from anywhere: python reference/plot_heston.py
Reads docs/heston.json and writes docs/heston.png.
"""

import json
import sys
from dataclasses import dataclass

from matplotlib.axes import Axes

from chart_style import DOCS, GRID, INK, MUTED, new_figure, style

MATURITY: str = "1 year"
LEVELS: dict[float, tuple[str, str]] = {
    0.99: ("#c2681f", "D"),
    0.9: ("#2865bb", "o"),
    0.8: (INK, "s"),
}


@dataclass(frozen=True)
class Curve:
    """One interval level against the volatility of volatility."""

    level: float
    vols: list[float]
    coverage: list[float]
    losses: list[float]


def load() -> list[Curve]:
    """Read one maturity. Losses are relative to the rate that was designed."""
    rows = json.loads((DOCS / "heston.json").read_text(encoding="utf-8"))
    curves: list[Curve] = []
    for level in LEVELS:
        own = [row for row in rows if row["maturity"] == MATURITY and row["level"] == level]
        vols = [row["vol_of_vol"] for row in own]
        coverage = [100 * row["coverage"] for row in own]
        losses = [row["below"] / ((1 - level) / 2) for row in own]
        curves.append(Curve(level, vols, coverage, losses))
    return curves


def draw(axes: Axes, curve: Curve, values: list[float]) -> None:
    """Draw one curve."""
    color, marker = LEVELS[curve.level]
    axes.plot(
        curve.vols,
        values,
        color=color,
        marker=marker,
        markersize=6,
        markeredgecolor="white",
        linewidth=2,
    )
    axes.annotate(
        f"{curve.level:.0%}",
        (curve.vols[-1], values[-1]),
        xytext=(9, -4),
        textcoords="offset points",
        fontsize=11,
        fontweight="bold",
        color=INK,
    )


def main() -> int:
    """Draw both panels and save them."""
    figure = new_figure(5.0)
    left, right = figure.subplots(1, 2)
    for curve in load():
        draw(left, curve, curve.coverage)
        draw(right, curve, curve.losses)
        left.axhline(100 * curve.level, color=MUTED, linewidth=1, linestyle=(0, (4, 3)))
    right.axhline(1, color=MUTED, linewidth=1, linestyle=(0, (4, 3)))
    left.set_ylim(76, 101)
    left.yaxis.set_major_formatter(lambda value, _: f"{value:.0f}%")
    right.set_ylim(0, 7.5)
    right.yaxis.set_major_formatter(lambda value, _: f"{value:.0f}x")
    titles = ("Share of prices inside the interval", "Large losses missed, against the plan")
    for axes, title in zip((left, right), titles, strict=True):
        axes.set_title(title, loc="left", fontsize=12, fontweight="bold", color=INK, pad=10)
        axes.set_xlim(-0.03, 1.13)
        axes.set_xlabel("Volatility of volatility", fontsize=10.5, color=MUTED)
        style(axes)
        axes.grid(visible=True, axis="y", color=GRID, linewidth=0.8)
    title = "Random volatility can look harmless while large losses slip through"
    figure.text(0.03, 0.935, title, fontsize=15, fontweight="bold", color=INK)
    note = "One-year intervals built for a constant 20% volatility. Dashed lines show the plan"
    figure.text(0.03, 0.88, note, fontsize=10.5, color=MUTED)
    figure.subplots_adjust(left=0.06, right=0.985, top=0.77, bottom=0.12, wspace=0.14)
    figure.savefig(DOCS / "heston.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
