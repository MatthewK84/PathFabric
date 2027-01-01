//! Path stepping and per-path summaries.

use crate::market::{Contract, Market, Payoff, Scheme, SimConfig};

/// Everything a payoff needs to know about one path.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PathSummary {
    pub(crate) terminal: f64,
    pub(crate) arithmetic: f64,
    pub(crate) geometric: f64,
    pub(crate) maximum: f64,
}

/// Precomputed one-step coefficients.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stepper {
    pub(crate) spot: f64,
    pub(crate) log_drift: f64,
    pub(crate) diffusion: f64,
    growth: f64,
    scheme: Scheme,
    pub(crate) steps: f64,
}

impl Stepper {
    pub(crate) fn new(market: &Market, maturity: f64, config: &SimConfig) -> Self {
        let steps = f64::from(config.steps);
        let dt = maturity / steps;
        Self {
            spot: market.spot,
            log_drift: (market.rate - 0.5 * market.vol * market.vol) * dt,
            diffusion: market.vol * dt.sqrt(),
            growth: 1.0 + market.rate * dt,
            scheme: config.scheme,
            steps,
        }
    }

    /// Advance `(price, log price relative to spot)` by one step.
    pub(crate) fn advance(&self, price: f64, log: f64, z: f64) -> (f64, f64) {
        match self.scheme {
            Scheme::Exact => {
                let next = log + self.log_drift + self.diffusion * z;
                (self.spot * next.exp(), next)
            }
            Scheme::Euler => {
                let next = (price * (self.growth + self.diffusion * z)).max(0.0);
                (next, (next / self.spot).ln())
            }
        }
    }

    /// Walk one path. `sign` is `-1.0` for the antithetic mirror.
    pub(crate) fn summarize(&self, normals: &[f64], sign: f64) -> PathSummary {
        let (mut price, mut log) = (self.spot, 0.0);
        let (mut sum, mut log_sum, mut maximum) = (0.0, 0.0, 0.0_f64);
        for z in normals {
            (price, log) = self.advance(price, log, sign * z);
            sum += price;
            log_sum += log;
            maximum = maximum.max(price);
        }
        PathSummary {
            terminal: price,
            arithmetic: sum / self.steps,
            geometric: self.spot * (log_sum / self.steps).exp(),
            maximum,
        }
    }
}

/// Undiscounted payoff of one path.
#[must_use]
pub(crate) fn payoff_value(contract: &Contract, path: &PathSummary) -> f64 {
    let strike = contract.strike;
    match contract.payoff {
        Payoff::EuropeanPut => (strike - path.terminal).max(0.0),
        Payoff::AsianArithmeticCall => (path.arithmetic - strike).max(0.0),
        Payoff::AsianGeometricCall => (path.geometric - strike).max(0.0),
        Payoff::UpAndOutCall { barrier } if path.maximum >= barrier => 0.0,
        Payoff::EuropeanCall | Payoff::UpAndOutCall { .. } => (path.terminal - strike).max(0.0),
    }
}
