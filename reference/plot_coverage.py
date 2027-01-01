"""Plot measured coverage by contract group.

Run from anywhere: python reference/plot_coverage.py
Reads docs/coverage.json and writes docs/coverage.png.
"""

import json
import sys
from dataclasses import dataclass
from pathlib import Path

import matplotlib as mpl
from matplotlib.axes import Axes
from matplotlib.figure import Figure

DOCS: Path = Path(__file__).resolve().parent.parent / "docs"
TARGET: float = 90.0
METHOD: str = "control"
PATHS: tuple[int, int] = (128, 2048)
INK: str = "#1c2127"
MUTED: str = "#4a5361"
GRID: str = "#e1e5ea"
CONFORMAL: str = "#2865bb"
NORMAL: str = "#c2681f"
PAYOFFS: dict[str, str] = {
    "european_call": "European call",
    "european_put": "European put",
    "asian_arithmetic_call": "Asian call, arithmetic",
    "asian_geometric_call": "Asian call, geometric",
    "up_and_out_call": "Up-and-out call",
}
STRIKE_GROUPS: dict[str, str] = {
    "common": "in the money",
    "uncommon": "0 to 1 sd out",
    "rare": "over 1 sd out",
}
BARRIER_GROUPS: dict[str, str] = {
    "common": "barrier under 1 sd",
    "uncommon": "barrier 1 to 2 sd",
    "rare": "barrier over 2 sd",
}


@dataclass(frozen=True)
class Point:
    """Coverage of one contract group, in percent."""

    label: str
    conformal: float
    normal: float


def load(paths: int) -> list[list[Point]]:
    """Return one list of groups per payoff."""
    rows = json.loads((DOCS / "coverage.json").read_text(encoding="utf-8"))
    found = {
        (row["payoff"], row["part"]): row
        for row in rows
        if (row["quantity"], row["feature"]) == ("price", "group")
        and (row["method"], row["paths"]) == (METHOD, paths)
    }
    blocks: list[list[Point]] = []
    for payoff in PAYOFFS:
        names = BARRIER_GROUPS if payoff == "up_and_out_call" else STRIKE_GROUPS
        blocks.append(
            [
                Point(name, 100 * row["conformal"], 100 * row["normal"])
                for group, name in names.items()
                for row in [found[payoff, group]]
            ]
        )
    return blocks


def draw(axes: Axes, blocks: list[list[Point]], paths: int, *, names: bool) -> None:
    """Draw one panel, with payoffs as blocks of three rows."""
    ticks: list[float] = []
    labels: list[str] = []
    for block, (title, points) in enumerate(zip(PAYOFFS.values(), blocks, strict=True)):
        top: float = -4.4 * block
        if names:
            axes.text(
                -0.02,
                top + 0.95,
                title,
                transform=axes.get_yaxis_transform(),
                ha="right",
                va="center",
                fontsize=10.5,
                fontweight="bold",
                color=INK,
            )
        for row, point in enumerate(points):
            y: float = top - row
            axes.plot([point.conformal, point.normal], [y, y], color=GRID, linewidth=2, zorder=1)
            axes.scatter(
                point.normal,
                y,
                s=58,
                marker="D",
                color=NORMAL,
                zorder=3,
                edgecolors="white",
                linewidths=1.2,
            )
            axes.scatter(
                point.conformal,
                y,
                s=74,
                color=CONFORMAL,
                zorder=4,
                edgecolors="white",
                linewidths=1.2,
            )
            ticks.append(y)
            labels.append(point.label)
    axes.axvline(TARGET, color=MUTED, linewidth=1, linestyle=(0, (4, 3)), zorder=0)
    axes.set_yticks(ticks, labels if names else [""] * len(ticks))
    axes.set_title(f"{paths:,} paths", fontsize=12, fontweight="bold", color=INK, loc="left")
    axes.set_ylim(-4.4 * (len(blocks) - 1) - 2.8, 1.6)


def style(axes: Axes) -> None:
    """Keep the frame and grid in the background."""
    axes.grid(visible=True, axis="x", color=GRID, linewidth=0.8)
    axes.set_axisbelow(True)
    axes.tick_params(length=0, labelsize=10, colors=MUTED)
    axes.xaxis.set_major_formatter(lambda value, _: f"{value:.0f}%")
    for spine in axes.spines.values():
        spine.set_visible(False)


def main() -> int:
    """Draw both panels and save the image."""
    mpl.rcParams["font.family"] = ["Inter", "DejaVu Sans"]
    figure: Figure = Figure(figsize=(10, 8.2), dpi=200, facecolor="white")
    panels = figure.subplots(1, 2, sharex=True)
    for index, (axes, paths) in enumerate(zip(panels, PATHS, strict=True)):
        draw(axes, load(paths), paths, names=index == 0)
        style(axes)
    figure.text(
        0.03,
        0.965,
        "Share of intervals that contain the true price",
        fontsize=15,
        fontweight="bold",
        color=INK,
    )
    figure.text(
        0.03,
        0.935,
        "Control variate on. Target 90%, dashed. Distances in standard deviations (sd).",
        fontsize=10.5,
        color=MUTED,
    )
    handles = [
        panels[0].scatter([], [], s=74, color=CONFORMAL, label="Conformal"),
        panels[0].scatter([], [], s=58, marker="D", color=NORMAL, label="Standard normal"),
    ]
    figure.legend(
        handles=handles,
        loc="upper right",
        bbox_to_anchor=(0.985, 0.985),
        ncols=2,
        frameon=False,
        fontsize=10.5,
        labelcolor=INK,
    )
    figure.subplots_adjust(left=0.215, right=0.98, top=0.875, bottom=0.05, wspace=0.06)
    figure.savefig(DOCS / "coverage.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
