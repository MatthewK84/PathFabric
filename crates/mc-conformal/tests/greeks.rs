//! Greeks against closed forms and differences of the deterministic reference.

mod common;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::analytic::black_scholes_call_greeks;
use mc_conformal::{
    Contract, EngineError, Greeks, Market, Measured, Payoff, Scheme, SimConfig, greeks,
    greeks_series, reference_greeks, reference_price,
};

fn assert_close(label: &str, got: Measured, want: f64, slack: f64) {
    let allowed = 4.0 * got.std_error + slack;
    assert!(
        (got.value - want).abs() < allowed,
        "{label}: got {} +/- {}, want {want}",
        got.value,
        got.std_error
    );
}

/// Central differences of the noise-free price.
fn bumped(contract: &Contract, steps: u32) -> Result<[f64; 3], EngineError> {
    let at =
        |spot: f64, vol: f64| reference_price(&Market { spot, vol, ..MARKET }, contract, steps);
    let (h, v) = (0.05, 1e-3);
    let (up, mid, down) = (at(100.0 + h, 0.2)?, at(100.0, 0.2)?, at(100.0 - h, 0.2)?);
    let vega = (at(100.0, 0.2 + v)? - at(100.0, 0.2 - v)?) / (2.0 * v);
    Ok([(up - down) / (2.0 * h), (up - 2.0 * mid + down) / (h * h), vega])
}

fn compare(label: &str, got: &Greeks, want: [f64; 3]) {
    assert_close(&format!("{label} delta"), got.delta, want[0], 1e-5);
    assert_close(&format!("{label} gamma"), got.gamma, want[1], 1e-5);
    assert_close(&format!("{label} vega"), got.vega, want[2], 1e-3);
}

#[test]
fn european_call_matches_black_scholes() -> TestResult {
    let got = greeks(&MARKET, &contract(PAYOFFS[0]), &config(400_000, 1, true, false))?;
    compare("european", &got, black_scholes_call_greeks(&MARKET, 100.0, 1.0));
    assert!(got.gamma.std_error < 1e-3);
    Ok(())
}

#[test]
fn every_payoff_matches_bump_and_reprice() -> TestResult {
    for payoff in PAYOFFS {
        for antithetic in [false, true] {
            let got = greeks(&MARKET, &contract(payoff), &config(400_000, 12, antithetic, false))?;
            compare(&format!("{payoff:?}"), &got, bumped(&contract(payoff), 12)?);
        }
    }
    Ok(())
}

#[test]
fn euler_is_rejected() {
    let settings = SimConfig { scheme: Scheme::Euler, ..config(1_000, 10, false, false) };
    assert!(greeks(&MARKET, &contract(PAYOFFS[0]), &settings).is_err());
}

/// Barriers from under one to about three standard deviations away.
const BARRIERS: [f64; 4] = [108.0, 130.0, 150.0, 180.0];

#[test]
fn barrier_greeks_match_at_every_distance() -> TestResult {
    for barrier in BARRIERS {
        let terms = contract(Payoff::UpAndOutCall { barrier });
        for antithetic in [false, true] {
            let got = greeks(&MARKET, &terms, &config(100_000, 50, antithetic, false))?;
            compare(&format!("barrier {barrier}"), &got, bumped(&terms, 50)?);
        }
    }
    Ok(())
}

#[test]
fn barrier_greeks_are_precise_at_demo_settings() -> TestResult {
    // Likelihood ratios gave errors of 0.026, 0.013 and 3.7 here.
    let got = greeks(&MARKET, &contract(PAYOFFS[4]), &config(8_192, 50, false, false))?;
    assert!(got.delta.std_error < 0.0026, "{got:?}");
    assert!(got.gamma.std_error < 0.0007, "{got:?}");
    assert!(got.vega.std_error < 0.5, "{got:?}");
    Ok(())
}

#[test]
fn barrier_greeks_work_with_very_few_steps() -> TestResult {
    for steps in [1, 2, 3] {
        let terms = contract(PAYOFFS[4]);
        let got = greeks(&MARKET, &terms, &config(50_000, steps, false, false))?;
        compare(&format!("{steps} steps"), &got, bumped(&terms, steps)?);
    }
    Ok(())
}

#[test]
fn barrier_greek_errors_are_honest() -> TestResult {
    // The share of 90% intervals that hold the true value, over many seeds.
    let terms = contract(PAYOFFS[4]);
    let want = bumped(&terms, 50)?;
    let mut hits = [0.0; 3];
    for seed in 0..400 {
        let got = greeks(&MARKET, &terms, &SimConfig { seed, ..config(2_048, 50, false, false) })?;
        for ((hit, greek), truth) in hits.iter_mut().zip([got.delta, got.gamma, got.vega]).zip(want)
        {
            *hit += f64::from((greek.value - truth).abs() < 1.645 * greek.std_error) / 400.0;
        }
    }
    assert!(hits.iter().all(|h| *h > 0.83 && *h < 0.96), "{hits:?}");
    Ok(())
}

#[test]
fn reference_greeks_match_closed_forms() -> TestResult {
    let exact = black_scholes_call_greeks(&MARKET, 100.0, 1.0);
    // A barrier out of reach and a one-date average both give a European call.
    let far = contract(Payoff::UpAndOutCall { barrier: 2_000.0 });
    for (terms, steps) in
        [(contract(PAYOFFS[0]), 50), (far, 50), (far, 1), (contract(PAYOFFS[2]), 1)]
    {
        let got = reference_greeks(&MARKET, &terms, steps)?;
        for (value, want) in got.iter().zip(exact) {
            assert!((value - want).abs() < 1e-5 * want.abs().max(1.0), "{got:?} vs {exact:?}");
        }
    }
    let put = reference_greeks(&MARKET, &contract(PAYOFFS[1]), 50)?;
    assert!((put[0] - exact[0] + 1.0).abs() < 1e-12, "{put:?}");
    assert!((put[1] - exact[1]).abs() < 1e-12, "{put:?}");
    Ok(())
}

#[test]
fn reference_greeks_match_differences_of_the_price() -> TestResult {
    for payoff in PAYOFFS {
        for steps in [1, 2, 50] {
            let got = reference_greeks(&MARKET, &contract(payoff), steps)?;
            let want = bumped(&contract(payoff), steps)?;
            assert!((got[0] - want[0]).abs() < 1e-5, "{payoff:?} {steps}: {got:?} vs {want:?}");
            assert!((got[1] - want[1]).abs() < 1e-5, "{payoff:?} {steps}: {got:?} vs {want:?}");
            assert!((got[2] - want[2]).abs() < 1e-2, "{payoff:?} {steps}: {got:?} vs {want:?}");
        }
    }
    Ok(())
}

#[test]
fn greek_checkpoints_equal_separate_runs() -> TestResult {
    let settings = config(1_024, 50, true, false);
    for payoff in [PAYOFFS[2], PAYOFFS[4]] {
        let series = greeks_series(&MARKET, &contract(payoff), &settings, &[128, 1_024])?;
        for (got, paths) in series.iter().zip([128, 1_024]) {
            let alone = greeks(&MARKET, &contract(payoff), &SimConfig { paths, ..settings })?;
            assert_eq!(*got, alone);
        }
    }
    assert!(greeks_series(&MARKET, &contract(PAYOFFS[4]), &settings, &[100]).is_err());
    Ok(())
}
