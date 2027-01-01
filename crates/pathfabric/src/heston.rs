//! Heston's market, where the variance is itself random.
//!
//! It only generates outcomes, to test intervals that assume a constant
//! volatility. Steps follow Andersen's quadratic-exponential scheme with its
//! martingale correction (2008), which stays accurate when the variance often
//! touches zero.

use rand::distr::Open01;
use rand::{Rng, RngExt};
use rand_distr::{Distribution, StandardNormal};

use crate::error::{EngineError, in_range};
use crate::market::{MAX_PATHS, MAX_STEPS};
use crate::parallel::map_chunks;
use crate::rng::{Purpose, stream};

/// Above this ratio of variance to squared mean, the next variance is drawn
/// from an exponential tail. Andersen suggests 1.5.
const SWITCH: f64 = 1.5;

/// A market whose variance reverts to a mean and moves with the price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heston {
    /// Current price of the underlying.
    pub spot: f64,
    /// Continuously compounded risk-free rate per year.
    pub rate: f64,
    /// Variance today, per year.
    pub variance: f64,
    /// Variance in the long run, per year.
    pub long_variance: f64,
    /// Speed of return to the long run, per year.
    pub reversion: f64,
    /// Volatility of the variance.
    pub vol_of_vol: f64,
    /// Correlation between the price and its variance. Zero or negative.
    pub correlation: f64,
}

/// Constants of one time step.
#[derive(Debug, Clone, Copy)]
struct Step {
    decay: f64,
    long_variance: f64,
    /// Spread of the next variance, per unit of this one and on its own.
    spread: (f64, f64),
    drift: f64,
    /// Weights of this variance and the next in the log price.
    weights: (f64, f64),
    /// Share of each variance that reaches the price's own noise.
    own: f64,
}

/// How the next variance is drawn, given this one.
#[derive(Debug, Clone, Copy)]
enum Next {
    /// `a * (b + normal)^2`.
    Squared { a: f64, b: f64 },
    /// Zero with probability `p`, and exponential with rate `beta` otherwise.
    Exponential { p: f64, beta: f64 },
}

impl Next {
    fn new(mean: f64, spread: f64) -> Self {
        let ratio = spread / (mean * mean);
        if ratio <= SWITCH {
            let two = 2.0 / ratio;
            let squared = two - 1.0 + (two * (two - 1.0)).sqrt();
            return Self::Squared { a: mean / (1.0 + squared), b: squared.sqrt() };
        }
        let p = (ratio - 1.0) / (ratio + 1.0);
        Self::Exponential { p, beta: (1.0 - p) / mean }
    }

    fn draw(self, rng: &mut impl Rng) -> f64 {
        match self {
            Self::Squared { a, b } => {
                let z: f64 = StandardNormal.sample(rng);
                a * (b + z) * (b + z)
            }
            Self::Exponential { p, beta } => {
                let u: f64 = rng.sample(Open01);
                if u <= p { 0.0 } else { ((1.0 - p) / (1.0 - u)).ln() / beta }
            }
        }
    }

    /// Log of the mean of `exp(weight * next)`, for a weight of at most zero.
    fn log_mean_exp(self, weight: f64) -> f64 {
        match self {
            Self::Squared { a, b } => {
                let rest = 1.0 - 2.0 * weight * a;
                weight * b * b * a / rest - 0.5 * rest.ln()
            }
            Self::Exponential { p, beta } => (p + beta * (1.0 - p) / (beta - weight)).ln(),
        }
    }
}

impl Step {
    fn new(market: &Heston, dt: f64) -> Self {
        let Heston { reversion, vol_of_vol, correlation, long_variance, .. } = *market;
        let decay = (-reversion * dt).exp();
        let gone = 1.0 - decay;
        let square = vol_of_vol * vol_of_vol;
        let pull = 0.5 * dt * (reversion * correlation / vol_of_vol - 0.5);
        let push = correlation / vol_of_vol;
        Self {
            decay,
            long_variance,
            spread: (
                square * decay * gone / reversion,
                long_variance * square * gone * gone / (2.0 * reversion),
            ),
            drift: market.rate * dt,
            weights: (pull - push, pull + push),
            own: 0.5 * dt * (1.0 - correlation * correlation),
        }
    }

    /// Advance the log price and the variance by one step.
    fn advance(&self, log: f64, variance: f64, rng: &mut impl Rng) -> (f64, f64) {
        let mean = self.long_variance + (variance - self.long_variance) * self.decay;
        let next = Next::new(mean, variance * self.spread.0 + self.spread.1);
        let drawn = next.draw(rng);
        let z: f64 = StandardNormal.sample(rng);
        // The correction makes the discounted price a fair game at any step size.
        let fair = -next.log_mean_exp(self.weights.1 + 0.5 * self.own)
            - (self.weights.0 + 0.5 * self.own) * variance;
        let moved = self.drift + fair + self.weights.0 * variance + self.weights.1 * drawn;
        (log + moved + (self.own * (variance + drawn)).sqrt() * z, drawn)
    }
}

impl Heston {
    /// Check every field.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] for the first bad field.
    pub fn validate(&self) -> Result<(), EngineError> {
        in_range("spot", self.spot, 1e-6, 1e9, "1e-6 to 1e9")?;
        in_range("rate", self.rate, -0.5, 1.0, "-0.5 to 1.0")?;
        in_range("variance", self.variance, 1e-8, 25.0, "1e-8 to 25")?;
        in_range("long_variance", self.long_variance, 1e-8, 25.0, "1e-8 to 25")?;
        in_range("reversion", self.reversion, 1e-3, 100.0, "0.001 to 100")?;
        in_range("vol_of_vol", self.vol_of_vol, 1e-3, 10.0, "0.001 to 10")?;
        in_range("correlation", self.correlation, -1.0, 0.0, "-1 to 0")?;
        Ok(())
    }

    /// Prices at `maturity`, one per path.
    ///
    /// # Errors
    /// Returns [`EngineError`] for invalid inputs.
    pub fn terminal(
        &self,
        maturity: f64,
        paths: u32,
        steps: u32,
        seed: u64,
    ) -> Result<Vec<f64>, EngineError> {
        self.validate()?;
        in_range("maturity", maturity, 1e-4, 50.0, "1e-4 to 50 years")?;
        in_range("paths", f64::from(paths), 1.0, f64::from(MAX_PATHS), "1 to 50,000,000")?;
        in_range("steps", f64::from(steps), 1.0, f64::from(MAX_STEPS), "1 to 10,000")?;
        let step = Step::new(self, maturity / f64::from(steps));
        let chunks = map_chunks(paths, |chunk, count| {
            let mut rng = stream(seed, Purpose::Heston, chunk);
            let walk = |_| {
                let (log, _) = (0..steps).fold((0.0, self.variance), |(log, variance), _| {
                    step.advance(log, variance, &mut rng)
                });
                self.spot * f64::exp(log)
            };
            (0..count).map(walk).collect::<Vec<f64>>()
        });
        Ok(chunks.concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numeric::count;

    /// Both markets come from tables 1 and 2 of Broadie and Kaya (2006), with
    /// the exact prices printed there.
    const MILD: Heston = Heston {
        spot: 100.0,
        rate: 0.0319,
        variance: 0.010_201,
        long_variance: 0.019,
        reversion: 6.21,
        vol_of_vol: 0.61,
        correlation: -0.70,
    };
    const HARSH: Heston = Heston {
        spot: 100.0,
        rate: 0.05,
        variance: 0.09,
        long_variance: 0.09,
        reversion: 2.0,
        vol_of_vol: 1.0,
        correlation: -0.30,
    };

    /// Mean and standard error of `value` over discounted outcomes.
    fn mean_of(
        market: &Heston,
        maturity: f64,
        value: impl Fn(f64) -> f64,
    ) -> Result<(f64, f64), EngineError> {
        let discount = (-market.rate * maturity).exp();
        let prices = market.terminal(maturity, 400_000, 100, 11)?;
        let n = count(prices.len());
        let values: Vec<f64> = prices.iter().map(|price| discount * value(*price)).collect();
        let mean = values.iter().sum::<f64>() / n;
        let variance = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / n;
        Ok((mean, (variance / n).sqrt()))
    }

    #[test]
    fn calls_match_published_prices() -> Result<(), EngineError> {
        for (market, maturity, exact) in [(MILD, 1.0, 6.8061), (HARSH, 5.0, 34.9998)] {
            let (price, error) = mean_of(&market, maturity, |s| (s - 100.0).max(0.0))?;
            assert!((price - exact).abs() < 3.5 * error, "{price} +/- {error}, not {exact}");
        }
        Ok(())
    }

    #[test]
    fn discounted_prices_are_a_fair_game() -> Result<(), EngineError> {
        for (market, maturity) in [(MILD, 1.0), (HARSH, 5.0)] {
            let (mean, error) = mean_of(&market, maturity, |s| s)?;
            assert!((mean - 100.0).abs() < 3.5 * error, "{mean} +/- {error}");
        }
        Ok(())
    }

    #[test]
    fn bad_inputs_are_refused() {
        let positive = Heston { correlation: 0.5, ..MILD };
        assert!(positive.terminal(1.0, 10, 10, 1).is_err());
        assert!(MILD.terminal(1.0, 0, 10, 1).is_err());
        assert!(MILD.terminal(f64::NAN, 10, 10, 1).is_err());
    }
}
