//! Statistical tests of loss limits: whether breaches behave as promised, and
//! whether one method scores better than another.

use crate::numeric::{count, mean};

/// Chances of breaches at least this unusual if the limits were right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreachTests {
    /// Kupiec (1995): the breach rate matches the target.
    pub rate: f64,
    /// Christoffersen (1998): a breach does not change the odds of another on
    /// the next day.
    pub independence: f64,
    /// Christoffersen's joint test of both.
    pub joint: f64,
}

/// Log-likelihood of `hits` breaches and `misses` other days at rate `p`.
fn log_likelihood(hits: f64, misses: f64, p: f64) -> f64 {
    let term = |n: f64, q: f64| if n > 0.0 { n * q.ln() } else { 0.0 };
    term(hits, p) + term(misses, 1.0 - p)
}

/// Share of `hits`, or zero when nothing was observed.
fn share(hits: f64, misses: f64) -> f64 {
    if hits + misses > 0.0 { hits / (hits + misses) } else { 0.0 }
}

/// Test breaches against a target rate.
#[must_use]
pub fn breach_tests(breaches: &[bool], target: f64) -> BreachTests {
    let hits: f64 = breaches.iter().map(|b| f64::from(*b)).sum();
    let misses = count(breaches.len()) - hits;
    let rate = 2.0
        * (log_likelihood(hits, misses, share(hits, misses))
            - log_likelihood(hits, misses, target));
    // Rows: yesterday breached or not. Columns: today did not, or did.
    let mut steps = [[0.0; 2]; 2];
    for pair in breaches.windows(2) {
        steps[usize::from(pair[0])][usize::from(pair[1])] += 1.0;
    }
    let [[calm, first], [last, repeat]] = steps;
    let pooled = share(first + repeat, calm + last);
    let independence = 2.0
        * (log_likelihood(first, calm, share(first, calm))
            + log_likelihood(repeat, last, share(repeat, last))
            - log_likelihood(first + repeat, calm + last, pooled));
    BreachTests {
        rate: libm::erfc((0.5 * rate.max(0.0)).sqrt()),
        independence: libm::erfc((0.5 * independence.max(0.0)).sqrt()),
        joint: (-0.5 * (rate.max(0.0) + independence.max(0.0))).exp(),
    }
}

/// Comparison of two methods' daily scores.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreTest {
    /// Average score of the first method minus that of the second. Scores are
    /// losses, so a positive gap favors the second.
    pub gap: f64,
    /// Chance of a gap at least this large if neither method were better.
    pub p_value: f64,
}

/// Days of overlap allowed for in the variance of an average of `days` scores,
/// by the usual rule `4 (days / 100)^(2/9)`, rounded down.
fn lags(days: usize) -> usize {
    let rule = 4.0 * (count(days) / 100.0).powf(2.0 / 9.0);
    (1..days).take_while(|lag| count(*lag) <= rule).count()
}

/// Diebold and Mariano (1995): whether two score series differ on average.
///
/// The variance follows Newey and West (1987), because scores on nearby days
/// are related. Extra days in the longer series are ignored.
#[must_use]
pub fn score_test(first: &[f64], second: &[f64]) -> ScoreTest {
    let gaps: Vec<f64> = first.iter().zip(second).map(|(a, b)| a - b).collect();
    if gaps.is_empty() {
        return ScoreTest { gap: 0.0, p_value: 1.0 };
    }
    let gap = mean(&gaps);
    let days = count(gaps.len());
    let covariance = |lag: usize| -> f64 {
        let pairs = gaps.iter().skip(lag).zip(&gaps);
        pairs.map(|(a, b)| (a - gap) * (b - gap)).sum::<f64>() / days
    };
    let longest = lags(gaps.len());
    let related: f64 = (1..=longest)
        .map(|lag| 2.0 * (1.0 - count(lag) / count(longest + 1)) * covariance(lag))
        .sum();
    let error = ((covariance(0) + related).max(0.0) / days).sqrt();
    let p_value = if error > 0.0 {
        libm::erfc((gap / error).abs() * std::f64::consts::FRAC_1_SQRT_2)
    } else {
        f64::from(gap.abs() < f64::EPSILON)
    };
    ScoreTest { gap, p_value }
}

/// Holm (1979): p-values adjusted for running several tests at once, in the
/// order given.
#[must_use]
pub fn holm(p_values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..p_values.len()).collect();
    order.sort_by(|a, b| p_values[*a].total_cmp(&p_values[*b]));
    let mut adjusted = vec![1.0; p_values.len()];
    let mut largest: f64 = 0.0;
    for (rank, index) in order.into_iter().enumerate() {
        largest = largest.max(count(p_values.len() - rank) * p_values[index]).min(1.0);
        adjusted[index] = largest;
    }
    adjusted
}
