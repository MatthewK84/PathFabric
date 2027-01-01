//! Calibration of price intervals across random contracts.
//!
//! A conformal interval for the true price needs scores measured against true
//! prices. This module draws contracts from a fixed box, prices each one by
//! simulation and scores it against the deterministic reference. Coverage then
//! holds on average for new contracts drawn from the same box.

use rand::{Rng, RngExt};

use crate::engine::{Estimate, price_series};
use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff, SimConfig};
use crate::reference::reference_price;
use crate::rng::{Purpose, stream};

/// Payoff family, without contract terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayoffKind {
    /// European call.
    EuropeanCall,
    /// European put.
    EuropeanPut,
    /// Arithmetic-average Asian call.
    AsianArithmeticCall,
    /// Geometric-average Asian call.
    AsianGeometricCall,
    /// Up-and-out call.
    UpAndOutCall,
}

impl PayoffKind {
    /// Every family.
    pub const ALL: [Self; 5] = [
        Self::EuropeanCall,
        Self::EuropeanPut,
        Self::AsianArithmeticCall,
        Self::AsianGeometricCall,
        Self::UpAndOutCall,
    ];

    /// Stable identifier, shared with the web demo.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::EuropeanCall => "european_call",
            Self::EuropeanPut => "european_put",
            Self::AsianArithmeticCall => "asian_arithmetic_call",
            Self::AsianGeometricCall => "asian_geometric_call",
            Self::UpAndOutCall => "up_and_out_call",
        }
    }

    /// Steps worth simulating. The exact scheme prices a European option in
    /// one step, because only the terminal price matters.
    #[must_use]
    pub fn monitoring_steps(self, requested: u32) -> u32 {
        match self {
            Self::EuropeanCall | Self::EuropeanPut => 1,
            _ => requested,
        }
    }

    /// Build a payoff. `barrier` is used only by the up-and-out call.
    #[must_use]
    pub fn payoff(self, barrier: f64) -> Payoff {
        match self {
            Self::EuropeanCall => Payoff::EuropeanCall,
            Self::EuropeanPut => Payoff::EuropeanPut,
            Self::AsianArithmeticCall => Payoff::AsianArithmeticCall,
            Self::AsianGeometricCall => Payoff::AsianGeometricCall,
            Self::UpAndOutCall => Payoff::UpAndOutCall { barrier },
        }
    }
}

/// Parameter ranges. Scores do not change with the currency unit, so spot is
/// fixed and strikes are relative to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibrationBox {
    /// Strike as a multiple of spot.
    pub moneyness: (f64, f64),
    /// Annual volatility.
    pub vol: (f64, f64),
    /// Annual rate.
    pub rate: (f64, f64),
    /// Years to expiry.
    pub maturity: (f64, f64),
    /// Barrier as a multiple of the larger of spot and strike.
    pub barrier: (f64, f64),
}

/// The box behind the published tables and the demo's slider limits.
pub const STANDARD_BOX: CalibrationBox = CalibrationBox {
    moneyness: (0.8, 1.5),
    vol: (0.1, 0.5),
    rate: (0.0, 0.08),
    maturity: (0.1, 2.0),
    barrier: (1.05, 1.8),
};

/// Smallest price in the calibrated population, as a share of spot.
///
/// Below this, most runs pay zero on every path. Counting such contracts would
/// flatter conformal intervals in comparisons without any practical meaning.
pub const MIN_PRICE_SHARE: f64 = 1e-4;

const CALIBRATION_SPOT: f64 = 100.0;
const MAX_ATTEMPTS: u32 = 1_000;

fn uniform<R: Rng>(rng: &mut R, range: (f64, f64)) -> f64 {
    let u: f64 = rng.random();
    range.0 + (range.1 - range.0) * u
}

/// A contract drawn from the box, with its deterministic price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    /// Market state.
    pub market: Market,
    /// Contract terms.
    pub contract: Contract,
    /// Reference price.
    pub truth: f64,
}

impl CalibrationBox {
    /// Draw contract number `index` uniformly from the part of the box where
    /// the price is at least [`MIN_PRICE_SHARE`] of spot.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `steps` is zero, a range is invalid, or no
    /// draw reaches the minimum price.
    pub fn draw(
        &self,
        kind: PayoffKind,
        steps: u32,
        seed: u64,
        index: u32,
    ) -> Result<Draw, EngineError> {
        let mut rng = stream(seed, Purpose::Contracts, index);
        for _ in 0..MAX_ATTEMPTS {
            let market = Market {
                spot: CALIBRATION_SPOT,
                vol: uniform(&mut rng, self.vol),
                rate: uniform(&mut rng, self.rate),
            };
            let strike = CALIBRATION_SPOT * uniform(&mut rng, self.moneyness);
            let maturity = uniform(&mut rng, self.maturity);
            let barrier = strike.max(CALIBRATION_SPOT) * uniform(&mut rng, self.barrier);
            let contract = Contract { payoff: kind.payoff(barrier), strike, maturity };
            let truth = reference_price(&market, &contract, steps)?;
            if truth >= MIN_PRICE_SHARE * CALIBRATION_SPOT {
                return Ok(Draw { market, contract, truth });
            }
        }
        Err(EngineError::Unsupported("a box whose contracts are all nearly worthless"))
    }
}

/// One contract priced at every checkpoint, with its reference price.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    /// Deterministic reference price.
    pub truth: f64,
    /// Estimates, one per checkpoint.
    pub estimates: Vec<Estimate>,
}

/// Draw, price and reference one contract.
///
/// The simulation seed is derived from `seed` and `index`, so trials are
/// independent of each other.
///
/// # Errors
/// Returns [`EngineError`] when `config` or `checkpoints` are invalid.
pub fn run_trial(
    kind: PayoffKind,
    config: &SimConfig,
    checkpoints: &[u32],
    seed: u64,
    index: u32,
) -> Result<Trial, EngineError> {
    let Draw { market, contract, truth } = STANDARD_BOX.draw(kind, config.steps, seed, index)?;
    let trial_seed = seed.wrapping_mul(1_000_003).wrapping_add(u64::from(index));
    let trial_config = SimConfig { seed: trial_seed, ..*config };
    Ok(Trial { truth, estimates: price_series(&market, &contract, &trial_config, checkpoints)? })
}
