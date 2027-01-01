"""The Python package returns what the Rust engine returns."""

import threading

import numpy as np
import pytest

import pathfabric as pf

MARKET = pf.Market(spot=100, rate=0.05, vol=0.2)
ASIAN = pf.Contract("asian_arithmetic_call", strike=100, maturity=1)
BARRIER = pf.Contract("up_and_out_call", strike=100, maturity=1, barrier=130)
SIMULATION = pf.Simulation(paths=8192, steps=50, seed=7)


def test_golden_values() -> None:
    """The same constants are pinned in crates/pathfabric/tests/golden.rs."""
    barrier = pf.price(MARKET, BARRIER, SIMULATION)
    assert barrier.value == pytest.approx(3.7868415300, abs=1e-9)
    assert barrier.std_error == pytest.approx(0.0593021531, abs=1e-9)
    assert pf.reference_price(MARKET, BARRIER) == pytest.approx(3.8218857565, abs=1e-9)
    asian = pf.price(MARKET, ASIAN, SIMULATION)
    assert asian.value == pytest.approx(5.8583119987, abs=1e-9)
    assert asian.std_error == pytest.approx(0.0025121751, abs=1e-9)


def test_greeks_agree_with_their_references() -> None:
    """Each Greek lies within four standard errors of its exact value."""
    found = pf.greeks(MARKET, BARRIER, SIMULATION)
    exact = pf.reference_greeks(MARKET, BARRIER)
    for estimate, truth in zip((found.delta, found.gamma, found.vega), exact, strict=True):
        assert abs(estimate.value - truth) < 4 * estimate.std_error


def test_arrays_have_the_right_shape() -> None:
    """Outcomes and paths come back as NumPy arrays of doubles."""
    terminal, payoff = pf.outcomes(MARKET, ASIAN, SIMULATION)
    assert terminal.shape == payoff.shape == (8192,)
    assert terminal.dtype == payoff.dtype == np.float64
    paths = pf.sample_paths(MARKET, ASIAN, SIMULATION, count=12)
    assert paths.shape == (12, 51)
    assert np.all(paths[:, 0] == 100)


def test_quantiles_read_any_array() -> None:
    """A view with gaps works as well as a packed array."""
    scores = np.arange(1.0, 200.0)
    assert pf.conformal_quantile(scores, 0.9) == 180
    assert pf.conformal_quantile(scores[::-2], 0.9) == pytest.approx(181)


def test_random_contracts_carry_their_price() -> None:
    """A drawn contract knows its exact price and its group."""
    drawn = pf.random_contract("asian_arithmetic_call", seed=1, index=0)
    steps = 50
    assert drawn.truth == pf.reference_price(drawn.market, drawn.contract, steps)
    assert drawn.group in {"common", "uncommon", "rare"}
    small, large = drawn.estimate([128, 8192])
    assert large.std_error < small.std_error
    assert large.score(drawn.truth) >= 0


def test_bad_inputs_raise_value_errors() -> None:
    """Errors name the bad input."""
    with pytest.raises(ValueError, match="vol is"):
        pf.Market(spot=100, rate=0.05, vol=-1)
    with pytest.raises(ValueError, match="paths is"):
        pf.Simulation(paths=1)
    with pytest.raises(ValueError, match="needs a barrier"):
        pf.Contract("up_and_out_call", strike=100, maturity=1)
    with pytest.raises(ValueError, match="strike is"):
        pf.price(MARKET, pf.Contract("european_call", strike=-1, maturity=1), SIMULATION)


def test_pricing_releases_the_interpreter_lock() -> None:
    """Python keeps running while another thread prices."""
    finished = threading.Event()

    def work() -> None:
        pf.price(MARKET, BARRIER, pf.Simulation(paths=3_000_000, seed=1))
        finished.set()

    thread = threading.Thread(target=work)
    thread.start()
    turns = 0
    while not finished.wait(0.001):
        turns += 1
    thread.join()
    # Windows waits about 16 ms at a time. A held lock would allow one turn.
    assert turns > 3


def test_objects_describe_themselves() -> None:
    """A printed object reads like the code that made it."""
    assert repr(MARKET) == "Market(spot=100, rate=0.05, vol=0.2)"
    assert repr(ASIAN) == "Contract('asian_arithmetic_call', strike=100, maturity=1)"
    assert repr(BARRIER).endswith("maturity=1, barrier=130)")
    assert repr(SIMULATION).endswith("seed=7, antithetic=False, control=True)")
