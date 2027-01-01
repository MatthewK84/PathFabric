from typing import Literal, TypeAlias, final

import numpy as np
from numpy.typing import NDArray

_Payoff: TypeAlias = Literal[
    "european_call",
    "european_put",
    "asian_arithmetic_call",
    "asian_geometric_call",
    "up_and_out_call",
]
_Group: TypeAlias = Literal["common", "uncommon", "rare"]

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

@final
class Market:
    def __new__(cls, spot: float, rate: float, vol: float) -> Market: ...
    @property
    def spot(self) -> float: ...
    @property
    def rate(self) -> float: ...
    @property
    def vol(self) -> float: ...

@final
class Contract:
    def __new__(
        cls, payoff: _Payoff, strike: float, maturity: float, barrier: float | None = None
    ) -> Contract: ...
    @property
    def payoff(self) -> _Payoff: ...
    @property
    def strike(self) -> float: ...
    @property
    def maturity(self) -> float: ...
    @property
    def barrier(self) -> float | None: ...

@final
class Simulation:
    def __new__(
        cls,
        paths: int = 65536,
        steps: int = 50,
        seed: int = 0,
        *,
        antithetic: bool = False,
        control: bool = True,
    ) -> Simulation: ...
    @property
    def paths(self) -> int: ...
    @property
    def steps(self) -> int: ...
    @property
    def seed(self) -> int: ...
    @property
    def antithetic(self) -> bool: ...
    @property
    def control(self) -> bool: ...

@final
class Estimate:
    @property
    def value(self) -> float: ...
    @property
    def std_error(self) -> float: ...
    def normal_interval(self, level: float = 0.9) -> tuple[float, float]: ...
    def calibrated_interval(self, quantile: float) -> tuple[float, float]: ...
    def score(self, truth: float) -> float: ...

@final
class Greeks:
    @property
    def delta(self) -> Estimate: ...
    @property
    def gamma(self) -> Estimate: ...
    @property
    def vega(self) -> Estimate: ...

@final
class RandomContract:
    @property
    def market(self) -> Market: ...
    @property
    def contract(self) -> Contract: ...
    @property
    def truth(self) -> float: ...
    @property
    def group(self) -> _Group: ...
    def estimate(
        self, paths: list[int], *, antithetic: bool = False, control: bool = True
    ) -> list[Estimate]: ...

def price(market: Market, contract: Contract, simulation: Simulation) -> Estimate: ...
def greeks(market: Market, contract: Contract, simulation: Simulation) -> Greeks: ...
def reference_price(market: Market, contract: Contract, steps: int = 50) -> float: ...
def reference_greeks(
    market: Market, contract: Contract, steps: int = 50
) -> tuple[float, float, float]: ...
def outcomes(
    market: Market, contract: Contract, simulation: Simulation
) -> tuple[NDArray[np.float64], NDArray[np.float64]]: ...
def sample_paths(
    market: Market, contract: Contract, simulation: Simulation, count: int = 100
) -> NDArray[np.float64]: ...
def conformal_quantile(scores: NDArray[np.float64], level: float) -> float: ...
def random_contract(payoff: _Payoff, seed: int, index: int) -> RandomContract: ...
