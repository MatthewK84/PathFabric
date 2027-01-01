//! Delta, gamma and vega with standard errors.
//!
//! Continuous payoffs use pathwise delta and vega. Gamma differentiates the
//! pathwise delta with a likelihood ratio, because the pathwise second
//! derivative misses the kink at the strike. The barrier payoff jumps, so its
//! Greeks come from paths that always survive.

use crate::engine::checkpoint_series;
use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig};
use crate::measured::Measured;
use crate::numeric::Moments;
use crate::parallel::map_chunks;
use crate::paths::{PathSummary, Stepper};
use crate::rng::{Purpose, fill_normals, stream};
use crate::survival::SurvivingPaths;

/// First-order sensitivities and gamma.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Greeks {
    /// Sensitivity to spot.
    pub delta: Measured,
    /// Second derivative in spot.
    pub gamma: Measured,
    /// Sensitivity to volatility, per unit of volatility.
    pub vega: Measured,
}

/// One path with the extra terms its derivatives need.
#[derive(Debug, Clone, Copy)]
struct Tangent {
    path: PathSummary,
    /// Derivatives of the three price summaries in volatility.
    terminal_vol: f64,
    arithmetic_vol: f64,
    geometric_vol: f64,
    first_normal: f64,
}

/// Terms shared by every path of a continuous payoff.
#[derive(Debug, Clone, Copy)]
struct Pathwise<'a> {
    stepper: Stepper,
    contract: &'a Contract,
    discount: f64,
    vol: f64,
    root_dt: f64,
}

impl Pathwise<'_> {
    fn walk(&self, normals: &[f64], sign: f64) -> Tangent {
        let (mut price, mut log) = (self.stepper.spot, 0.0);
        let (mut log_vol, mut weighted, mut log_vol_sum) = (0.0, 0.0, 0.0);
        for z in normals.iter().map(|z| sign * z) {
            (price, log) = self.stepper.advance(price, log, z);
            log_vol += self.root_dt * z - self.vol * self.root_dt * self.root_dt;
            weighted += price * log_vol;
            log_vol_sum += log_vol;
        }
        let path = self.stepper.summarize(normals, sign);
        Tangent {
            path,
            terminal_vol: price * log_vol,
            arithmetic_vol: weighted / self.stepper.steps,
            geometric_vol: path.geometric * log_vol_sum / self.stepper.steps,
            first_normal: sign * normals.first().copied().unwrap_or(0.0),
        }
    }

    /// Price summary behind the payoff, its vol derivative and payoff slope.
    fn exposure(&self, t: &Tangent) -> (f64, f64, f64) {
        let (level, level_vol, slope) = match self.contract.payoff {
            Payoff::EuropeanPut => (t.path.terminal, t.terminal_vol, -1.0),
            Payoff::AsianArithmeticCall => (t.path.arithmetic, t.arithmetic_vol, 1.0),
            Payoff::AsianGeometricCall => (t.path.geometric, t.geometric_vol, 1.0),
            Payoff::EuropeanCall | Payoff::UpAndOutCall { .. } => {
                (t.path.terminal, t.terminal_vol, 1.0)
            }
        };
        let live = slope * (level - self.contract.strike) > 0.0;
        (level, level_vol, if live { slope * self.discount } else { 0.0 })
    }

    /// Delta, gamma and vega of one path, with the first draw as a control.
    fn observe(&self, normals: &[f64], sign: f64) -> ([f64; 3], [f64; 1]) {
        let tangent = self.walk(normals, sign);
        let (level, level_vol, slope) = self.exposure(&tangent);
        let spot = self.stepper.spot;
        let score = tangent.first_normal / (self.vol * self.root_dt);
        let delta = slope * level / spot;
        let gamma = delta / spot * (score - 1.0);
        ([delta, gamma, slope * level_vol], [tangent.first_normal])
    }
}

fn average<const N: usize>(mut a: [f64; N], b: [f64; N]) -> [f64; N] {
    for (left, right) in a.iter_mut().zip(b) {
        *left = f64::midpoint(*left, right);
    }
    a
}

/// Average an estimator of the three Greeks over every unit, and adjust for
/// its controls, whose means are zero.
fn simulate<const X: usize>(
    spot: f64,
    config: &SimConfig,
    checkpoints: &[u32],
    observe: impl Fn(&[f64], f64) -> ([f64; 3], [f64; X]) + Sync + Send,
) -> Result<Vec<Greeks>, EngineError> {
    let chunks = map_chunks(config.units(), |chunk, units| {
        let mut rng = stream(config.seed, Purpose::Greeks, chunk);
        let mut normals: Vec<f64> = (0..config.steps).map(|_| 0.0).collect();
        let mut moments = Moments::<3, X>::default();
        for _ in 0..units {
            fill_normals(&mut rng, &mut normals);
            let (mut greeks, mut controls) = observe(&normals, 1.0);
            if config.variance.antithetic {
                let (mirror, mirror_controls) = observe(&normals, -1.0);
                greeks = average(greeks, mirror);
                controls = average(controls, mirror_controls);
            }
            moments.push(greeks, controls);
        }
        moments
    });
    let finish = |moments: &Moments<3, X>, paths: u32| {
        let [delta, gamma, vega] = moments.controlled([0.0; X]);
        Greeks {
            delta: Measured::new(delta, 1.0, paths),
            gamma: Measured::new(gamma, spot.recip(), paths),
            vega: Measured::new(vega, spot, paths),
        }
    };
    if checkpoints.is_empty() {
        let total = chunks.into_iter().fold(Moments::default(), Moments::merge);
        return Ok(vec![finish(&total, config.paths)]);
    }
    checkpoint_series(chunks, config, checkpoints, finish)
}

/// Estimate delta, gamma and vega.
///
/// The control switch has no effect, because the Greeks always use the
/// controls that suit the payoff.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs, or for the Euler scheme, whose
/// transition density differs from the one these estimators assume.
pub fn greeks(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<Greeks, EngineError> {
    let mut whole_run = run(market, contract, config, &[])?;
    whole_run.pop().ok_or(EngineError::Unsupported("an empty run"))
}

/// Estimate the Greeks at a series of growing path counts from one simulation.
///
/// Each checkpoint equals what [`greeks`] returns for that path count.
///
/// # Errors
/// Returns [`EngineError`] for the inputs that [`greeks`] rejects, or when a
/// checkpoint is not a positive multiple of the chunk size at or below
/// `config.paths`.
pub fn greeks_series(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
    checkpoints: &[u32],
) -> Result<Vec<Greeks>, EngineError> {
    if checkpoints.is_empty() {
        return Ok(Vec::new());
    }
    run(market, contract, config, checkpoints)
}

/// Estimates at each checkpoint, or for the whole run when there are none.
fn run(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
    checkpoints: &[u32],
) -> Result<Vec<Greeks>, EngineError> {
    contract.validate(market)?;
    config.validate()?;
    if config.scheme == Scheme::Euler {
        return Err(EngineError::Unsupported("Greeks need the exact scheme"));
    }
    if let Payoff::UpAndOutCall { barrier } = contract.payoff {
        let paths = SurvivingPaths::new(market, contract, barrier, config.steps);
        let observe = |normals: &[f64], sign: f64| paths.observe(normals, sign);
        return simulate(market.spot, config, checkpoints, observe);
    }
    let pathwise = Pathwise {
        stepper: Stepper::new(market, contract.maturity, config),
        contract,
        discount: contract.discount(market),
        vol: market.vol,
        root_dt: (contract.maturity / f64::from(config.steps)).sqrt(),
    };
    let observe = |normals: &[f64], sign: f64| pathwise.observe(normals, sign);
    simulate(market.spot, config, checkpoints, observe)
}
