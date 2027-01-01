"""Colors, fonts and axes shared by every chart."""

from pathlib import Path

import matplotlib as mpl
from matplotlib.axes import Axes
from matplotlib.figure import Figure

DOCS: Path = Path(__file__).resolve().parent.parent / "docs"
INK: str = "#1c2127"
MUTED: str = "#4a5361"
GRID: str = "#e1e5ea"


def new_figure(height: float) -> Figure:
    """Return a blank figure, ten inches wide."""
    mpl.rcParams["font.family"] = ["Inter", "DejaVu Sans"]
    return Figure(figsize=(10, height), dpi=200, facecolor="white")


def style(axes: Axes) -> None:
    """Keep the frame and grid in the background."""
    axes.grid(visible=True, axis="x", color=GRID, linewidth=0.8)
    axes.set_axisbelow(True)
    axes.tick_params(length=0, labelsize=10, colors=MUTED)
    for spine in axes.spines.values():
        spine.set_visible(False)
