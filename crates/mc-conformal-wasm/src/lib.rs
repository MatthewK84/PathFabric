//! Browser bindings. Each call is pure: same request, same report.

use mc_conformal::calibration::{PayoffKind, Rarity};
use mc_conformal::conformal::{lower_bound, outcome_interval, price_interval};
use mc_conformal::experiments::{RegimeShift, misspecification_curve, regime_shift_coverage};
use mc_conformal::tables::{GREEKS, STEPS};
use mc_conformal::{
    Contract, EngineError, Estimate, Interval, Market, Scheme, SimConfig, Variance,
    expected_shortfall, greeks, outcomes, price_series, reference_price, sample_paths,
};
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

const OUTCOME_PATHS: u32 = 20_000;
const SHOWN_PATHS: u32 = 60;
const BINS: u32 = 48;
const TAIL: f64 = 0.05;

/// Payoff family, in the order the page lists them.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy)]
pub enum Family {
    /// European call.
    EuropeanCall,
    /// European put.
    EuropeanPut,
    /// Arithmetic Asian call.
    AsianArithmeticCall,
    /// Geometric Asian call.
    AsianGeometricCall,
    /// Up-and-out call.
    UpAndOutCall,
}

impl From<Family> for PayoffKind {
    fn from(family: Family) -> Self {
        match family {
            Family::EuropeanCall => Self::EuropeanCall,
            Family::EuropeanPut => Self::EuropeanPut,
            Family::AsianArithmeticCall => Self::AsianArithmeticCall,
            Family::AsianGeometricCall => Self::AsianGeometricCall,
            Family::UpAndOutCall => Self::UpAndOutCall,
        }
    }
}

/// Inputs from the page.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy)]
pub struct Request {
    /// Payoff family.
    pub family: Family,
    /// Price of the underlying.
    pub spot: f64,
    /// Strike price.
    pub strike: f64,
    /// Annual volatility.
    pub vol: f64,
    /// Annual rate.
    pub rate: f64,
    /// Years to expiry.
    pub maturity: f64,
    /// Knock-out level. Ignored by other payoffs.
    pub barrier: f64,
    /// Target coverage.
    pub level: f64,
    /// Random seed.
    pub seed: u32,
    /// Use antithetic pairs.
    pub antithetic: bool,
    /// Use a control variate.
    pub control: bool,
}

#[wasm_bindgen]
impl Request {
    /// An at-the-money one-year call.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Identifier of the calibration group this contract belongs to.
    #[must_use]
    pub fn group(&self) -> String {
        let (market, contract) = self.terms();
        Rarity::of(&market, &contract).id().to_owned()
    }

    fn terms(&self) -> (Market, Contract) {
        let payoff = PayoffKind::from(self.family).payoff(self.barrier);
        let market = Market { spot: self.spot, rate: self.rate, vol: self.vol };
        (market, Contract { payoff, strike: self.strike, maturity: self.maturity })
    }
}

impl Default for Request {
    fn default() -> Self {
        Self {
            family: Family::EuropeanCall,
            spot: 100.0,
            strike: 100.0,
            vol: 0.2,
            rate: 0.05,
            maturity: 1.0,
            barrier: 130.0,
            level: 0.9,
            seed: 7,
            antithetic: false,
            control: false,
        }
    }
}

/// Everything the page draws for one request.
#[wasm_bindgen(getter_with_clone)]
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Deterministic reference price.
    pub reference: f64,
    /// Flat rows of `price, std_error, conformal low, conformal high,
    /// normal low, normal high`, one per checkpoint.
    pub series: Vec<f64>,
    /// Rows of `value, std error, conformal low, conformal high`, for delta,
    /// gamma and vega.
    pub greeks: Vec<f64>,
    /// Flat sample paths, `steps + 1` prices each.
    pub paths: Vec<f64>,
    /// Monitoring dates per path.
    pub steps: u32,
    /// Conformal prediction interval for the terminal price.
    pub terminal_interval: Vec<f64>,
    /// Left edge, bin width, then the share of terminal prices in each bin.
    pub terminal_histogram: Vec<f64>,
    /// Left edge, bin width, then the share of discounted payoffs in each bin.
    pub payoff_histogram: Vec<f64>,
    /// 95% Value at Risk and expected shortfall of holding one share.
    pub risk: Vec<f64>,
    /// Flat pairs of `actual volatility, measured coverage`.
    pub misspecification: Vec<f64>,
}

/// Left edge, bin width and bin shares. Values above the range are left out.
fn histogram(values: &[f64], low: f64, high: f64) -> Vec<f64> {
    let width = (high - low).max(1e-9) / f64::from(BINS);
    let share = values.iter().map(|_| 1.0).sum::<f64>().recip();
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mut bins = vec![low, width];
    let mut from = sorted.partition_point(|v| *v < low);
    for bin in 1..=BINS {
        let to = sorted.partition_point(|v| *v < low + width * f64::from(bin));
        bins.push(sorted[from..to].iter().map(|_| share).sum());
        from = to;
    }
    bins
}

fn series_row(estimate: &Estimate, quantile: f64, level: f64) -> Result<[f64; 6], EngineError> {
    let conformal = price_interval(estimate, quantile);
    let normal: Interval = estimate.normal_interval(level)?;
    Ok([
        estimate.price,
        estimate.std_error,
        conformal.lower,
        conformal.upper,
        normal.lower,
        normal.upper,
    ])
}

fn fill_outcomes(
    report: &mut Report,
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
    level: f64,
) -> Result<(), EngineError> {
    let sample = outcomes(market, contract, &SimConfig { paths: OUTCOME_PATHS, ..*config })?;
    let band = outcome_interval(&sample.terminal, level)?;
    let wide = outcome_interval(&sample.terminal, 0.995)?;
    let top = outcome_interval(&sample.payoff, 0.99)?.upper;
    report.terminal_interval = vec![band.lower, band.upper];
    report.terminal_histogram = histogram(&sample.terminal, wide.lower, wide.upper);
    report.payoff_histogram = histogram(&sample.payoff, 0.0, top);
    report.risk = vec![
        market.spot - lower_bound(&sample.terminal, 1.0 - TAIL)?,
        expected_shortfall(&sample.terminal, market.spot, TAIL)?,
    ];
    Ok(())
}

fn same_length(scores: usize, weights: usize) -> Result<(), EngineError> {
    if scores == weights {
        return Ok(());
    }
    Err(EngineError::LengthMismatch { scores, weights })
}

fn build(
    request: &Request,
    checkpoints: &[u32],
    quantiles: &[f64],
    greek_quantiles: &[f64],
) -> Result<Report, EngineError> {
    same_length(checkpoints.len(), quantiles.len())?;
    same_length(GREEKS.len(), greek_quantiles.len())?;
    let kind = PayoffKind::from(request.family);
    let (market, contract) = request.terms();
    let config = SimConfig {
        paths: checkpoints.iter().copied().max().unwrap_or(0),
        steps: kind.monitoring_steps(STEPS),
        seed: u64::from(request.seed),
        scheme: Scheme::Exact,
        variance: Variance { antithetic: request.antithetic, control: request.control },
    };
    let mut series = Vec::new();
    for (estimate, quantile) in
        price_series(&market, &contract, &config, checkpoints)?.iter().zip(quantiles)
    {
        series.extend(series_row(estimate, *quantile, request.level)?);
    }
    let run = greeks(&market, &contract, &config)?;
    let measured = [run.delta, run.gamma, run.vega];
    let shown =
        sample_paths(&market, &contract, &SimConfig { steps: STEPS, ..config }, SHOWN_PATHS)?;
    let multiples: Vec<f64> = (0..=15_u32).map(|i| 0.5 + 0.1 * f64::from(i)).collect();
    let curve =
        misspecification_curve(&market, request.maturity, request.level, &multiples, config.seed)?;
    let mut report = Report {
        reference: reference_price(&market, &contract, config.steps)?,
        series,
        greeks: measured
            .iter()
            .zip(greek_quantiles)
            .flat_map(|(greek, quantile)| {
                let interval = greek.calibrated_interval(*quantile);
                [greek.value, greek.std_error, interval.lower, interval.upper]
            })
            .collect(),
        paths: shown.into_iter().flatten().collect(),
        steps: STEPS,
        misspecification: curve.iter().flat_map(|p| [p.actual_vol, p.coverage]).collect(),
        ..Report::default()
    };
    fill_outcomes(&mut report, &market, &contract, &config, request.level)?;
    Ok(report)
}

/// Run one request.
///
/// `quantiles` holds the calibrated conformal quantile for each checkpoint, and
/// `greek_quantiles` those for delta, gamma and vega at the last one.
///
/// # Errors
/// Throws a JavaScript `Error` that names the rejected input.
#[wasm_bindgen]
pub fn simulate(
    request: &Request,
    checkpoints: &[u32],
    quantiles: &[f64],
    greek_quantiles: &[f64],
) -> Result<Report, JsError> {
    Ok(build(request, checkpoints, quantiles, greek_quantiles)?)
}

/// Coverage through a volatility jump, as flat rows of `time, equal weights,
/// recency weights`. Volatility doubles at observation 600.
///
/// # Errors
/// Throws a JavaScript `Error` when `level` is not in `(0, 1)`.
#[wasm_bindgen]
pub fn regime_shift(level: f64, seed: u32) -> Result<Vec<f64>, JsError> {
    let shift = RegimeShift {
        length: 1_200,
        shift_at: 600,
        start: 400,
        stride: 10,
        multiple: 2.0,
        half_life: 80.0,
        replicates: 1_000,
    };
    let mut rows = Vec::new();
    for point in regime_shift_coverage(&shift, level, u64::from(seed))? {
        let time = u32::try_from(point.time).map_or(f64::NAN, f64::from);
        rows.extend([time, point.equal, point.recent]);
    }
    Ok(rows)
}
