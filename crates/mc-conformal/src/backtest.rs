//! Backtest of one-day Value at Risk on real returns.
//!
//! Every limit for a day uses only returns from earlier days.

use crate::analytic::norm_quantile;
use crate::conformal::{conformal_quantile, recency_weights, weighted_quantile};
use crate::error::{EngineError, in_range};
use crate::history::{DailyReturn, Date, daily_returns, parse_prices};
use crate::hypothesis::{BreachTests, ScoreTest, breach_tests};
use crate::numeric::{ceil_rank, count, mean};

/// Past returns behind each limit.
pub const WINDOW: usize = 500;
/// Returns needed before the first tested day. The volatility that scales the
/// oldest return in the first window needs a window of its own.
pub const HISTORY: usize = 2 * WINDOW;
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

/// How past losses are put on a common scale before a rule reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    /// Losses as they are.
    Raw,
    /// Losses divided by the fast volatility known before each day. The limit
    /// is multiplied by today's volatility.
    Filtered,
}

/// How a limit is read from scaled losses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Normal quantile. Raw losses supply a mean and standard deviation.
    /// Filtered losses are taken to have mean zero and variance one.
    Normal,
    /// Empirical quantile.
    Historical,
    /// Conformal quantile with equal weights.
    Conformal,
    /// Conformal quantile with weights that favor recent days.
    Recency,
    /// Conformal quantile whose level moves after every day.
    Adaptive,
}

/// Way of setting a one-day loss limit from past returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RiskMethod {
    /// Scale of the past losses.
    pub scale: Scale,
    /// Rule applied to them.
    pub rule: Rule,
}

impl RiskMethod {
    /// The rival in the conformal question: empirical quantiles of filtered
    /// losses, as in Hull and White (1998).
    pub const FILTERED_HISTORICAL: Self = Self::new(Scale::Filtered, Rule::Historical);

    /// Every method. Raw losses come first, and rivals come before conformal.
    pub const ALL: [Self; 10] = [
        Self::new(Scale::Raw, Rule::Normal),
        Self::new(Scale::Raw, Rule::Historical),
        Self::new(Scale::Raw, Rule::Conformal),
        Self::new(Scale::Raw, Rule::Recency),
        Self::new(Scale::Raw, Rule::Adaptive),
        Self::new(Scale::Filtered, Rule::Normal),
        Self::FILTERED_HISTORICAL,
        Self::new(Scale::Filtered, Rule::Conformal),
        Self::new(Scale::Filtered, Rule::Recency),
        Self::new(Scale::Filtered, Rule::Adaptive),
    ];

    /// Pair a scale with a rule.
    #[must_use]
    pub const fn new(scale: Scale, rule: Rule) -> Self {
        Self { scale, rule }
    }

    /// Whether the limit is a conformal quantile.
    #[must_use]
    pub fn is_conformal(self) -> bool {
        matches!(self.rule, Rule::Conformal | Rule::Recency | Rule::Adaptive)
    }

    /// Name used in reports.
    #[must_use]
    pub fn id(self) -> &'static str {
        match (self.scale, self.rule) {
            (Scale::Raw, Rule::Normal) => "normal",
            (Scale::Raw, Rule::Historical) => "historical",
            (Scale::Raw, Rule::Conformal) => "conformal",
            (Scale::Raw, Rule::Recency) => "recency_conformal",
            (Scale::Raw, Rule::Adaptive) => "adaptive_conformal",
            (Scale::Filtered, Rule::Normal) => "fast_normal",
            (Scale::Filtered, Rule::Historical) => "filtered_historical",
            (Scale::Filtered, Rule::Conformal) => "filtered_conformal",
            (Scale::Filtered, Rule::Recency) => "filtered_recency_conformal",
            (Scale::Filtered, Rule::Adaptive) => "filtered_adaptive_conformal",
        }
    }

    /// Name for readers.
    #[must_use]
    pub fn title(self) -> &'static str {
        match (self.scale, self.rule) {
            (Scale::Raw, Rule::Normal) => "Normal",
            (Scale::Raw, Rule::Historical) => "Historical simulation",
            (Scale::Raw, Rule::Conformal) => "Conformal",
            (Scale::Raw, Rule::Recency) => "Recency-weighted conformal",
            (Scale::Raw, Rule::Adaptive) => "Adaptive conformal",
            (Scale::Filtered, Rule::Normal) => "Normal, fast volatility",
            (Scale::Filtered, Rule::Historical) => "Filtered historical simulation",
            (Scale::Filtered, Rule::Conformal) => "Filtered conformal",
            (Scale::Filtered, Rule::Recency) => "Filtered recency-weighted conformal",
            (Scale::Filtered, Rule::Adaptive) => "Filtered adaptive conformal",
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

    /// Quantile loss. Lower is better. It charges for breaches and for limits
    /// wider than needed.
    #[must_use]
    pub fn score(&self, level: f64) -> f64 {
        (self.loss - self.limit) * (level - f64::from(!self.breached()))
    }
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
fn adaptive_quantile(past: &[f64], target: f64) -> Result<Option<f64>, EngineError> {
    if target * (count(past.len()) + 1.0) < 1.0 {
        return Ok(None);
    }
    conformal_quantile(past, 1.0 - target).map(Some)
}

/// Fast volatility known before each day. The first [`WINDOW`] losses set the
/// starting value, which then also stands for those days.
fn fast_volatility(losses: &[f64]) -> Vec<f64> {
    let squares: Vec<f64> = losses.iter().map(|l| l * l).collect();
    // The floor keeps a history without any movement from dividing by zero.
    let start = mean(&squares[..WINDOW.min(squares.len())]).max(f64::MIN_POSITIVE);
    let mut variance = start;
    let mut path = Vec::with_capacity(losses.len());
    for (day, square) in squares.iter().enumerate() {
        path.push(variance.sqrt());
        if day >= WINDOW {
            variance = (DECAY * variance + (1.0 - DECAY) * square).max(f64::MIN_POSITIVE);
        }
    }
    path
}

/// A method with everything that stays fixed during a backtest.
struct Forecaster {
    method: RiskMethod,
    level: f64,
    weights: Vec<f64>,
    z: f64,
}

impl Forecaster {
    /// Quantile of scaled past losses, or `None` when no finite one is safe.
    /// `target` is the breach rate that the adaptive rule aims for.
    fn quantile(&self, past: &[f64], target: f64) -> Result<Option<f64>, EngineError> {
        match (self.method.rule, self.method.scale) {
            (Rule::Normal, Scale::Raw) => {
                let (center, variance) = moments(past);
                Ok(Some(center + self.z * variance.sqrt()))
            }
            (Rule::Normal, Scale::Filtered) => Ok(Some(self.z)),
            (Rule::Historical, _) => Ok(empirical_quantile(past, self.level)),
            (Rule::Conformal, _) => conformal_quantile(past, self.level).map(Some),
            (Rule::Recency, _) => weighted_quantile(past, &self.weights, self.level).map(Some),
            (Rule::Adaptive, _) => adaptive_quantile(past, target),
        }
    }
}

/// Backtest `method` on every day that has [`HISTORY`] returns before it.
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
    let volatility = match method.scale {
        Scale::Raw => vec![1.0; losses.len()],
        Scale::Filtered => fast_volatility(&losses),
    };
    let scaled: Vec<f64> =
        losses.iter().zip(&volatility).map(|(loss, scale)| loss / scale).collect();
    let weights = recency_weights(WINDOW, HALF_LIFE)?;
    let forecaster = Forecaster { method, level, weights, z: norm_quantile(level)? };
    let mut target = 1.0 - level;
    let mut forecasts = Vec::with_capacity(losses.len().saturating_sub(HISTORY));
    for day in HISTORY..losses.len() {
        let quantile = forecaster.quantile(&scaled[day - WINDOW..day], target)?;
        let limit = quantile.map_or(WHOLE_POSITION, |q| (q * volatility[day]).min(WHOLE_POSITION));
        let forecast = Forecast { day, limit, loss: losses[day] };
        target += STEP * (1.0 - level - f64::from(forecast.breached()));
        forecasts.push(forecast);
    }
    Ok(forecasts)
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
    /// Average of [`Forecast::score`]. Lower is better.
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
    let scores: Vec<f64> = forecasts.iter().map(|f| f.score(level)).collect();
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

/// Returns behind the published report: every test day and the [`HISTORY`]
/// returns before the first one.
///
/// # Errors
/// Returns [`EngineError`] when the CSV does not parse or starts too late.
pub fn published_returns(csv: &str) -> Result<Vec<DailyReturn>, EngineError> {
    let returns = daily_returns(&parse_prices(csv)?);
    let first = returns.partition_point(|r| r.date < FIRST_DAY);
    let end = returns.partition_point(|r| r.date <= LAST_DAY);
    let start = first.checked_sub(HISTORY);
    start
        .and_then(|start| returns.get(start..end))
        .map(<[DailyReturn]>::to_vec)
        .ok_or(EngineError::Unsupported("price history with under 1,000 returns before 2008"))
}

/// Everything the published report needs from one method at one level.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// Method tested.
    pub method: RiskMethod,
    /// Share of days on which the limit should hold.
    pub level: f64,
    /// Results for each period.
    pub periods: [(Period, Summary); 3],
    /// Score of every tested day, oldest first.
    pub scores: Vec<f64>,
}

/// Backtest one method, then summarize each period.
///
/// # Errors
/// Returns [`EngineError`] for the reasons given by [`backtest`].
pub fn evaluate(
    returns: &[DailyReturn],
    level: f64,
    method: RiskMethod,
) -> Result<Evaluation, EngineError> {
    let values: Vec<f64> = returns.iter().map(|r| r.value).collect();
    let forecasts = backtest(&values, level, method)?;
    let periods = Period::ALL.map(|period| {
        let inside = |f: &&Forecast| period.contains(returns[f.day].date);
        let days: Vec<Forecast> = forecasts.iter().filter(inside).copied().collect();
        (period, summarize(&days, level))
    });
    let scores = forecasts.iter().map(|f| f.score(level)).collect();
    Ok(Evaluation { method, level, periods, scores })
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

/// One score comparison with filtered historical simulation as JSON fields,
/// without the adjustment for running several tests.
#[must_use]
pub fn comparison_json(series: &str, level: f64, method: RiskMethod, test: &ScoreTest) -> String {
    format!(
        "\"series\":\"{series}\",\"level\":{level},\"method\":\"{}\",\"gap\":{:.8},\"p_value\":{:.5}",
        method.id(),
        test.gap,
        test.p_value
    )
}
