//! Calibration of price intervals across random contracts.
//!
//! A conformal interval for the true price needs scores measured against true
//! prices. This module draws contracts from a fixed box, prices each one by
//! simulation and scores it against the deterministic reference. Coverage then
//! holds on average for new contracts drawn from the same box.

use rand::{Rng, RngExt};

use crate::engine::{Estimate, price_series, sample};
use crate::error::EngineError;
use crate::greeks::{Greeks, greeks_series};
use crate::intervals::Sample;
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

/// How unlikely the event is that decides a contract's price.
///
/// Rare events make small runs look more certain than they are, so each group
/// is calibrated separately. For up-and-out calls the event is reaching the
/// barrier. For other payoffs it is finishing in the money.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    /// A typical path finishes in the money, or the barrier is under one
    /// standard deviation away.
    Common,
    /// The strike is up to one standard deviation out of the money, or the
    /// barrier is one to two away.
    Uncommon,
    /// Anything further away.
    Rare,
}

impl Rarity {
    /// Every group, from most to least likely.
    pub const ALL: [Self; 3] = [Self::Common, Self::Uncommon, Self::Rare];

    /// Group of a contract. Uses its terms only, never a simulation result.
    #[must_use]
    pub fn of(market: &Market, contract: &Contract) -> Self {
        let (distance, near) = match contract.payoff {
            Payoff::UpAndOutCall { barrier } => (barrier_distance(market, contract, barrier), 1.0),
            _ => (strike_distance(market, contract), 0.0),
        };
        if distance <= near {
            Self::Common
        } else if distance <= near + 1.0 {
            Self::Uncommon
        } else {
            Self::Rare
        }
    }

    /// Stable identifier, shared with the web demo.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
        }
    }
}

/// Distance from the larger of spot and strike to the barrier, in standard
/// deviations of the log price at expiry.
#[must_use]
pub fn barrier_distance(market: &Market, contract: &Contract, barrier: f64) -> f64 {
    let start = market.spot.max(contract.strike);
    (barrier / start).ln() / (market.vol * contract.maturity.sqrt())
}

/// How far the strike is out of the money, in standard deviations of the log of
/// the price or average that the payoff reads. Negative means in the money.
#[must_use]
pub fn strike_distance(market: &Market, contract: &Contract) -> f64 {
    let drift = (market.rate - 0.5 * market.vol * market.vol) * contract.maturity;
    let spread = market.vol * contract.maturity.sqrt();
    let to_strike = (contract.strike / market.spot).ln();
    match contract.payoff {
        Payoff::EuropeanCall | Payoff::UpAndOutCall { .. } => (to_strike - drift) / spread,
        Payoff::EuropeanPut => (drift - to_strike) / spread,
        // An average over the path has half the drift and a third of the variance.
        Payoff::AsianArithmeticCall | Payoff::AsianGeometricCall => {
            (to_strike - 0.5 * drift) * 3.0_f64.sqrt() / spread
        }
    }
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
    /// Simulation seed, different for every draw.
    seed: u64,
}

impl Draw {
    /// Calibration group of the contract.
    #[must_use]
    pub fn rarity(&self) -> Rarity {
        Rarity::of(&self.market, &self.contract)
    }

    /// Run the contract once and keep every unit, replacing the seed in
    /// `config`.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `config` is invalid.
    pub fn sample(&self, config: &SimConfig) -> Result<Sample, EngineError> {
        sample(&self.market, &self.contract, &SimConfig { seed: self.seed, ..*config })
    }

    /// Price the contract at each checkpoint, replacing the seed in `config`.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `config` or `checkpoints` are invalid.
    pub fn estimate(
        &self,
        config: &SimConfig,
        checkpoints: &[u32],
    ) -> Result<Vec<Estimate>, EngineError> {
        let config = SimConfig { seed: self.seed, ..*config };
        price_series(&self.market, &self.contract, &config, checkpoints)
    }

    /// Estimate the Greeks at each checkpoint, replacing the seed in `config`.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `config` or `checkpoints` are invalid.
    pub fn greeks(
        &self,
        config: &SimConfig,
        checkpoints: &[u32],
    ) -> Result<Vec<Greeks>, EngineError> {
        let config = SimConfig { seed: self.seed, ..*config };
        greeks_series(&self.market, &self.contract, &config, checkpoints)
    }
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
                let seed = seed.wrapping_mul(1_000_003).wrapping_add(u64::from(index));
                return Ok(Draw { market, contract, truth, seed });
            }
        }
        Err(EngineError::Unsupported("a box whose contracts are all nearly worthless"))
    }
}
