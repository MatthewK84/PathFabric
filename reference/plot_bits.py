"""Plot how rounding each stage of the hardware pricer moves the price.

Run from anywhere: python reference/plot_bits.py
Reads docs/bits.json and writes docs/bits.png.
"""

import json
import sys
from dataclasses import dataclass

from matplotlib.ticker import MultipleLocator

from chart_style import DOCS, GRID, INK, MUTED, new_figure, style

TARGET: float = 1e-4


@dataclass(frozen=True)
class Stage:
    """How one stage is drawn."""

    key: str
    label: str
    color: str
    marker: str


STAGES: tuple[Stage, ...] = (
    Stage("price", "Prices", "#2865bb", "o"),
    Stage("log", "Log prices", "#c2681f", "D"),
    Stage("normal", "Normal draws", INK, "s"),
)


def load() -> dict[str, dict[int, float]]:
    """Return the largest shift for each stage and number of bits."""
    rows = json.loads((DOCS / "bits.json").read_text(encoding="utf-8"))
    return {
        stage.key: {row["bits"]: row["largest"] for row in rows if row["stage"] == stage.key}
        for stage in STAGES
    }


def main() -> int:
    """Draw the chart and save it."""
    shifts = load()
    figure = new_figure(5.6)
    axes = figure.subplots()
    for stage in STAGES:
        points = shifts[stage.key]
        axes.plot(
            list(points),
            list(points.values()),
            color=stage.color,
            marker=stage.marker,
            markersize=7,
            markeredgecolor="white",
            linewidth=2,
        )
        axes.annotate(
            stage.label,
            (4, points[4]),
            xytext=(-12, -4),
            textcoords="offset points",
            ha="right",
            fontsize=11,
            fontweight="bold",
            color=INK,
        )
    axes.axhline(TARGET, color=MUTED, linewidth=1, linestyle=(0, (4, 3)))
    axes.text(26, TARGET * 1.12, "Target: 0.0001", ha="right", fontsize=10.5, color=MUTED)
    axes.set_yscale("log")
    axes.set_xlim(0.4, 26.6)
    axes.tick_params(which="minor", length=0)
    axes.yaxis.set_major_formatter(lambda value, _: f"${value:g}")
    axes.xaxis.set_major_locator(MultipleLocator(2))
    axes.set_xlabel("Fraction bits kept at that stage", fontsize=10.5, color=MUTED)
    style(axes)
    axes.grid(visible=True, axis="y", color=GRID, linewidth=0.8)
    title = "Prices need about 14 fraction bits. Logs and random draws need fewer"
    figure.text(0.03, 0.935, title, fontsize=15, fontweight="bold", color=INK)
    note = "Largest price change from rounding one stage, over 32 Asian calls on a $100 spot"
    figure.text(0.03, 0.885, note, fontsize=10.5, color=MUTED)
    figure.subplots_adjust(left=0.085, right=0.975, top=0.85, bottom=0.11)
    figure.savefig(DOCS / "bits.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
