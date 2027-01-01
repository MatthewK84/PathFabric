//! Backtest of one-day Value at Risk on real returns.
//!
//! Every limit for a day uses only returns from earlier days.

use crate::analytic::norm_quantile;
use crate::conformal::{conformal_quantile, recency_weights, weighted_quantile};
use crate::error::{EngineError, in_range};
use crate::history::{DailyReturn, Date, daily_returns, parse_prices};
use crate::numeric::{ceil_rank, count};

/// Past returns behind each limit.
pub const WINDOW: usize = 500;
/// Days over which a recency weight halves.
pub const HALF_LIFE: f64 = 80.0;
/// Step size of adaptive conformal inference, from Gibbs and Candes (2021).
pub const STEP: f64 = 0.005;
/// Daily decay of the fast volatility estimate, from `RiskMetrics` (1996).
pub const DECAY: f64 = 0.94;
/// Coverage levels in the published report.
pub const LEVELS: [f64; 2] = [0.95, 0.99];
/// First day tested in the published report.
const FIRST_DAY: Date = Date::new(2008, 1, 1);
/// Last day tested. Fixed, so that newer downloads give the same report.
const LAST_DAY: Date = Date::new(2026, 12, 31);
/// Limit reported when a method cannot name a smaller one. A long position
/// loses at most its whole value.
pub const WHOLE_POSITION: f64 = 1.0;

/// Way of setting a one-day loss limit from past returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskMethod {
    /// Normal quantile with the window's mean and standard deviation.
    Normal,
    /// Normal quantile with zero mean and an exponentially weighted variance.
    FastNormal,
    /// Empirical quantile of the window.
    Historical,
    /// Conformal quantile with weights that favor recent days.
    Recency,
    /// Conformal quantile whose level moves after every day.
    Adaptive,
}

impl RiskMethod {
    /// Every method, rivals first.
    pub const ALL: [Self; 5] =
        [Self::Normal, Self::FastNormal, Self::Historical, Self::Recency, Self::Adaptive];

    /// Whether the limit is a conformal quantile.
    #[must_use]
    pub fn is_conformal(self) -> bool {
        matches!(self, Self::Recency | Self::Adaptive)
    }

    /// Name used in reports.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::FastNormal => "fast_normal",
            Self::Historical => "historical",
            Self::Recency => "recency_conformal",
            Self::Adaptive => "adaptive_conformal",
        }
    }

    /// Name for readers.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::FastNormal => "Normal, fast volatility",
            Self::Historical => "Historical simulation",
            Self::Recency => "Recency-weighted conformal",
            Self::Adaptive => "Adaptive conformal",
        }
    }
}

/// Limit for one day and what then happened. Losses are fractions of the
/// position, and gains are negative losses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forecast {
    /// Index of the day in the returns.
    pub day: usize,
    /// Loss that should be exceeded on a share `1 - level` of days.
    pub limit: f64,
    /// Realized loss.
    pub loss: f64,
}

impl Forecast {
    /// Whether the loss exceeded the limit.
    #[must_use]
    pub fn breached(&self) -> bool {
        self.loss > self.limit
    }
}

/// What a method carries from one day to the next.
struct State {
    /// Exponentially weighted variance.
    variance: f64,
    /// Breach rate that adaptive conformal inference currently aims for.
    target: f64,
}

fn mean(sample: &[f64]) -> f64 {
    sample.iter().sum::<f64>() / count(sample.len())
}

/// Mean and sample variance.
fn moments(sample: &[f64]) -> (f64, f64) {
    let center = mean(sample);
    let squares: f64 = sample.iter().map(|x| (x - center).powi(2)).sum();
    (center, squares / (count(sample.len()) - 1.0))
}

/// Empirical quantile: the smallest loss with a share `level` at or below it.
fn empirical_quantile(losses: &[f64], level: f64) -> Option<f64> {
    let mut ordered = losses.to_vec();
    ordered.sort_by(f64::total_cmp);
    let rank = ceil_rank(level * count(ordered.len()), ordered.len())?;
    ordered.get(rank - 1).copied()
}

/// Conformal quantile at a breach rate that may have drifted out of reach.
/// With `n` scores, no limit short of everything is safe below `1 / (n + 1)`.
fn adaptive_limit(past: &[f64], target: f64) -> Result<f64, EngineError> {
    if target * (count(past.len()) + 1.0) < 1.0 {
        return Ok(WHOLE_POSITION);
    }
    conformal_quantile(past, 1.0 - target)
}

/// Backtest `method` on every day that has [`WINDOW`] returns before it.
///
/// # Errors
/// Returns [`EngineError`] for a level outside 0.5 to 0.99, or a return that
/// is not finite or loses more than the whole position.
pub fn backtest(
    returns: &[f64],
    level: f64,
    method: RiskMethod,
) -> Result<Vec<Forecast>, EngineError> {
    in_range("level", level, 0.5, 0.99, "0.5 to 0.99")?;
    for value in returns {
        in_range("return", *value, -1.0, f64::MAX, "a finite number of at least -1")?;
    }
    let losses: Vec<f64> = returns.iter().map(|r| -r).collect();
    let weights = recency_weights(WINDOW, HALF_LIFE)?;
    let z = norm_quantile(level)?;
    let squares: Vec<f64> = losses.iter().take(WINDOW).map(|l| l * l).collect();
    let mut state = State { variance: mean(&squares), target: 1.0 - level };
    let mut forecasts = Vec::with_capacity(losses.len().saturating_sub(WINDOW));
    for (day, &loss) in losses.iter().enumerate().skip(WINDOW) {
        let past = &losses[day - WINDOW..day];
        let limit = match method {
            RiskMethod::Normal => {
                let (center, variance) = moments(past);
                center + z * variance.sqrt()
            }
            RiskMethod::FastNormal => z * state.variance.sqrt(),
            RiskMethod::Historical => empirical_quantile(past, level).unwrap_or(WHOLE_POSITION),
            RiskMethod::Recency => weighted_quantile(past, &weights, level)?,
            RiskMethod::Adaptive => adaptive_limit(past, state.target)?,
        };
        let forecast = Forecast { day, limit, loss };
        state.variance = DECAY * state.variance + (1.0 - DECAY) * loss * loss;
        state.target += STEP * (1.0 - level - f64::from(forecast.breached()));
        forecasts.push(forecast);
    }
    Ok(forecasts)
}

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

/// Results of one method over a period.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// Days tested.
    pub days: f64,
    /// Days on which the loss exceeded the limit.
    pub breaches: f64,
    /// Average limit.
    pub average_limit: f64,
    /// Average quantile loss. Lower is better. It charges for breaches and for
    /// limits wider than needed.
    pub score: f64,
    /// Days on which the limit was the whole position.
    pub unlimited_days: f64,
    /// Statistical tests of the breaches.
    pub tests: BreachTests,
}

/// Summarize the forecasts of one period.
#[must_use]
pub fn summarize(forecasts: &[Forecast], level: f64) -> Summary {
    let breaches: Vec<bool> = forecasts.iter().map(Forecast::breached).collect();
    let limits: Vec<f64> = forecasts.iter().map(|f| f.limit).collect();
    let scores: Vec<f64> =
        forecasts.iter().map(|f| (f.loss - f.limit) * (level - f64::from(!f.breached()))).collect();
    Summary {
        days: count(forecasts.len()),
        breaches: breaches.iter().map(|b| f64::from(*b)).sum(),
        average_limit: mean(&limits),
        score: mean(&scores),
        unlimited_days: limits.iter().map(|l| f64::from(*l >= WHOLE_POSITION)).sum(),
        tests: breach_tests(&breaches, 1.0 - level),
    }
}

/// Span of days that the published report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// 2008 to 2026.
    Full,
    /// The financial crisis.
    Year2008,
    /// The pandemic.
    Year2020,
}

impl Period {
    /// Every period, longest first.
    pub const ALL: [Self; 3] = [Self::Full, Self::Year2008, Self::Year2020];

    /// Name for readers.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Full => "2008 to 2026",
            Self::Year2008 => "2008",
            Self::Year2020 => "2020",
        }
    }

    fn contains(self, date: Date) -> bool {
        match self {
            Self::Full => true,
            Self::Year2008 => date.year() == 2008,
            Self::Year2020 => date.year() == 2020,
        }
    }
}

/// Returns behind the published report: every test day and the [`WINDOW`]
/// returns before the first one.
///
/// # Errors
/// Returns [`EngineError`] when the CSV does not parse or starts too late.
pub fn published_returns(csv: &str) -> Result<Vec<DailyReturn>, EngineError> {
    let returns = daily_returns(&parse_prices(csv)?);
    let first = returns.partition_point(|r| r.date < FIRST_DAY);
    let end = returns.partition_point(|r| r.date <= LAST_DAY);
    let start = first.checked_sub(WINDOW);
    start
        .and_then(|start| returns.get(start..end))
        .map(<[DailyReturn]>::to_vec)
        .ok_or(EngineError::Unsupported("price history with under 500 returns before 2008"))
}

/// Backtest one method, then summarize each period.
///
/// # Errors
/// Returns [`EngineError`] for the reasons given by [`backtest`].
pub fn evaluate(
    returns: &[DailyReturn],
    level: f64,
    method: RiskMethod,
) -> Result<[(Period, Summary); 3], EngineError> {
    let values: Vec<f64> = returns.iter().map(|r| r.value).collect();
    let forecasts = backtest(&values, level, method)?;
    Ok(Period::ALL.map(|period| {
        let inside = |f: &&Forecast| period.contains(returns[f.day].date);
        let days: Vec<Forecast> = forecasts.iter().filter(inside).copied().collect();
        (period, summarize(&days, level))
    }))
}

/// One published result as a JSON object.
#[must_use]
pub fn summary_json(
    series: &str,
    level: f64,
    method: RiskMethod,
    period: Period,
    s: &Summary,
) -> String {
    format!(
        "{{\"series\":\"{series}\",\"level\":{level},\"method\":\"{}\",\"period\":\"{}\",\
         \"days\":{},\"breaches\":{},\"kupiec\":{:.5},\"clustering\":{:.5},\"joint\":{:.5},\
         \"average_limit\":{:.6},\"score\":{:.8},\"unlimited_days\":{}}}",
        method.id(),
        period.title(),
        s.days,
        s.breaches,
        s.tests.rate,
        s.tests.independence,
        s.tests.joint,
        s.average_limit,
        s.score,
        s.unlimited_days
    )
}
