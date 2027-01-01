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

/// Standard normal quantile.
///
/// # Errors
/// Returns [`EngineError::OutOfRange`] unless `1e-12 <= p <= 1 - 1e-12`.
pub fn norm_quantile(p: f64) -> Result<f64, EngineError> {
    in_range("probability", p, 1e-12, 1.0 - 1e-12, "inside (0, 1)")?;
    // One step of Halley's method takes the approximation to full precision.
    let first = norm_quantile_fast(p);
    let error = (norm_cdf(first) - p) / norm_pdf(first);
    Ok(first - error / (1.0 + 0.5 * first * error))
}

/// Evaluate a polynomial with the highest power first.
fn polynomial(x: f64, coefficients: &[f64]) -> f64 {
    coefficients.iter().fold(0.0, |sum, c| sum * x + c)
}

/// Standard normal quantile with relative error near 1e-9, by Acklam's rational
/// approximation. `p` must lie inside `(0, 1)`.
pub(crate) fn norm_quantile_fast(p: f64) -> f64 {
    const LOW: f64 = 0.02425;
    const CENTRE: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const CENTRE_BELOW: [f64; 6] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
        1.0,
    ];
    const TAIL: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const TAIL_BELOW: [f64; 5] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
        1.0,
    ];
    let tail = p.min(1.0 - p);
    if tail < LOW {
        let q = (-2.0 * tail.ln()).sqrt();
        let z = polynomial(q, &TAIL) / polynomial(q, &TAIL_BELOW);
        return if p < 0.5 { z } else { -z };
    }
    let q = p - 0.5;
    let r = q * q;
    q * polynomial(r, &CENTRE) / polynomial(r, &CENTRE_BELOW)
}

/// `E[max(X - strike, 0)]` for lognormal `X` with mean `forward` and log
/// standard deviation `sd`.
#[must_use]
pub fn lognormal_call(forward: f64, strike: f64, sd: f64) -> f64 {
    let d1 = (forward / strike).ln() / sd + 0.5 * sd;
    forward * norm_cdf(d1) - strike * norm_cdf(d1 - sd)
}

/// Undiscounted value of a call on lognormal `X`, with its first and second
/// derivatives in spot, when the mean of `X` is `growth * spot`.
#[must_use]
pub(crate) fn lognormal_call_profile(spot: f64, growth: f64, strike: f64, sd: f64) -> [f64; 3] {
    let forward = growth * spot;
    let d1 = (forward / strike).ln() / sd + 0.5 * sd;
    let share = norm_cdf(d1);
    let value = forward * share - strike * norm_cdf(d1 - sd);
    [value, growth * share, growth * norm_pdf(d1) / (spot * sd)]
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
    let (growth, sd) = geometric_average(market, maturity, steps);
    (-market.rate * maturity).exp() * lognormal_call(growth * market.spot, strike, sd)
}

/// Mean per unit of spot, and log standard deviation, of the geometric average
/// of prices at `steps` equal dates.
#[must_use]
pub(crate) fn geometric_average(market: &Market, maturity: f64, steps: u32) -> (f64, f64) {
    let m = f64::from(steps);
    let drift = market.rate - 0.5 * market.vol * market.vol;
    let mean = drift * maturity * (m + 1.0) / (2.0 * m);
    let variance = market.vol * market.vol * maturity * (m + 1.0) * (2.0 * m + 1.0) / (6.0 * m * m);
    ((mean + 0.5 * variance).exp(), variance.sqrt())
}

/// Mean of the arithmetic average of prices at `steps` equal dates.
#[must_use]
pub(crate) fn arithmetic_average_forward(market: &Market, maturity: f64, steps: u32) -> f64 {
    let dt = maturity / f64::from(steps);
    let total: f64 = (1..=steps).map(|i| (market.rate * dt * f64::from(i)).exp()).sum();
    market.spot * total / f64::from(steps)
}
