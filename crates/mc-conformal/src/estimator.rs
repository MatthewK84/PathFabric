//! What one path contributes to a price.
//!
//! An estimator turns a row of normal draws into a discounted payoff and, when
//! variance reduction asks for one, a control whose mean is known exactly. The
//! engine averages these pairs without knowing which payoff produced them.

use crate::analytic::{arithmetic_average_forward, black_scholes_call, geometric_asian_call};
use crate::barrier::SteeredBarrier;
use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig};
use crate::numeric::Moments;
use crate::paths::{PathSummary, Stepper, payoff_value};

/// One price estimator and its control.
pub(crate) type PriceMoments = Moments<1, 1>;

/// Quantity whose mean is known in closed form.
#[derive(Debug, Clone, Copy)]
enum Control {
    /// Price of the underlying at expiry.
    Terminal,
    /// Geometric Asian call payoff.
    GeometricCall,
    /// Arithmetic average price.
    ArithmeticAverage,
}

impl Control {
    /// Undiscounted value on one path.
    fn value(self, strike: f64, path: &PathSummary) -> f64 {
        match self {
            Self::Terminal => path.terminal,
            Self::GeometricCall => (path.geometric - strike).max(0.0),
            Self::ArithmeticAverage => path.arithmetic,
        }
    }

    /// Discounted mean.
    fn mean(self, market: &Market, contract: &Contract, steps: u32) -> f64 {
        let (strike, maturity) = (contract.strike, contract.maturity);
        match self {
            Self::Terminal => market.spot,
            Self::GeometricCall => geometric_asian_call(market, strike, maturity, steps),
            Self::ArithmeticAverage => {
                contract.discount(market) * arithmetic_average_forward(market, maturity, steps)
            }
        }
    }
}

/// How draws become a payoff and a control.
#[derive(Debug, Clone, Copy)]
enum Method {
    /// Walk the whole path, then read off the payoff and any control.
    Walk { stepper: Stepper, contract: Contract, discount: f64, control: Option<Control> },
    /// Steer paths toward the barrier and stop at a knock-out.
    Steer(SteeredBarrier),
}

/// Prices one contract from rows of normal draws.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Estimator {
    method: Method,
    /// Part of the price known exactly, to which the average is added.
    known: f64,
    control_mean: Option<f64>,
}

impl Estimator {
    /// Validate the request and choose how to price it.
    pub(crate) fn new(
        market: &Market,
        contract: &Contract,
        config: &SimConfig,
    ) -> Result<Self, EngineError> {
        contract.validate(market)?;
        config.validate()?;
        if !config.variance.control {
            return Ok(Self::walk(market, contract, config, None));
        }
        if config.scheme == Scheme::Euler {
            return Err(EngineError::Unsupported(
                "control variates need the exact scheme, where the control mean is known",
            ));
        }
        Ok(match contract.payoff {
            Payoff::EuropeanCall | Payoff::EuropeanPut => {
                Self::walk(market, contract, config, Some(Control::Terminal))
            }
            Payoff::AsianArithmeticCall => {
                Self::walk(market, contract, config, Some(Control::GeometricCall))
            }
            Payoff::AsianGeometricCall => {
                Self::walk(market, contract, config, Some(Control::ArithmeticAverage))
            }
            Payoff::UpAndOutCall { barrier } => {
                let steered = SteeredBarrier::new(market, contract, barrier, config.steps);
                let european = black_scholes_call(market, contract.strike, contract.maturity);
                Self {
                    method: Method::Steer(steered),
                    known: european,
                    control_mean: steered.controls().then_some(european),
                }
            }
        })
    }

    fn walk(
        market: &Market,
        contract: &Contract,
        config: &SimConfig,
        control: Option<Control>,
    ) -> Self {
        Self {
            method: Method::Walk {
                stepper: Stepper::new(market, contract.maturity, config),
                contract: *contract,
                discount: contract.discount(market),
                control,
            },
            known: 0.0,
            control_mean: control.map(|c| c.mean(market, contract, config.steps)),
        }
    }

    /// Discounted `(payoff less the known part, control)` of one path. `sign` is `-1.0` for the
    /// antithetic mirror. The control is zero when none is in use.
    pub(crate) fn observe(&self, normals: &[f64], sign: f64) -> (f64, f64) {
        match &self.method {
            Method::Walk { stepper, contract, discount, control } => {
                let path = stepper.summarize(normals, sign);
                let control = control.map_or(0.0, |c| c.value(contract.strike, &path));
                (discount * payoff_value(contract, &path), discount * control)
            }
            Method::Steer(barrier) => barrier.observe(normals, sign),
        }
    }

    /// Contribution of one observation to the price, once the run is complete.
    pub(crate) fn contribution(&self, moments: &PriceMoments, (y, x): (f64, f64)) -> f64 {
        let ([[slope]], _) = moments.slopes();
        let adjust = self.control_mean.map_or(0.0, |mean| slope * (x - mean));
        self.known + y - adjust
    }

    /// Price and standard error from the accumulated observations.
    pub(crate) fn summarize(&self, moments: &PriceMoments) -> (f64, f64) {
        let [(mean, std_error)] =
            self.control_mean.map_or_else(|| moments.plain(), |mean| moments.controlled([mean]));
        (self.known + mean, std_error)
    }
}
