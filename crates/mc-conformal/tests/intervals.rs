//! Intervals built from a single run.

mod common;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::calibration::{PayoffKind, Rarity, STANDARD_BOX};
use mc_conformal::intervals::RunMethod;
use mc_conformal::{EngineError, price, sample};

#[test]
fn a_sample_reproduces_the_price() -> TestResult {
    for payoff in PAYOFFS {
        for (antithetic, control) in [(false, false), (true, false), (false, true), (true, true)] {
            let settings = config(4_096, 50, antithetic, control);
            let run = sample(&MARKET, &contract(payoff), &settings)?;
            let want = price(&MARKET, &contract(payoff), &settings)?;
            let units = f64::from(settings.paths / if antithetic { 2 } else { 1 });
            let mean = run.values().iter().sum::<f64>() / units;
            assert!((mean - want.price).abs() < 1e-9, "{payoff:?}: {mean} vs {want:?}");
            let (got, expected) =
                (run.interval(RunMethod::Normal, 0.9)?, want.normal_interval(0.9)?);
            assert!((got.lower - expected.lower).abs() < 1e-9, "{payoff:?}");
            assert!((got.upper - expected.upper).abs() < 1e-9, "{payoff:?}");
        }
    }
    Ok(())
}

#[test]
fn student_t_widens_by_the_published_ratio() -> TestResult {
    // For 127 degrees of freedom, the 95% quantile is 1.656940.
    let run = sample(&MARKET, &contract(PAYOFFS[0]), &config(128, 1, false, false))?;
    let ratio = run.interval(RunMethod::StudentT, 0.9)?.width()
        / run.interval(RunMethod::Normal, 0.9)?.width();
    assert!((ratio - 1.656_940 / 1.644_854).abs() < 1e-5, "{ratio}");
    Ok(())
}

#[test]
fn skewness_moves_the_interval_toward_the_long_tail() -> TestResult {
    let run = sample(&MARKET, &contract(PAYOFFS[0]), &config(128, 1, false, false))?;
    let normal = run.interval(RunMethod::Normal, 0.9)?;
    for method in [RunMethod::Skewness, RunMethod::Bootstrap] {
        let corrected = run.interval(method, 0.9)?;
        assert!(corrected.lower > normal.lower, "{method:?}: {corrected:?} vs {normal:?}");
        assert!(corrected.upper > normal.upper, "{method:?}: {corrected:?} vs {normal:?}");
    }
    Ok(())
}

#[test]
fn skewness_correction_helps_unlikely_payoffs() -> TestResult {
    let kind = PayoffKind::AsianArithmeticCall;
    let settings = config(512, 12, false, false);
    let (mut normal, mut corrected, mut trials) = (0.0, 0.0, 0.0);
    for index in 0..3_000 {
        let draw = STANDARD_BOX.draw(kind, 12, 78, index)?;
        if draw.rarity() != Rarity::Rare {
            continue;
        }
        let run = draw.sample(&settings)?;
        normal += f64::from(run.interval(RunMethod::Normal, 0.9)?.contains(draw.truth));
        corrected += f64::from(run.interval(RunMethod::Skewness, 0.9)?.contains(draw.truth));
        trials += 1.0;
    }
    let (normal, corrected) = (normal / trials, corrected / trials);
    assert!(corrected > normal + 0.02, "{corrected} vs {normal}");
    assert!((corrected - 0.9).abs() < 0.04, "{corrected}");
    Ok(())
}

#[test]
fn constant_runs_and_bad_requests_are_handled() -> Result<(), EngineError> {
    // No path pays, so every method collapses to a point at zero.
    let worthless = mc_conformal::Contract { strike: 1e6, ..contract(PAYOFFS[0]) };
    let run = sample(&MARKET, &worthless, &config(128, 1, false, false))?;
    for method in RunMethod::ALL {
        let interval = run.interval(method, 0.9)?;
        assert!(interval.width().abs() < f64::EPSILON, "{method:?}: {interval:?}");
        assert!(run.interval(method, 1.0).is_err());
    }
    let tiny = sample(&MARKET, &worthless, &config(8, 1, false, false))?;
    assert!(tiny.interval(RunMethod::Normal, 0.9).is_err());
    Ok(())
}
