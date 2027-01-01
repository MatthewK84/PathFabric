"""Fast Monte Carlo prices and Greeks for exotic options, with honest error bars."""

from importlib.metadata import version

from pathfabric._engine import (
    Contract,
    Estimate,
    Greeks,
    Market,
    RandomContract,
    Simulation,
    conformal_quantile,
    greeks,
    outcomes,
    price,
    random_contract,
    reference_greeks,
    reference_price,
    sample_paths,
)

__version__: str = version("pathfabric")

__all__ = [
    "Contract",
    "Estimate",
    "Greeks",
    "Market",
    "RandomContract",
    "Simulation",
    "conformal_quantile",
    "greeks",
    "outcomes",
    "price",
    "random_contract",
    "reference_greeks",
    "reference_price",
    "sample_paths",
]
