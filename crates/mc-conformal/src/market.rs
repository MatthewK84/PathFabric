//! Market state, contract terms and simulation settings.

use crate::error::{EngineError, in_range};

/// Market state for one asset with constant rate and volatility.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Market {
    /// Current price of the underlying.
    pub spot: f64,
    /// Continuously compounded risk-free rate per year.
    pub rate: f64,
    /// Volatility per square-root year.
    pub vol: f64,
}

/// Supported payoffs. Averages and barriers are observed at path steps only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Payoff {
    /// `max(S_T - K, 0)`.
    EuropeanCall,
    /// `max(K - S_T, 0)`.
    EuropeanPut,
    /// `max(mean(S) - K, 0)` with an arithmetic mean.
    AsianArithmeticCall,
    /// `max(mean(S) - K, 0)` with a geometric mean.
    AsianGeometricCall,
    /// European call that dies if any observed price reaches `barrier`.
    UpAndOutCall {
        /// Knock-out level. Must exceed both spot and strike.
        barrier: f64,
    },
}

/// Contract terms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contract {
    /// Payoff rule.
    pub payoff: Payoff,
    /// Strike price.
    pub strike: f64,
    /// Time to expiry in years.
    pub maturity: f64,
}

/// Path discretization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// Exact lognormal transition. No discretization bias.
    Exact,
    /// Euler-Maruyama on the price. Carries bias that shrinks with step size.
    Euler,
}

/// Variance-reduction switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variance {
    /// Pair each path with its mirror image.
    pub antithetic: bool,
    /// Regress on a control whose mean is known in closed form.
    pub control: bool,
}

/// Simulation settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimConfig {
    /// Total paths, counting both halves of an antithetic pair.
    pub paths: u32,
    /// Time steps per path. Also the number of monitoring dates.
    pub steps: u32,
    /// Seed. Equal seeds give equal results at any thread count.
    pub seed: u64,
    /// Discretization.
    pub scheme: Scheme,
    /// Variance reduction.
    pub variance: Variance,
}

/// Largest accepted path count.
pub const MAX_PATHS: u32 = 50_000_000;
/// Largest accepted step count.
pub const MAX_STEPS: u32 = 10_000;
const MIN_PATHS: u32 = 8;

impl Market {
    /// Check every field.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] for the first bad field.
    pub fn validate(&self) -> Result<(), EngineError> {
        in_range("spot", self.spot, 1e-6, 1e9, "1e-6 to 1e9")?;
        in_range("rate", self.rate, -0.5, 1.0, "-0.5 to 1.0")?;
        in_range("vol", self.vol, 1e-4, 5.0, "1e-4 to 5.0")?;
        Ok(())
    }
}

impl Contract {
    /// Check the terms against the market.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] for the first bad field.
    pub fn validate(&self, market: &Market) -> Result<(), EngineError> {
        market.validate()?;
        in_range("strike", self.strike, 1e-6, 1e9, "1e-6 to 1e9")?;
        in_range("maturity", self.maturity, 1e-4, 50.0, "1e-4 to 50 years")?;
        let Payoff::UpAndOutCall { barrier } = self.payoff else {
            return Ok(());
        };
        let floor = market.spot.max(self.strike);
        if barrier.is_finite() && barrier > floor {
            return Ok(());
        }
        Err(EngineError::OutOfRange {
            field: "barrier",
            value: barrier,
            expected: "above both spot and strike",
        })
    }

    /// Discount factor to expiry.
    #[must_use]
    pub fn discount(&self, market: &Market) -> f64 {
        (-market.rate * self.maturity).exp()
    }
}

impl SimConfig {
    /// Check path and step counts.
    ///
    /// # Errors
    /// Returns [`EngineError`] when a count is out of range or odd under
    /// antithetic sampling.
    pub fn validate(&self) -> Result<(), EngineError> {
        let (low, high) = (f64::from(MIN_PATHS), f64::from(MAX_PATHS));
        in_range("paths", f64::from(self.paths), low, high, "8 to 50,000,000")?;
        let most = f64::from(MAX_STEPS);
        in_range("steps", f64::from(self.steps), 1.0, most, "1 to 10,000")?;
        if self.variance.antithetic && !self.paths.is_multiple_of(2) {
            return Err(EngineError::OddPathCount(self.paths));
        }
        Ok(())
    }

    /// Independent sampling units: pairs when antithetic, paths otherwise.
    #[must_use]
    pub(crate) fn units(&self) -> u32 {
        if self.variance.antithetic { self.paths / 2 } else { self.paths }
    }
}
