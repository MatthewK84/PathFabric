//! Closed-form prices and Greeks.

use core::f64::consts::{PI, SQRT_2};

use crate::error::{EngineError, in_range};
use crate::market::Market;

/// Standard normal distribution function.
#[must_use]
pub fn norm_cdf(x: f64) -> f64 {
    0.5 * libm::erfc(-x / SQRT_2)
}

/// Standard normal density.
#[must_use]
pub fn norm_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

/// Standard normal quantile, by bisection.
///
/// # Errors
/// Returns [`EngineError::OutOfRange`] unless `1e-12 <= p <= 1 - 1e-12`.
pub fn norm_quantile(p: f64) -> Result<f64, EngineError> {
    in_range("probability", p, 1e-12, 1.0 - 1e-12, "inside (0, 1)")?;
    let (mut low, mut high) = (-8.0_f64, 8.0_f64);
    for _ in 0..80 {
        let mid = f64::midpoint(low, high);
        if norm_cdf(mid) < p {
            low = mid;
        } else {
            high = mid;
        }
    }
    Ok(f64::midpoint(low, high))
}

/// `E[max(X - strike, 0)]` for lognormal `X` with mean `forward` and log
/// standard deviation `sd`.
#[must_use]
pub fn lognormal_call(forward: f64, strike: f64, sd: f64) -> f64 {
    let d1 = (forward / strike).ln() / sd + 0.5 * sd;
    forward * norm_cdf(d1) - strike * norm_cdf(d1 - sd)
}

/// Black-Scholes call price.
#[must_use]
pub fn black_scholes_call(market: &Market, strike: f64, maturity: f64) -> f64 {
    let forward = market.spot * (market.rate * maturity).exp();
    let sd = market.vol * maturity.sqrt();
    (-market.rate * maturity).exp() * lognormal_call(forward, strike, sd)
}

/// Black-Scholes put price, by put-call parity.
#[must_use]
pub fn black_scholes_put(market: &Market, strike: f64, maturity: f64) -> f64 {
    let discounted_strike = strike * (-market.rate * maturity).exp();
    black_scholes_call(market, strike, maturity) - market.spot + discounted_strike
}

/// Black-Scholes delta, gamma and vega of a call.
#[must_use]
pub fn black_scholes_call_greeks(market: &Market, strike: f64, maturity: f64) -> [f64; 3] {
    let sd = market.vol * maturity.sqrt();
    let forward = market.spot * (market.rate * maturity).exp();
    let d1 = (forward / strike).ln() / sd + 0.5 * sd;
    let gamma = norm_pdf(d1) / (market.spot * sd);
    let vega = market.spot * norm_pdf(d1) * maturity.sqrt();
    [norm_cdf(d1), gamma, vega]
}

/// Price of a geometric-average Asian call observed at `steps` equal dates.
#[must_use]
pub fn geometric_asian_call(market: &Market, strike: f64, maturity: f64, steps: u32) -> f64 {
    let m = f64::from(steps);
    let drift = market.rate - 0.5 * market.vol * market.vol;
    let mean = drift * maturity * (m + 1.0) / (2.0 * m);
    let variance = market.vol * market.vol * maturity * (m + 1.0) * (2.0 * m + 1.0) / (6.0 * m * m);
    let forward = market.spot * (mean + 0.5 * variance).exp();
    (-market.rate * maturity).exp() * lognormal_call(forward, strike, variance.sqrt())
}

/// Mean of the arithmetic average of prices at `steps` equal dates.
#[must_use]
pub(crate) fn arithmetic_average_forward(market: &Market, maturity: f64, steps: u32) -> f64 {
    let dt = maturity / f64::from(steps);
    let total: f64 = (1..=steps).map(|i| (market.rate * dt * f64::from(i)).exp()).sum();
    market.spot * total / f64::from(steps)
}
