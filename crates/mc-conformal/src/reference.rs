//! Deterministic reference prices, by quadrature where no closed form exists.
//!
//! These prices carry no sampling noise. Conformal calibration scores the
//! Monte Carlo engine against them.

use crate::analytic::{
    black_scholes_call, black_scholes_put, geometric_asian_call, lognormal_call, norm_cdf, norm_pdf,
};
use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff};
use crate::numeric::count;

/// Tail cut-off, in standard deviations.
const TAIL: f64 = 8.5;
/// Grid points per one-step standard deviation, barrier pricer.
const BARRIER_RESOLUTION: f64 = 8.0;
/// Grid points per one-step standard deviation, Asian pricer.
const ASIAN_RESOLUTION: f64 = 3.0;
/// Densities below this carry no weight at double precision.
const NEGLIGIBLE: f64 = 1e-22;

/// One-step log-return distribution.
#[derive(Debug, Clone, Copy)]
struct Step {
    mean: f64,
    sd: f64,
}

impl Step {
    fn new(market: &Market, maturity: f64, steps: u32) -> Self {
        let dt = maturity / f64::from(steps);
        Self {
            mean: (market.rate - 0.5 * market.vol * market.vol) * dt,
            sd: market.vol * dt.sqrt(),
        }
    }
}

/// Evenly spaced grid.
#[derive(Debug, Clone, Copy)]
struct Grid {
    low: f64,
    width: f64,
    points: usize,
}

impl Grid {
    /// Cover `low..=high` with spacing at most `target`, using an even number
    /// of intervals so Simpson's rule applies.
    fn cover(low: f64, high: f64, target: f64) -> Self {
        let mut intervals = 2_usize;
        while (high - low) / count(intervals) > target {
            intervals += 2;
        }
        Self { low, width: (high - low) / count(intervals), points: intervals + 1 }
    }

    fn at(&self, i: usize) -> f64 {
        self.low + self.width * count(i)
    }

    fn simpson(&self, i: usize) -> f64 {
        let edge = i == 0 || i + 1 == self.points;
        let factor = if edge {
            1.0
        } else if i % 2 == 1 {
            4.0
        } else {
            2.0
        };
        factor * self.width / 3.0
    }
}

/// Reference price for any supported contract, monitored at `steps` dates.
///
/// # Errors
/// Returns [`EngineError`] when the market or contract is invalid, or when
/// `steps` is zero.
pub fn reference_price(
    market: &Market,
    contract: &Contract,
    steps: u32,
) -> Result<f64, EngineError> {
    contract.validate(market)?;
    if steps == 0 {
        return Err(EngineError::Unsupported("zero monitoring dates"));
    }
    let (strike, maturity) = (contract.strike, contract.maturity);
    Ok(match contract.payoff {
        Payoff::EuropeanCall => black_scholes_call(market, strike, maturity),
        Payoff::EuropeanPut => black_scholes_put(market, strike, maturity),
        Payoff::AsianGeometricCall => geometric_asian_call(market, strike, maturity, steps),
        Payoff::AsianArithmeticCall => arithmetic_asian_call(market, contract, steps),
        Payoff::UpAndOutCall { barrier } => up_and_out_call(market, contract, barrier, steps),
    })
}

/// Undiscounted value one step before expiry, given log price `x`.
fn last_step_value(x: f64, strike: f64, barrier: f64, step: Step) -> f64 {
    let forward = (x + step.mean + 0.5 * step.sd * step.sd).exp();
    let to_strike = (x + step.mean - strike.ln()) / step.sd;
    let to_barrier = (x + step.mean - barrier.ln()) / step.sd;
    let asset = norm_cdf(to_strike + step.sd) - norm_cdf(to_barrier + step.sd);
    let cash = norm_cdf(to_strike) - norm_cdf(to_barrier);
    forward * asset - strike * cash
}

/// Roll a value function back one monitoring date.
fn roll_back(values: &[f64], grid: Grid, step: Step, kernel: &[f64], reach: usize) -> Vec<f64> {
    (0..grid.points)
        .map(|i| {
            let first = i.saturating_sub(reach);
            let last = (i + reach).min(grid.points - 1);
            let offset = first + reach - i;
            let band = kernel.iter().skip(offset).zip(values.iter().enumerate().skip(first));
            band.take(last - first + 1).map(|(k, (j, v))| k * v * grid.simpson(j)).sum::<f64>()
                / step.sd
        })
        .collect()
}

/// Backward induction over monitoring dates in log price.
fn up_and_out_call(market: &Market, contract: &Contract, barrier: f64, steps: u32) -> f64 {
    let step = Step::new(market, contract.maturity, steps);
    let start = market.spot.ln();
    let discount = contract.discount(market);
    if steps == 1 {
        return discount * last_step_value(start, contract.strike, barrier, step);
    }
    let spread = TAIL * step.sd * f64::from(steps).sqrt();
    let drift = (step.mean * f64::from(steps)).abs();
    let high = barrier.ln().min(start + spread + drift);
    let grid = Grid::cover(start - spread - drift, high, step.sd / BARRIER_RESOLUTION);
    let span = TAIL * step.sd + step.mean.abs();
    let reach = (1..grid.points).find(|&k| count(k) * grid.width > span).unwrap_or(grid.points);
    let kernel: Vec<f64> = (0..=2 * reach)
        .map(|k| norm_pdf(((count(k) - count(reach)) * grid.width - step.mean) / step.sd))
        .collect();
    let mut values: Vec<f64> = (0..grid.points)
        .map(|i| last_step_value(grid.at(i), contract.strike, barrier, step))
        .collect();
    for _ in 2..steps {
        values = roll_back(&values, grid, step, &kernel, reach);
    }
    let total: f64 = values
        .iter()
        .enumerate()
        .map(|(j, v)| v * grid.simpson(j) * norm_pdf((grid.at(j) - start - step.mean) / step.sd))
        .sum();
    discount * total / step.sd
}

/// Density of `R * (1 + exp(Y))` in logs, given the density of `Y`.
fn push_density(density: &[f64], grid: Grid, step: Step) -> Vec<f64> {
    let mut next = vec![0.0; grid.points];
    let mut first = 0;
    for (j, mass) in density.iter().enumerate().filter(|(_, mass)| **mass > NEGLIGIBLE) {
        let centre = step.mean + grid.at(j).exp().ln_1p();
        let weight = mass * grid.width / step.sd;
        // Centres rise with `j`, so the window only ever moves right.
        while first < grid.points && grid.at(first) < centre - TAIL * step.sd {
            first += 1;
        }
        for (i, slot) in next.iter_mut().enumerate().skip(first) {
            let z = (grid.at(i) - centre) / step.sd;
            if z > TAIL {
                break;
            }
            *slot += weight * norm_pdf(z);
        }
    }
    next
}

/// Carverhill-Clewlow recursion, run as a loop.
///
/// The price sum factors as `S0 * R1 * (1 + R2 * (1 + ...))`, so the log of
/// each nested term follows a one-dimensional convolution.
fn arithmetic_asian_call(market: &Market, contract: &Contract, steps: u32) -> f64 {
    if steps == 1 {
        return black_scholes_call(market, contract.strike, contract.maturity);
    }
    let step = Step::new(market, contract.maturity, steps);
    let m = f64::from(steps);
    let drift = (step.mean * m).abs();
    let low = -TAIL * step.sd - step.mean.abs();
    let high = m.ln() + TAIL * step.sd * m.sqrt() + drift;
    let grid = Grid::cover(low, high, step.sd / ASIAN_RESOLUTION);
    let mut density: Vec<f64> =
        (0..grid.points).map(|i| norm_pdf((grid.at(i) - step.mean) / step.sd) / step.sd).collect();
    for _ in 2..steps {
        density = push_density(&density, grid, step);
    }
    let growth = (step.mean + 0.5 * step.sd * step.sd).exp();
    let value: f64 = density
        .iter()
        .enumerate()
        .map(|(j, mass)| {
            let forward = market.spot / m * (1.0 + grid.at(j).exp()) * growth;
            mass * lognormal_call(forward, contract.strike, step.sd)
        })
        .sum();
    contract.discount(market) * value * grid.width
}
