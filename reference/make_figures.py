"""Redraw every figure that is made from data.

Run from anywhere: python reference/make_figures.py
"""

import sys

import plot_backtest
import plot_bits
import plot_coverage
import plot_heston


def main() -> int:
    """Draw each figure in turn. Stop at the first failure."""
    for figure in (plot_backtest, plot_bits, plot_coverage, plot_heston):
        status: int = figure.main()
        if status != 0:
            return status
    return 0


if __name__ == "__main__":
    sys.exit(main())
