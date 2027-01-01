//! Error type shared by every public function.

use core::fmt;

/// Reasons a request can be rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineError {
    /// A numeric input was non-finite or outside its accepted range.
    OutOfRange {
        /// Name of the rejected field.
        field: &'static str,
        /// Value that was supplied.
        value: f64,
        /// Accepted range, in words.
        expected: &'static str,
    },
    /// Antithetic sampling needs an even number of paths.
    OddPathCount(u32),
    /// The requested combination has no implemented estimator.
    Unsupported(&'static str),
    /// The calibration set cannot support the requested level.
    CalibrationTooSmall {
        /// Scores supplied.
        have: usize,
        /// Coverage level requested.
        level: f64,
    },
    /// Scores and weights differ in length.
    LengthMismatch {
        /// Number of scores.
        scores: usize,
        /// Number of weights.
        weights: usize,
    },
    /// An input sample contained NaN.
    NotANumber(&'static str),
    /// A line of price history could not be used.
    BadRow {
        /// Line number in the file, counting from one.
        line: usize,
    },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange { field, value, expected } => {
                write!(f, "{field} is {value}; expected {expected}")
            }
            Self::OddPathCount(paths) => {
                write!(f, "antithetic sampling needs an even path count; got {paths}")
            }
            Self::Unsupported(what) => write!(f, "unsupported request: {what}"),
            Self::CalibrationTooSmall { have, level } => {
                write!(f, "{have} calibration scores cannot support level {level}")
            }
            Self::LengthMismatch { scores, weights } => {
                write!(f, "{scores} scores but {weights} weights")
            }
            Self::NotANumber(what) => write!(f, "{what} contains NaN"),
            Self::BadRow { line } => {
                write!(f, "line {line} needs a later date and a positive price, or a blank price")
            }
        }
    }
}

impl core::error::Error for EngineError {}

/// Return `value` when it lies in `low..=high`, otherwise a typed error.
pub(crate) fn in_range(
    field: &'static str,
    value: f64,
    low: f64,
    high: f64,
    expected: &'static str,
) -> Result<f64, EngineError> {
    if value >= low && value <= high {
        return Ok(value);
    }
    Err(EngineError::OutOfRange { field, value, expected })
}
