//! Monte Carlo option pricing with variance reduction, Greeks and conformal
//! intervals.
//!
//! ```
//! use pathfabric::{Contract, Market, Payoff, Scheme, SimConfig, Variance, price};
//!
//! # fn main() -> Result<(), pathfabric::EngineError> {
//! let market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
//! let contract = Contract { payoff: Payoff::EuropeanCall, strike: 100.0, maturity: 1.0 };
//! let config = SimConfig {
//!     paths: 65_536,
//!     steps: 1,
//!     seed: 7,
//!     scheme: Scheme::Exact,
//!     variance: Variance { antithetic: true, control: true },
//! };
//! let estimate = price(&market, &contract, &config)?;
//! assert!((estimate.price - 10.4506).abs() < 4.0 * estimate.std_error);
//! # Ok(())
//! # }
//! ```

pub mod analytic;
pub mod backtest;
mod barrier;
mod batch;
pub mod calibration;
pub mod conformal;
mod engine;
mod error;
mod estimator;
pub mod experiments;
mod greeks;
pub mod hardware;
pub mod heston;
pub mod history;
pub mod hypothesis;
pub mod intervals;
mod jet;
mod market;
mod measured;
mod numeric;
mod parallel;
mod paths;
mod reference;
mod rng;
mod survival;
pub mod tables;

pub use engine::{
    Estimate, Outcomes, expected_shortfall, outcomes, price, price_series, sample, sample_paths,
};
pub use error::EngineError;
pub use greeks::{Greeks, greeks, greeks_series};
pub use market::{Contract, MAX_PATHS, MAX_STEPS, Market, Payoff, Scheme, SimConfig, Variance};
pub use measured::{Interval, Measured};
pub use reference::{reference_greeks, reference_price};
