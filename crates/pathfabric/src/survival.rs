//! Barrier Greeks from paths that always survive.
//!
//! An ordinary path jumps to zero at a knock-out, so its payoff has no useful
//! derivative. Following Glasserman and Staum (2001), each step here is drawn
//! given that it survives, and the path carries the probability of doing so.
//! The last step is integrated exactly. The result is a smooth function of
//! spot and volatility, and can be differentiated path by path.
//!
//! Stein's identity then supplies controls. For any smooth function `f` of the
//! normal draws, `f * draw - df/d(draw)` has mean zero. These terms track the
//! noise in the Greeks closely, which cuts it by an order of magnitude.

use crate::jet::{Direction, Jet};
use crate::market::{Contract, Market};

/// Beyond this many standard deviations, a step is treated as certain to
/// survive. The chance it ignores is below one in a billion.
const OUT_OF_REACH: f64 = 6.0;

/// Precomputed terms for surviving paths.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SurvivingPaths {
    spot: f64,
    log_spot: f64,
    log_strike: f64,
    log_barrier: f64,
    strike: f64,
    log_discount: f64,
    drift: Jet,
    diffusion: Jet,
    /// Reciprocal of `diffusion`.
    precision: Jet,
    /// Half of the squared diffusion.
    convexity: Jet,
}

impl SurvivingPaths {
    pub(crate) fn new(market: &Market, contract: &Contract, barrier: f64, steps: u32) -> Self {
        let dt = contract.maturity / f64::from(steps);
        let (vol, root) = (market.vol, dt.sqrt());
        Self {
            spot: market.spot,
            log_spot: market.spot.ln(),
            log_strike: contract.strike.ln(),
            log_barrier: barrier.ln(),
            strike: contract.strike,
            log_discount: -market.rate * contract.maturity,
            drift: Jet::of_vol((market.rate - 0.5 * vol * vol) * dt, -vol * dt),
            diffusion: Jet::of_vol(vol * root, root),
            precision: Jet::of_vol((vol * root).recip(), -(vol * vol * root).recip()),
            convexity: Jet::of_vol(0.5 * vol * vol * dt, vol * dt),
        }
    }

    /// Delta, gamma and vega of one path, and four zero-mean controls.
    pub(crate) fn observe(&self, normals: &[f64], sign: f64) -> ([f64; 3], [f64; 4]) {
        let value = self.value(normals, sign);
        let slope = value.along(Direction::LogSpot);
        let [curvature, slope_all, slope_early] = value.log_spot_pairs();
        let (mut all, mut early) = (0.0, 0.0);
        for (step, normal) in conditioned(normals).iter().enumerate() {
            all += sign * normal;
            early += if is_early(step, normals) { sign * normal } else { 0.0 };
        }
        let greeks = [
            slope / self.spot,
            (curvature - slope) / (self.spot * self.spot),
            value.along(Direction::Vol),
        ];
        let controls = [
            value.value() * all - value.along(Direction::AllDraws),
            value.value() * early - value.along(Direction::EarlyDraws),
            slope * all - slope_all,
            slope * early - slope_early,
        ];
        (greeks, controls)
    }

    /// Discounted value of one path, with its derivatives.
    fn value(&self, normals: &[f64], sign: f64) -> Jet {
        let mut log = Jet::log_spot(self.log_spot);
        let mut log_weight = Jet::constant(self.log_discount);
        for (step, normal) in conditioned(normals).iter().enumerate() {
            let draw = Jet::of_draw(sign * normal, 1.0, is_early(step, normals));
            let limit = self.distance(log, self.log_barrier).scale(-1.0);
            let draw = if limit.value() > OUT_OF_REACH {
                draw
            } else {
                let survival = limit.norm_cdf();
                log_weight = log_weight + survival.ln();
                (draw.norm_cdf() * survival).norm_quantile()
            };
            log = log + self.drift + self.diffusion * draw;
        }
        log_weight.exp() * self.last_step(log)
    }

    /// Standard deviations by which the next step is expected to pass `level`.
    fn distance(&self, log: Jet, level: f64) -> Jet {
        (log + self.drift - Jet::constant(level)) * self.precision
    }

    /// Expected payoff over the last step, in closed form.
    fn last_step(&self, log: Jet) -> Jet {
        let forward = (log + self.drift + self.convexity).exp();
        let strike = self.distance(log, self.log_strike);
        let barrier = self.distance(log, self.log_barrier);
        let asset = (strike + self.diffusion).norm_cdf() - (barrier + self.diffusion).norm_cdf();
        let cash = strike.norm_cdf() - barrier.norm_cdf();
        forward * asset - cash.scale(self.strike)
    }
}

/// Draws that are used. The last step is integrated instead.
fn conditioned(normals: &[f64]) -> &[f64] {
    normals.split_last().map_or(&[], |(_, rest)| rest)
}

/// Whether a step falls in the first half of the path.
fn is_early(step: usize, normals: &[f64]) -> bool {
    2 * step < normals.len()
}
