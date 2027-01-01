//! What one path contributes to a price.
//!
//! An estimator turns a row of normal draws into a discounted payoff and, when
//! variance reduction asks for one, a control whose mean is known exactly. The
//! engine averages these pairs without knowing which payoff produced them.

use crate::analytic::{arithmetic_average_forward, black_scholes_call, geometric_asian_call};
use crate::error::EngineError;
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig};
use crate::paths::{PathSummary, Stepper, payoff_value};

/// Quantity whose mean is known in closed form.
#[derive(Debug, Clone, Copy)]
enum Control {
    /// Price of the underlying at expiry.
    Terminal,
    /// European call payoff.
    EuropeanCall,
    /// Geometric Asian call payoff.
    GeometricCall,
    /// Arithmetic average price.
    ArithmeticAverage,
}

impl Control {
    /// The control most closely tied to each payoff.
    fn for_payoff(payoff: Payoff) -> Self {
        match payoff {
            Payoff::EuropeanCall | Payoff::EuropeanPut => Self::Terminal,
            Payoff::AsianArithmeticCall => Self::GeometricCall,
            Payoff::AsianGeometricCall => Self::ArithmeticAverage,
            Payoff::UpAndOutCall { .. } => Self::EuropeanCall,
        }
    }

    /// Undiscounted value on one path.
    fn value(self, strike: f64, path: &PathSummary) -> f64 {
        match self {
            Self::Terminal => path.terminal,
            Self::EuropeanCall => (path.terminal - strike).max(0.0),
            Self::GeometricCall => (path.geometric - strike).max(0.0),
            Self::ArithmeticAverage => path.arithmetic,
        }
    }

    /// Discounted mean.
    fn mean(self, market: &Market, contract: &Contract, steps: u32) -> f64 {
        let (strike, maturity) = (contract.strike, contract.maturity);
        match self {
            Self::Terminal => market.spot,
            Self::EuropeanCall => black_scholes_call(market, strike, maturity),
            Self::GeometricCall => geometric_asian_call(market, strike, maturity, steps),
            Self::ArithmeticAverage => {
                contract.discount(market) * arithmetic_average_forward(market, maturity, steps)
            }
        }
    }
}

/// Prices one contract from rows of normal draws.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Estimator {
    stepper: Stepper,
    contract: Contract,
    discount: f64,
    control: Option<Control>,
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
        if config.variance.control && config.scheme == Scheme::Euler {
            return Err(EngineError::Unsupported(
                "control variates need the exact scheme, where the control mean is known",
            ));
        }
        let control = config.variance.control.then(|| Control::for_payoff(contract.payoff));
        Ok(Self {
            stepper: Stepper::new(market, contract.maturity, config),
            contract: *contract,
            discount: contract.discount(market),
            control,
            control_mean: control.map(|c| c.mean(market, contract, config.steps)),
        })
    }

    /// Discounted `(payoff, control)` of one path. `sign` is `-1.0` for the
    /// antithetic mirror. The control is zero when none is in use.
    pub(crate) fn observe(&self, normals: &[f64], sign: f64) -> (f64, f64) {
        let path = self.stepper.summarize(normals, sign);
        let control = self.control.map_or(0.0, |c| c.value(self.contract.strike, &path));
        (self.discount * payoff_value(&self.contract, &path), self.discount * control)
    }

    /// Known mean of the control, when one is in use.
    pub(crate) fn control_mean(&self) -> Option<f64> {
        self.control_mean
    }
}
