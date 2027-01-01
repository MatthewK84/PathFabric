//! Intervals built from a single run, with no calibration.
//!
//! These are the usual corrections to the normal interval. They need every
//! path's contribution, where the normal interval needs only two moments.

use rand::RngExt;

use crate::analytic::norm_quantile;
use crate::error::{EngineError, in_range};
use crate::measured::Interval;
use crate::numeric::count;
use crate::rng::{Purpose, stream};

/// Bootstrap resamples. With 999, tail ranks fall on whole numbers.
const RESAMPLES: u32 = 999;
/// Fewest units for which the Student t expansion is accurate.
const MIN_UNITS: f64 = 30.0;

/// Ways to turn one run into an interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMethod {
    /// Normal quantile times the standard error.
    Normal,
    /// Student t quantile, which allows for an estimated variance.
    StudentT,
    /// Hall's (1992) cubic transformation, which corrects for skewness.
    Skewness,
    /// Bootstrap of the t statistic, which estimates its quantiles directly.
    Bootstrap,
}

impl RunMethod {
    /// Every method, from simplest to most costly.
    pub const ALL: [Self; 4] = [Self::Normal, Self::StudentT, Self::Skewness, Self::Bootstrap];
}

/// What each independent unit of a run contributed to the price.
///
/// A unit is one path, or one antithetic pair. Values already include any
/// control variate, so their mean is the price estimate.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    values: Vec<f64>,
    price: f64,
    std_error: f64,
    seed: u64,
}

impl Sample {
    pub(crate) fn new(values: Vec<f64>, price: f64, std_error: f64, seed: u64) -> Self {
        Self { values, price, std_error, seed }
    }

    /// Contribution of each unit.
    #[must_use]
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// Two-sided interval for the true price.
    ///
    /// A bound can be infinite under [`RunMethod::Bootstrap`], when too many
    /// resamples hold a single repeated value.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `level` is not in `(0, 1)` or the run has
    /// fewer than 30 units.
    pub fn interval(&self, method: RunMethod, level: f64) -> Result<Interval, EngineError> {
        in_range("level", level, 1e-6, 1.0 - 1e-6, "inside (0, 1)")?;
        let units = count(self.values.len());
        in_range("units", units, MIN_UNITS, f64::INFINITY, "at least 30")?;
        let z = norm_quantile(0.5 + 0.5 * level)?;
        let (low, high) = match method {
            RunMethod::Normal => (-z, z),
            RunMethod::StudentT => {
                let t = student_t(z, units - 1.0);
                (-t, t)
            }
            RunMethod::Skewness => {
                let skew = self.skewness();
                (hall_inverse(-z, skew, units), hall_inverse(z, skew, units))
            }
            RunMethod::Bootstrap => self.bootstrap(level),
        };
        // Quantiles of (estimate - truth) / error, so the ends swap sides.
        let end = |t: f64| {
            if self.std_error > 0.0 { self.price - t * self.std_error } else { self.price }
        };
        Ok(Interval { lower: end(high), upper: end(low) })
    }

    fn skewness(&self) -> f64 {
        let units = count(self.values.len());
        let moment = |power: i32| {
            self.values.iter().map(|v| (v - self.price).powi(power)).sum::<f64>() / units
        };
        let variance = moment(2);
        if variance > 0.0 { moment(3) / variance.powf(1.5) } else { 0.0 }
    }

    /// Lower and upper quantiles of the resampled t statistic.
    fn bootstrap(&self, level: f64) -> (f64, f64) {
        let units = count(self.values.len());
        let mut rng = stream(self.seed, Purpose::Bootstrap, 0);
        let mut statistics: Vec<f64> = (0..RESAMPLES)
            .map(|_| {
                let (mut sum, mut squares) = (0.0, 0.0);
                for _ in 0..self.values.len() {
                    let gap = self.values[rng.random_range(0..self.values.len())] - self.price;
                    sum += gap;
                    squares += gap * gap;
                }
                let mean = sum / units;
                let variance = (squares / units - mean * mean).max(0.0) / (units - 1.0);
                mean / variance.sqrt()
            })
            .filter(|t| !t.is_nan())
            .collect();
        statistics.sort_by(f64::total_cmp);
        let size = count(statistics.len()) + 1.0;
        let tail = 0.5 - 0.5 * level;
        let rank = statistics.iter().enumerate().take_while(|(i, _)| count(*i) + 1.0 < tail * size);
        let skip = rank.count();
        let low = statistics.get(skip).copied().unwrap_or(f64::NEG_INFINITY);
        let high = statistics.iter().rev().nth(skip).copied().unwrap_or(f64::INFINITY);
        (low, high)
    }
}

/// Student t quantile from the normal quantile, by a Cornish-Fisher expansion.
fn student_t(z: f64, freedom: f64) -> f64 {
    let cube = z.powi(3);
    let fifth = z.powi(5);
    z + (cube + z) / (4.0 * freedom)
        + (5.0 * fifth + 16.0 * cube + 3.0 * z) / (96.0 * freedom * freedom)
}

/// Quantile of the t statistic whose Hall transform equals `z`.
fn hall_inverse(z: f64, skew: f64, units: f64) -> f64 {
    let scaled = skew / units.sqrt();
    if scaled.abs() < 1e-9 {
        return z;
    }
    3.0 / scaled * ((1.0 + scaled * (z - scaled / 6.0)).cbrt() - 1.0)
}
