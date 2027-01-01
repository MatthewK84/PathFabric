"""QuantLib's own Monte Carlo engine for discrete arithmetic Asian options."""

import math

import QuantLib

from contract import AsianCall, Result

DAYS_PER_STEP: int = 7


def build_option(option: AsianCall, paths: int, seed: int, *, control: bool) -> QuantLib.Instrument:
    """Describe the contract to QuantLib.

    QuantLib dates are whole days, so the steps are seven days apart. Scaling
    the rate and volatility to that calendar leaves the price unchanged.
    """
    today: QuantLib.Date = QuantLib.Date(1, 1, 2027)
    QuantLib.Settings.instance().evaluationDate = today
    count: QuantLib.DayCounter = QuantLib.Actual365Fixed()
    years: float = DAYS_PER_STEP * option.steps / 365.0
    scale: float = option.maturity / years
    dates: list[QuantLib.Date] = [today + DAYS_PER_STEP * (i + 1) for i in range(option.steps)]
    rates = QuantLib.YieldTermStructureHandle(
        QuantLib.FlatForward(today, option.rate * scale, count)
    )
    vols = QuantLib.BlackVolTermStructureHandle(
        QuantLib.BlackConstantVol(
            today, QuantLib.NullCalendar(), option.vol * math.sqrt(scale), count
        )
    )
    spot = QuantLib.QuoteHandle(QuantLib.SimpleQuote(option.spot))
    process = QuantLib.BlackScholesProcess(spot, rates, vols)
    instrument = QuantLib.DiscreteAveragingAsianOption(
        QuantLib.Average.Arithmetic,
        0.0,
        0,
        dates,
        QuantLib.PlainVanillaPayoff(QuantLib.Option.Call, option.strike),
        QuantLib.EuropeanExercise(dates[-1]),
    )
    engine = QuantLib.MCDiscreteArithmeticAPEngine(
        process, "pseudorandom", controlVariate=control, requiredSamples=paths, seed=seed
    )
    instrument.setPricingEngine(engine)
    return instrument


def price(option: AsianCall, paths: int, seed: int, *, control: bool) -> Result:
    """Price the option with QuantLib."""
    instrument: QuantLib.Instrument = build_option(option, paths, seed, control=control)
    return Result(float(instrument.NPV()), float(instrument.errorEstimate()))
