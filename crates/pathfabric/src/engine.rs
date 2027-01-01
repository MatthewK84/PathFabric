//! Monte Carlo pricing.

use crate::batch::Generators;
use crate::error::{EngineError, in_range};
use crate::estimator::{Estimator, PriceMoments};
use crate::intervals::Sample;
use crate::market::{Contract, Market, SimConfig};
use crate::measured::{Interval, Measured};
use crate::numeric::{Moments, count};
use crate::parallel::{CHUNK_UNITS, map_chunks};
use crate::paths::{Stepper, payoff_value};
use crate::rng::{Purpose, fill_normals, stream};

/// Monte Carlo price with its sampling error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    /// Discounted price estimate.
    pub price: f64,
    /// Standard error of `price`.
    pub std_error: f64,
    /// Paths behind the estimate.
    pub paths: u32,
    /// Error scale used by conformal scores: standard error plus a small
    /// floor, so a run whose payoffs are all zero still gets a finite scale.
    pub score_scale: f64,
}

impl Estimate {
    /// The price as a general measurement.
    #[must_use]
    pub fn measured(&self) -> Measured {
        let Self { price, std_error, score_scale, .. } = *self;
        Measured { value: price, std_error, score_scale }
    }

    /// Conformal score against a known price.
    #[must_use]
    pub fn score(&self, truth: f64) -> f64 {
        self.measured().score(truth)
    }

    /// Classical interval from the normal approximation.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] when `level` is not in `(0, 1)`.
    pub fn normal_interval(&self, level: f64) -> Result<Interval, EngineError> {
        self.measured().normal_interval(level)
    }
}

/// Independent draws of the terminal price and the discounted payoff.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcomes {
    /// Price of the underlying at expiry, one per path.
    pub terminal: Vec<f64>,
    /// Discounted payoff, one per path.
    pub payoff: Vec<f64>,
}

/// Simulate every unit, folding each chunk's observations into one value.
fn fold_units<T, F>(estimator: &Estimator, config: &SimConfig, add: F) -> Vec<T>
where
    T: Default + Send,
    F: Fn(&mut T, (f64, f64)) + Sync + Send,
{
    map_chunks(config.units(), |chunk, units| {
        let mut rng = stream(config.seed, Purpose::Price, chunk);
        let mut total = T::default();
        if estimator.batched() {
            let mut generators = Generators::new(&mut rng);
            let rows = estimator.observe_batch(&mut generators, config.variance.antithetic);
            // The last chunk may need only part of its batch.
            for (row, _) in rows.into_iter().zip(0..units) {
                add(&mut total, row);
            }
            return total;
        }
        let mut normals: Vec<f64> = (0..config.steps).map(|_| 0.0).collect();
        for _ in 0..units {
            fill_normals(&mut rng, &mut normals);
            let (mut y, mut x) = estimator.observe(&normals, 1.0);
            if config.variance.antithetic {
                let (y_mirror, x_mirror) = estimator.observe(&normals, -1.0);
                y = f64::midpoint(y, y_mirror);
                x = f64::midpoint(x, x_mirror);
            }
            add(&mut total, (y, x));
        }
        total
    })
}

fn chunk_moments(estimator: &Estimator, config: &SimConfig) -> Vec<PriceMoments> {
    fold_units(estimator, config, |moments: &mut PriceMoments, (y, x)| moments.push([y], [x]))
}

/// Run the same simulation as [`price`], but keep every unit's contribution.
///
/// # Errors
/// Returns [`EngineError`] for the same inputs as [`price`].
pub fn sample(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<Sample, EngineError> {
    let estimator = Estimator::new(market, contract, config)?;
    let chunks = fold_units(&estimator, config, |rows: &mut Vec<(f64, f64)>, row| rows.push(row));
    let rows: Vec<(f64, f64)> = chunks.into_iter().flatten().collect();
    let mut moments = PriceMoments::default();
    for (y, x) in &rows {
        moments.push([*y], [*x]);
    }
    let (price, std_error) = estimator.summarize(&moments);
    let values = rows.into_iter().map(|row| estimator.contribution(&moments, row)).collect();
    Ok(Sample::new(values, price, std_error, config.seed))
}

/// Price a contract.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs, or for a control variate under
/// the Euler scheme.
pub fn price(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<Estimate, EngineError> {
    let estimator = Estimator::new(market, contract, config)?;
    let total = chunk_moments(&estimator, config)
        .into_iter()
        .fold(PriceMoments::default(), PriceMoments::merge);
    Ok(summarize(market, &estimator, &total, config.paths))
}

/// Slope of the payoff on its control variate, fitted from one simulation.
///
/// The hardware's test files hold this slope, so it stays on the 64-bit walk,
/// where changes to the batches cannot move it.
///
/// # Errors
/// Returns [`EngineError`] for the same inputs as [`price`].
pub(crate) fn control_slope(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<f64, EngineError> {
    let estimator = Estimator::new(market, contract, config)?.unbatched();
    let total = chunk_moments(&estimator, config)
        .into_iter()
        .fold(PriceMoments::default(), PriceMoments::merge);
    let ([[slope]], _) = total.slopes();
    Ok(slope)
}

/// Price a contract at a series of growing path counts from one simulation.
///
/// Each checkpoint equals what [`price`] returns for that path count.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs, or when a checkpoint is not a
/// positive multiple of the chunk size at or below `config.paths`.
pub fn price_series(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
    checkpoints: &[u32],
) -> Result<Vec<Estimate>, EngineError> {
    let estimator = Estimator::new(market, contract, config)?;
    let chunks = chunk_moments(&estimator, config);
    checkpoint_series(chunks, config, checkpoints, |moments, paths| {
        summarize(market, &estimator, moments, paths)
    })
}

/// Merge chunks in order, and summarize the running total at each checkpoint.
pub(crate) fn checkpoint_series<const Y: usize, const X: usize, T>(
    chunks: Vec<Moments<Y, X>>,
    config: &SimConfig,
    checkpoints: &[u32],
    summarize: impl Fn(&Moments<Y, X>, u32) -> T,
) -> Result<Vec<T>, EngineError> {
    let chunk_paths = CHUNK_UNITS * if config.variance.antithetic { 2 } else { 1 };
    let bad = |&&p: &&u32| p == 0 || p > config.paths || !p.is_multiple_of(chunk_paths);
    if let Some(&point) = checkpoints.iter().find(bad) {
        return Err(EngineError::OutOfRange {
            field: "checkpoint",
            value: f64::from(point),
            expected: "a multiple of 64 units, at most `paths`",
        });
    }
    let mut running = Moments::default();
    let mut done = 0;
    let mut series = Vec::with_capacity(checkpoints.len());
    for moments in chunks {
        running = running.merge(moments);
        done += chunk_paths;
        if checkpoints.contains(&done) {
            series.push(summarize(&running, done));
        }
    }
    Ok(series)
}

fn summarize(
    market: &Market,
    estimator: &Estimator,
    moments: &PriceMoments,
    paths: u32,
) -> Estimate {
    let price = Measured::new(estimator.summarize(moments), market.spot, paths);
    let Measured { value, std_error, score_scale } = price;
    Estimate { price: value, std_error, paths, score_scale }
}

/// Draw independent outcomes for prediction intervals and risk measures.
///
/// Variance reduction is ignored here. Antithetic pairs are dependent, which
/// would break the exchangeability that split conformal needs.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs.
pub fn outcomes(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<Outcomes, EngineError> {
    contract.validate(market)?;
    config.validate()?;
    let stepper = Stepper::new(market, contract.maturity, config);
    let discount = contract.discount(market);
    let chunks = map_chunks(config.paths, |chunk, units| {
        let mut rng = stream(config.seed, Purpose::Outcomes, chunk);
        let mut normals: Vec<f64> = (0..config.steps).map(|_| 0.0).collect();
        let mut rows = Vec::new();
        for _ in 0..units {
            fill_normals(&mut rng, &mut normals);
            let path = stepper.summarize(&normals, 1.0);
            rows.push((path.terminal, discount * payoff_value(contract, &path)));
        }
        rows
    });
    let (terminal, payoff) = chunks.into_iter().flatten().unzip();
    Ok(Outcomes { terminal, payoff })
}

/// Full paths for display, each with `steps + 1` prices starting at spot.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs.
pub fn sample_paths(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
    how_many: u32,
) -> Result<Vec<Vec<f64>>, EngineError> {
    contract.validate(market)?;
    config.validate()?;
    in_range("sample paths", f64::from(how_many), 1.0, 5_000.0, "1 to 5,000")?;
    let stepper = Stepper::new(market, contract.maturity, config);
    let mut rng = stream(config.seed, Purpose::SamplePaths, 0);
    let mut normals: Vec<f64> = (0..config.steps).map(|_| 0.0).collect();
    let mut paths = Vec::new();
    for _ in 0..how_many {
        fill_normals(&mut rng, &mut normals);
        let (mut price, mut log) = (market.spot, 0.0);
        let mut path = vec![price];
        for z in &normals {
            (price, log) = stepper.advance(price, log, *z);
            path.push(price);
        }
        paths.push(path);
    }
    Ok(paths)
}

/// Mean of the worst `tail` share of losses, where loss is `basis - value`.
///
/// This is a plain sample estimate. Conformal coverage concerns whether one
/// outcome lands in a set, so it says nothing about a tail mean.
///
/// # Errors
/// Returns [`EngineError`] when the sample is empty, holds NaN, or `tail` is
/// not in `(0, 1)`.
pub fn expected_shortfall(values: &[f64], basis: f64, tail: f64) -> Result<f64, EngineError> {
    in_range("tail", tail, 1e-6, 1.0 - 1e-6, "inside (0, 1)")?;
    if values.is_empty() || values.iter().any(|v| v.is_nan()) {
        return Err(EngineError::NotANumber("outcome sample"));
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let size = count(sorted.len());
    let worst: Vec<f64> = sorted
        .iter()
        .enumerate()
        .take_while(|(i, _)| count(*i) < tail * size)
        .map(|(_, v)| *v)
        .collect();
    Ok(basis - worst.iter().sum::<f64>() / count(worst.len()))
}
