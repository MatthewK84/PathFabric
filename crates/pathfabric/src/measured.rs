//! Estimates, their errors and the intervals around them.

use crate::analytic::norm_quantile;
use crate::error::{EngineError, in_range};

/// Score floor at one path, as a fraction of the quantity's natural unit.
const FLOOR_AT_ONE_PATH: f64 = 1e-3;

/// Closed interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    /// Lower end.
    pub lower: f64,
    /// Upper end.
    pub upper: f64,
}

impl Interval {
    /// Whether `value` lies inside.
    #[must_use]
    pub fn contains(&self, value: f64) -> bool {
        self.lower <= value && value <= self.upper
    }

    /// Distance between the ends.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.upper - self.lower
    }
}

/// An estimate with its sampling error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// Point estimate.
    pub value: f64,
    /// Standard error.
    pub std_error: f64,
    /// Error scale used by conformal scores: standard error plus a small
    /// floor, so a run with no observed variation still gets a finite scale.
    pub score_scale: f64,
}

impl Measured {
    /// Attach a score scale. `unit` is the quantity's size when the currency
    /// unit changes: spot for a price, one for delta, and so on.
    pub(crate) fn new((value, std_error): (f64, f64), unit: f64, paths: u32) -> Self {
        let floor = FLOOR_AT_ONE_PATH * unit / f64::from(paths).sqrt();
        Self { value, std_error, score_scale: std_error + floor }
    }

    /// Conformal score against a known value.
    #[must_use]
    pub fn score(&self, truth: f64) -> f64 {
        (self.value - truth).abs() / self.score_scale
    }

    /// Interval for the true value, given a quantile calibrated on scores of
    /// the same quantity, payoff, group, method and path count.
    #[must_use]
    pub fn calibrated_interval(&self, quantile: f64) -> Interval {
        let half = quantile * self.score_scale;
        Interval { lower: self.value - half, upper: self.value + half }
    }

    /// Classical interval from the normal approximation.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] when `level` is not in `(0, 1)`.
    pub fn normal_interval(&self, level: f64) -> Result<Interval, EngineError> {
        in_range("level", level, 1e-6, 1.0 - 1e-6, "inside (0, 1)")?;
        let half = norm_quantile(0.5 + 0.5 * level)? * self.std_error;
        Ok(Interval { lower: self.value - half, upper: self.value + half })
    }
}
