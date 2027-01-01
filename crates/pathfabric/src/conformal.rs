//! Conformal quantiles and intervals.
//!
//! Split conformal needs one assumption: calibration scores and the new score
//! are exchangeable. Coverage then holds at any sample size, on average over
//! the draw of both. It does not survive a change of distribution.

use crate::engine::Estimate;
use crate::error::{EngineError, in_range};
use crate::measured::Interval;
use crate::numeric::{ceil_rank, count};

fn check_level(level: f64) -> Result<(), EngineError> {
    in_range("level", level, 1e-6, 1.0 - 1e-6, "inside (0, 1)").map(|_| ())
}

fn sorted(sample: &[f64], what: &'static str) -> Result<Vec<f64>, EngineError> {
    if sample.iter().any(|s| s.is_nan()) {
        return Err(EngineError::NotANumber(what));
    }
    let mut copy = sample.to_vec();
    copy.sort_by(f64::total_cmp);
    Ok(copy)
}

/// Finite-sample conformal quantile: the `ceil((n + 1) * level)`-th smallest
/// score.
///
/// # Errors
/// Returns [`EngineError`] when `level` is not in `(0, 1)`, a score is NaN, or
/// there are too few scores for the level.
pub fn conformal_quantile(scores: &[f64], level: f64) -> Result<f64, EngineError> {
    check_level(level)?;
    let ordered = sorted(scores, "scores")?;
    let have = ordered.len();
    ceil_rank((count(have) + 1.0) * level, have)
        .and_then(|rank| ordered.get(rank - 1).copied())
        .ok_or(EngineError::CalibrationTooSmall { have, level })
}

/// Weighted conformal quantile for data that drifts.
///
/// The new point carries weight 1 at infinity, as in nonexchangeable
/// conformal prediction. Coverage loss is bounded by how far the weighted past
/// differs from the present; it is not guaranteed to be zero.
///
/// # Errors
/// Returns [`EngineError`] for a bad level, NaN, unequal lengths, weights
/// outside `[0, 1]`, or too little total weight for the level.
pub fn weighted_quantile(scores: &[f64], weights: &[f64], level: f64) -> Result<f64, EngineError> {
    check_level(level)?;
    if scores.len() != weights.len() {
        let (scores, weights) = (scores.len(), weights.len());
        return Err(EngineError::LengthMismatch { scores, weights });
    }
    if scores.iter().any(|s| s.is_nan()) {
        return Err(EngineError::NotANumber("scores"));
    }
    for weight in weights {
        in_range("weight", *weight, 0.0, 1.0, "0 to 1")?;
    }
    let mut pairs: Vec<(f64, f64)> = scores.iter().copied().zip(weights.iter().copied()).collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let target = level * (weights.iter().sum::<f64>() + 1.0) - 1e-9;
    let mut cumulative = 0.0;
    for (score, weight) in pairs {
        cumulative += weight;
        if cumulative >= target {
            return Ok(score);
        }
    }
    Err(EngineError::CalibrationTooSmall { have: scores.len(), level })
}

/// Weights that halve every `half_life` observations. The newest is last.
///
/// # Errors
/// Returns [`EngineError::OutOfRange`] unless `half_life` is positive.
pub fn recency_weights(length: usize, half_life: f64) -> Result<Vec<f64>, EngineError> {
    in_range("half-life", half_life, 1e-3, 1e9, "1e-3 to 1e9")?;
    Ok((1..=length).rev().map(|age| (-count(age) / half_life).exp2()).collect())
}

/// Interval for the true price, given a quantile calibrated across contracts.
///
/// `quantile` must come from scores of the same payoff, path count and
/// variance-reduction settings. The lower end is clipped at zero, which cannot
/// reduce coverage because prices are never negative.
#[must_use]
pub fn price_interval(estimate: &Estimate, quantile: f64) -> Interval {
    let interval = estimate.measured().calibrated_interval(quantile);
    Interval { lower: interval.lower.max(0.0), ..interval }
}

/// Two-sided prediction interval for one new outcome, with equal tails.
///
/// # Errors
/// Returns [`EngineError`] for a bad level, NaN, or too few outcomes.
pub fn outcome_interval(calibration: &[f64], level: f64) -> Result<Interval, EngineError> {
    check_level(level)?;
    let one_side = 0.5 + 0.5 * level;
    Ok(Interval {
        lower: lower_bound(calibration, one_side)?,
        upper: conformal_quantile(calibration, one_side)?,
    })
}

/// One-sided lower prediction bound for one new outcome.
///
/// Spot minus this bound is a conformal Value at Risk.
///
/// # Errors
/// Returns [`EngineError`] for a bad level, NaN, or too few outcomes.
pub fn lower_bound(calibration: &[f64], level: f64) -> Result<f64, EngineError> {
    let mirrored: Vec<f64> = calibration.iter().map(|v| -v).collect();
    conformal_quantile(&mirrored, level).map(|q| -q)
}
