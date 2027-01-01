"""The contract every implementation prices, and the result each one returns."""

from dataclasses import dataclass


@dataclass(frozen=True)
class AsianCall:
    """Arithmetic-average Asian call, observed at equally spaced dates."""

    spot: float
    strike: float
    rate: float
    vol: float
    maturity: float
    steps: int


@dataclass(frozen=True)
class Result:
    """Price estimate with its standard error."""

    price: float
    std_error: float


CONTRACT: AsianCall = AsianCall(
    spot=100.0, strike=100.0, rate=0.05, vol=0.2, maturity=1.0, steps=50
)
# Deterministic quadrature price of CONTRACT, pinned in the Rust tests.
TRUE_PRICE: float = 5.857_49
PATHS: int = 20_000
