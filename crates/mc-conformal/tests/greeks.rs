//! Greeks against closed forms and differences of the deterministic reference.

mod common;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::analytic::black_scholes_call_greeks;
use mc_conformal::{
    Contract, EngineError, Greeks, Market, Measured, Scheme, SimConfig, greeks, reference_price,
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
