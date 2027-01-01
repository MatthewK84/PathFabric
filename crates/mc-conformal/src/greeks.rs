//! Delta, gamma and vega with standard errors.
//!
//! Continuous payoffs use pathwise delta and vega. Gamma differentiates the
//! pathwise delta with a likelihood ratio, because the pathwise second
//! derivative misses the kink at the strike. The barrier payoff jumps, so all
//! three of its Greeks use likelihood ratios.

use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig};
use crate::numeric::Moments;
use crate::parallel::map_chunks;
use crate::paths::{PathSummary, Stepper, payoff_value};
use crate::rng::{Purpose, fill_normals, stream};

/// An estimate with its standard error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// Point estimate.
    pub value: f64,
    /// Standard error.
    pub std_error: f64,
}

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
    /// Likelihood-ratio score in volatility.
    vol_score: f64,
}

/// An estimator and its zero-mean control, for each Greek.
type Triple = [(f64, f64); 3];

#[derive(Debug, Clone, Copy)]
struct Setup<'a> {
    stepper: Stepper,
    contract: &'a Contract,
    discount: f64,
    vol: f64,
    root_dt: f64,
}

impl Setup<'_> {
    fn walk(&self, normals: &[f64], sign: f64) -> Tangent {
        let (mut price, mut log) = (self.stepper.spot, 0.0);
        let (mut log_vol, mut weighted, mut log_vol_sum, mut vol_score) = (0.0, 0.0, 0.0, 0.0);
        for z in normals.iter().map(|z| sign * z) {
            (price, log) = self.stepper.advance(price, log, z);
            log_vol += self.root_dt * z - self.vol * self.root_dt * self.root_dt;
            weighted += price * log_vol;
            log_vol_sum += log_vol;
            vol_score += (z * z - 1.0) / self.vol - z * self.root_dt;
        }
        let path = self.stepper.summarize(normals, sign);
        Tangent {
            path,
            terminal_vol: price * log_vol,
            arithmetic_vol: weighted / self.stepper.steps,
            geometric_vol: path.geometric * log_vol_sum / self.stepper.steps,
            first_normal: sign * normals.first().copied().unwrap_or(0.0),
            vol_score,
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

    fn smooth(&self, t: &Tangent) -> Triple {
        let (level, level_vol, slope) = self.exposure(t);
        let spot = self.stepper.spot;
        let score = t.first_normal / (self.vol * self.root_dt);
        let delta = slope * level / spot;
        let gamma = delta / spot * (score - 1.0);
        [(delta, 0.0), (gamma, t.first_normal), (slope * level_vol, 0.0)]
    }

    fn jump(&self, t: &Tangent) -> Triple {
        let value = self.discount * payoff_value(self.contract, &t.path);
        let spot = self.stepper.spot;
        let scale = self.vol * self.root_dt;
        let z = t.first_normal;
        let delta_score = z / (spot * scale);
        let gamma_score = ((z * z - 1.0) / scale - z) / (spot * spot * scale);
        [
            (value * delta_score, delta_score),
            (value * gamma_score, gamma_score),
            (value * t.vol_score, t.vol_score),
        ]
    }

    fn observe(&self, normals: &[f64], sign: f64) -> Triple {
        let tangent = self.walk(normals, sign);
        match self.contract.payoff {
            Payoff::UpAndOutCall { .. } => self.jump(&tangent),
            _ => self.smooth(&tangent),
        }
    }
}

fn average(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1))
}

/// Estimate delta, gamma and vega.
///
/// # Errors
/// Returns [`EngineError`] for invalid inputs, or for the Euler scheme, whose
/// transition density differs from the one these estimators assume.
pub fn greeks(
    market: &Market,
    contract: &Contract,
    config: &SimConfig,
) -> Result<Greeks, EngineError> {
    contract.validate(market)?;
    config.validate()?;
    if config.scheme == Scheme::Euler {
        return Err(EngineError::Unsupported("Greeks need the exact scheme"));
    }
    let setup = Setup {
        stepper: Stepper::new(market, contract.maturity, config),
        contract,
        discount: contract.discount(market),
        vol: market.vol,
        root_dt: (contract.maturity / f64::from(config.steps)).sqrt(),
    };
    let chunks = map_chunks(config.units(), |chunk, units| {
        let mut rng = stream(config.seed, Purpose::Greeks, chunk);
        let mut normals: Vec<f64> = (0..config.steps).map(|_| 0.0).collect();
        let mut moments = [Moments::default(); 3];
        for _ in 0..units {
            fill_normals(&mut rng, &mut normals);
            let mut row = setup.observe(&normals, 1.0);
            if config.variance.antithetic {
                let mirror = setup.observe(&normals, -1.0);
                row = [0, 1, 2].map(|i| average(row[i], mirror[i]));
            }
            for (slot, (y, x)) in moments.iter_mut().zip(row) {
                slot.push(y, x);
            }
        }
        moments
    });
    let total = chunks
        .into_iter()
        .fold([Moments::default(); 3], |sum, part| [0, 1, 2].map(|i| sum[i].merge(part[i])));
    let [delta, gamma, vega] = total.map(|m| {
        let (value, std_error) = m.controlled(0.0);
        Measured { value, std_error }
    });
    Ok(Greeks { delta, gamma, vega })
}
