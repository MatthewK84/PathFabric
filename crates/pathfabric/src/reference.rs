//! Deterministic reference prices, by quadrature where no closed form exists.
//!
//! These prices carry no sampling noise. Conformal calibration scores the
//! Monte Carlo engine against them.

use crate::analytic::{geometric_average, lognormal_call_profile, norm_cdf, norm_pdf};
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
/// Relative volatility bump for reference vega.
const VOL_BUMP: f64 = 1e-3;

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
    spot_profile(market, contract, steps).map(|[price, _, _]| price)
}

/// Reference delta, gamma and vega, in that order.
///
/// Delta and gamma come from the same pass as the price. Vega is a central
/// difference, which is accurate because the price carries no noise.
///
/// # Errors
/// Returns [`EngineError`] for the inputs that [`reference_price`] rejects.
pub fn reference_greeks(
    market: &Market,
    contract: &Contract,
    steps: u32,
) -> Result<[f64; 3], EngineError> {
    let [_, delta, gamma] = spot_profile(market, contract, steps)?;
    let bump = VOL_BUMP * market.vol;
    let at = |vol: f64| reference_price(&Market { vol, ..*market }, contract, steps);
    Ok([delta, gamma, (at(market.vol + bump)? - at(market.vol - bump)?) / (2.0 * bump)])
}

/// Price with its first and second derivatives in spot.
fn spot_profile(market: &Market, contract: &Contract, steps: u32) -> Result<[f64; 3], EngineError> {
    contract.validate(market)?;
    if steps == 0 {
        return Err(EngineError::Unsupported("zero monitoring dates"));
    }
    let discount = contract.discount(market);
    let european = || {
        let growth = (market.rate * contract.maturity).exp();
        let sd = market.vol * contract.maturity.sqrt();
        lognormal_call_profile(market.spot, growth, contract.strike, sd)
    };
    let undiscounted = match contract.payoff {
        Payoff::EuropeanCall => european(),
        Payoff::EuropeanPut => {
            // Put-call parity.
            let [value, slope, curvature] = european();
            let growth = (market.rate * contract.maturity).exp();
            [value - growth * market.spot + contract.strike, slope - growth, curvature]
        }
        Payoff::AsianGeometricCall => {
            let (growth, sd) = geometric_average(market, contract.maturity, steps);
            lognormal_call_profile(market.spot, growth, contract.strike, sd)
        }
        Payoff::AsianArithmeticCall if steps == 1 => european(),
        Payoff::AsianArithmeticCall => arithmetic_asian_call(market, contract, steps),
        Payoff::UpAndOutCall { barrier } => up_and_out_call(market, contract, barrier, steps),
    };
    Ok(undiscounted.map(|v| discount * v))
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

/// Backward induction over monitoring dates in log price. Returns the
/// undiscounted value and its derivatives in spot.
fn up_and_out_call(market: &Market, contract: &Contract, barrier: f64, steps: u32) -> [f64; 3] {
    let step = Step::new(market, contract.maturity, steps);
    let start = market.spot.ln();
    if steps == 1 {
        let value = |x: f64| last_step_value(x, contract.strike, barrier, step);
        return in_spot(market.spot, central_differences(value, start, step.sd));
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
    // Only the first step depends on spot, through the normal density.
    let mut total = [0.0; 3];
    for (j, value) in values.iter().enumerate() {
        let z = (grid.at(j) - start - step.mean) / step.sd;
        let mass = value * grid.simpson(j) * norm_pdf(z) / step.sd;
        total[0] += mass;
        total[1] += mass * z / step.sd;
        total[2] += mass * (z * z - 1.0) / (step.sd * step.sd);
    }
    in_spot(market.spot, total)
}

/// Turn derivatives in log spot into derivatives in spot.
fn in_spot(spot: f64, [value, slope, curvature]: [f64; 3]) -> [f64; 3] {
    [value, slope / spot, (curvature - slope) / (spot * spot)]
}

/// Value and fourth-order central differences of a smooth function.
fn central_differences(f: impl Fn(f64) -> f64, x: f64, scale: f64) -> [f64; 3] {
    let h = 0.01 * scale;
    let [far_down, down, mid, up, far_up] = [-2.0, -1.0, 0.0, 1.0, 2.0].map(|k| f(x + k * h));
    let slope = (8.0 * (up - down) - (far_up - far_down)) / (12.0 * h);
    let curvature = (16.0 * (up + down) - (far_up + far_down) - 30.0 * mid) / (12.0 * h * h);
    [mid, slope, curvature]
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
/// each nested term follows a one-dimensional convolution. Returns the
/// undiscounted value and its derivatives in spot.
fn arithmetic_asian_call(market: &Market, contract: &Contract, steps: u32) -> [f64; 3] {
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
    // The density does not depend on spot, so the last step carries it all.
    let mut total = [0.0; 3];
    for (j, mass) in density.iter().enumerate() {
        let share = (1.0 + grid.at(j).exp()) * growth / m;
        let profile = lognormal_call_profile(market.spot, share, contract.strike, step.sd);
        for (sum, term) in total.iter_mut().zip(profile) {
            *sum += mass * term * grid.width;
        }
    }
    total
}
