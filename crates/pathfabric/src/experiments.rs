//! Experiments that show where conformal coverage fails and what helps.

use rand_distr::{Distribution, StandardNormal};

use crate::conformal::{outcome_interval, recency_weights};
use crate::engine::outcomes;
use crate::error::{EngineError, in_range};
use crate::heston::Heston;
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig, Variance};
use crate::numeric::count;
use crate::parallel::map_chunks;
use crate::rng::{Purpose, stream};

/// Coverage measured at one true volatility.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoveragePoint {
    /// Volatility that generated the outcomes.
    pub actual_vol: f64,
    /// Share of outcomes inside the interval.
    pub coverage: f64,
}

/// Coverage of terminal-price intervals calibrated at `market.vol` when
/// outcomes come from another volatility.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs.
pub fn misspecification_curve(
    market: &Market,
    maturity: f64,
    level: f64,
    multiples: &[f64],
    seed: u64,
) -> Result<Vec<CoveragePoint>, EngineError> {
    let contract = Contract { payoff: Payoff::EuropeanCall, strike: market.spot, maturity };
    let config = SimConfig {
        paths: 20_000,
        steps: 1,
        seed,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control: false },
    };
    let calibration = outcomes(market, &contract, &config)?;
    let interval = outcome_interval(&calibration.terminal, level)?;
    let fresh = SimConfig { seed: seed.wrapping_add(1), ..config };
    multiples
        .iter()
        .map(|multiple| {
            let actual = Market { vol: market.vol * multiple, ..*market };
            let sample = outcomes(&actual, &contract, &fresh)?.terminal;
            let hits: f64 = sample.iter().map(|s| f64::from(interval.contains(*s))).sum();
            Ok(CoveragePoint { actual_vol: actual.vol, coverage: hits / count(sample.len()) })
        })
        .collect()
}

/// Settings for [`regime_shift_coverage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegimeShift {
    /// Observations per replicate.
    pub length: usize,
    /// First observation drawn from the new regime.
    pub shift_at: usize,
    /// First observation scored.
    pub start: usize,
    /// Gap between scored observations.
    pub stride: usize,
    /// Scale of returns after the shift, relative to before.
    pub multiple: f64,
    /// Observations over which a recency weight halves.
    pub half_life: f64,
    /// Independent replicates to average.
    pub replicates: u32,
}

/// Coverage at one time, averaged over replicates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegimePoint {
    /// Observation index.
    pub time: usize,
    /// Split conformal with every past score weighted equally.
    pub equal: f64,
    /// Conformal with recent scores weighted more.
    pub recent: f64,
}

/// Whether `fresh` is at or below the weighted conformal quantile of `past`.
///
/// Equivalent to comparing with [`crate::conformal::weighted_quantile`], but
/// needs no sort. Too little weight means an infinite interval, which covers.
#[must_use]
pub fn covered(past: &[f64], weights: &[f64], fresh: f64, level: f64) -> bool {
    let (mut below, mut total) = (0.0, 1.0);
    for (score, weight) in past.iter().zip(weights) {
        total += weight;
        below += if *score < fresh { *weight } else { 0.0 };
    }
    below < level * total - 1e-9
}

/// Track coverage for absolute returns whose scale jumps partway through.
///
/// # Errors
/// Returns [`EngineError`] for a bad level, half-life or schedule.
pub fn regime_shift_coverage(
    shift: &RegimeShift,
    level: f64,
    seed: u64,
) -> Result<Vec<RegimePoint>, EngineError> {
    in_range("level", level, 1e-6, 1.0 - 1e-6, "inside (0, 1)")?;
    in_range("replicates", f64::from(shift.replicates), 1.0, 1e6, "1 to 1,000,000")?;
    if shift.stride == 0 || shift.start >= shift.length || shift.length > 100_000 {
        return Err(EngineError::Unsupported("regime-shift schedule"));
    }
    let recency = recency_weights(shift.length, shift.half_life)?;
    let equal = vec![1.0; shift.length];
    let times: Vec<usize> = (shift.start..shift.length).step_by(shift.stride).collect();
    let chunks = map_chunks(shift.replicates, |chunk, replicates| {
        let mut rng = stream(seed, Purpose::Outcomes, chunk);
        let mut hits = vec![(0.0, 0.0); times.len()];
        for _ in 0..replicates {
            let scores: Vec<f64> = (0..shift.length)
                .map(|t| {
                    let z: f64 = StandardNormal.sample(&mut rng);
                    if t < shift.shift_at { z.abs() } else { shift.multiple * z.abs() }
                })
                .collect();
            for (slot, &t) in hits.iter_mut().zip(&times) {
                let (past, fresh) = (&scores[..t], scores[t]);
                slot.0 += f64::from(covered(past, &equal[..t], fresh, level));
                slot.1 += f64::from(covered(past, &recency[shift.length - t..], fresh, level));
            }
        }
        hits
    });
    let share = 1.0 / f64::from(shift.replicates);
    Ok(times
        .iter()
        .enumerate()
        .map(|(i, &time)| {
            let (equal, recent) =
                chunks.iter().fold((0.0, 0.0), |sum, c| (sum.0 + c[i].0, sum.1 + c[i].1));
            RegimePoint { time, equal: share * equal, recent: share * recent }
        })
        .collect())
}

/// Coverage when the true volatility is itself random.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomVolPoint {
    /// Volatility of variance in the true market. Zero means constant.
    pub vol_of_vol: f64,
    /// Share of outcomes inside the interval.
    pub coverage: f64,
    /// Share of outcomes under its lower end.
    pub below: f64,
    /// Share of outcomes over its upper end.
    pub above: f64,
}

/// Paths behind each coverage figure.
const OUTCOMES: u32 = 200_000;
/// Time steps to expiry in the random-volatility market.
const HESTON_STEPS: u32 = 100;

/// Coverage of terminal-price intervals calibrated at a constant `market.vol`
/// when outcomes come from Heston's market with the same average variance.
///
/// `truth` gives the reversion and correlation. Its other fields follow
/// `market`, so that only the shape of the randomness differs.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs.
pub fn random_vol_curve(
    market: &Market,
    truth: &Heston,
    maturity: f64,
    level: f64,
    vols_of_vol: &[f64],
    seed: u64,
) -> Result<Vec<RandomVolPoint>, EngineError> {
    let contract = Contract { payoff: Payoff::EuropeanCall, strike: market.spot, maturity };
    let config = SimConfig {
        paths: OUTCOMES,
        steps: 1,
        seed,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control: false },
    };
    let interval = outcome_interval(&outcomes(market, &contract, &config)?.terminal, level)?;
    let fresh = SimConfig { seed: seed.wrapping_add(1), ..config };
    let variance = market.vol * market.vol;
    let base = Heston {
        spot: market.spot,
        rate: market.rate,
        variance,
        long_variance: variance,
        ..*truth
    };
    vols_of_vol
        .iter()
        .map(|&vol_of_vol| {
            let sample = if vol_of_vol > 0.0 {
                let actual = Heston { vol_of_vol, ..base };
                actual.terminal(maturity, OUTCOMES, HESTON_STEPS, fresh.seed)?
            } else {
                outcomes(market, &contract, &fresh)?.terminal
            };
            let share = |hit: &dyn Fn(f64) -> bool| {
                sample.iter().map(|s| f64::from(hit(*s))).sum::<f64>() / count(sample.len())
            };
            let below = share(&|s| s < interval.lower);
            let above = share(&|s| s > interval.upper);
            Ok(RandomVolPoint { vol_of_vol, coverage: 1.0 - below - above, below, above })
        })
        .collect()
}
