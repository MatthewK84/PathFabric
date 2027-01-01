//! Control-variate estimator for up-and-out calls.
//!
//! An up-and-out call is a European call minus what knock-outs destroy. When
//! the barrier is far away, plain paths rarely reach it, so most runs see no
//! loss and report no error. This estimator changes three things:
//!
//! 1. It shifts every normal draw so that paths end near the barrier on
//!    average, and reweights them, which keeps the estimate unbiased.
//! 2. It stops a path at its first knock-out and uses the exact European price
//!    there, which removes the noise of the remaining steps.
//! 3. It estimates only the knock-out loss, and subtracts that from the exact
//!    European price. A run with no knock-outs then returns the European price.
//!
//! For nearer barriers, the stopped European value also serves as a control. It
//! is a martingale, so its mean is today's European price. For far barriers the
//! steered paths leave the region that sets that mean, so no control is used.

use crate::analytic::black_scholes_call;
use crate::market::{Contract, Market};

/// Largest total shift, in standard deviations, at which the control is used.
const CONTROL_LIMIT: f64 = 2.0;

/// Precomputed terms for steered paths.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SteeredBarrier {
    market: Market,
    strike: f64,
    maturity: f64,
    dt: f64,
    log_drift: f64,
    diffusion: f64,
    /// Barrier as a log distance from spot.
    log_barrier: f64,
    /// Shift added to every normal draw.
    shift: f64,
}

impl SteeredBarrier {
    /// Choose the shift that puts the median path at the barrier at expiry.
    pub(crate) fn new(market: &Market, contract: &Contract, barrier: f64, steps: u32) -> Self {
        let m = f64::from(steps);
        let dt = contract.maturity / m;
        let log_drift = (market.rate - 0.5 * market.vol * market.vol) * dt;
        let diffusion = market.vol * dt.sqrt();
        let log_barrier = (barrier / market.spot).ln();
        Self {
            market: *market,
            strike: contract.strike,
            maturity: contract.maturity,
            dt,
            log_drift,
            diffusion,
            log_barrier,
            shift: ((log_barrier - log_drift * m) / (diffusion * m)).max(0.0),
        }
    }

    /// Whether the stopped European value is a sound control here.
    pub(crate) fn controls(&self) -> bool {
        self.shift * (self.maturity / self.dt).sqrt() <= CONTROL_LIMIT
    }

    /// Discounted, reweighted `(change from the European price, control)` of
    /// one path. The change is zero, or minus the value a knock-out destroys.
    ///
    /// `sign` is `-1.0` for the antithetic mirror, which reflects the draws
    /// about the shifted mean.
    pub(crate) fn observe(&self, normals: &[f64], sign: f64) -> (f64, f64) {
        let (mut log, mut draws, mut step) = (0.0, 0.0, 0.0);
        for normal in normals {
            let z = sign * normal + self.shift;
            step += 1.0;
            draws += z;
            log += self.log_drift + self.diffusion * z;
            if log >= self.log_barrier {
                let lost = self.weight(draws, step) * self.european(log, step * self.dt);
                return (-lost, lost);
            }
        }
        (0.0, self.weight(draws, step) * self.european(log, self.maturity))
    }

    /// Likelihood ratio of the original draws to the shifted ones.
    fn weight(&self, draws: f64, steps: f64) -> f64 {
        (self.shift * (0.5 * self.shift * steps - draws)).exp()
    }

    /// European call value at time `elapsed`, discounted to today.
    fn european(&self, log: f64, elapsed: f64) -> f64 {
        let spot = self.market.spot * log.exp();
        let discount = (-self.market.rate * elapsed).exp();
        let remaining = self.maturity - elapsed;
        if remaining < 0.5 * self.dt {
            return discount * (spot - self.strike).max(0.0);
        }
        discount * black_scholes_call(&Market { spot, ..self.market }, self.strike, remaining)
    }
}
