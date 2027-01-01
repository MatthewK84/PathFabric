//! What one path contributes to a price.
//!
//! An estimator turns a row of normal draws into a discounted payoff and, when
//! variance reduction asks for one, a control whose mean is known exactly. The
//! engine averages these pairs without knowing which payoff produced them.

use crate::analytic::{arithmetic_average_forward, black_scholes_call, geometric_asian_call};
use crate::barrier::SteeredBarrier;
use crate::batch::{BatchStepper, Generators, WIDTH, Walked};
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
    Walk {
        stepper: Stepper,
        contract: Contract,
        discount: f64,
        control: Option<Control>,
        /// The same walk in batches, where that applies.
        batch: Option<BatchStepper>,
    },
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

/// Discounted payoff and control of one path.
fn pair(
    contract: &Contract,
    discount: f64,
    control: Option<Control>,
    path: &PathSummary,
) -> (f64, f64) {
    let control = control.map_or(0.0, |c| c.value(contract.strike, path));
    (discount * payoff_value(contract, path), discount * control)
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
        let stepper = Stepper::new(market, contract.maturity, config);
        // A barrier needs the highest price on each path, which batches do not
        // track.
        let batched = config.scheme == Scheme::Exact
            && !matches!(contract.payoff, Payoff::UpAndOutCall { .. });
        let batch = if batched { BatchStepper::new(&stepper, config.steps) } else { None };
        Self {
            method: Method::Walk {
                stepper,
                contract: *contract,
                discount: contract.discount(market),
                control,
                batch,
            },
            known: 0.0,
            control_mean: control.map(|c| c.mean(market, contract, config.steps)),
        }
    }

    /// The same estimator, walking one path at a time in 64-bit arithmetic.
    pub(crate) fn unbatched(mut self) -> Self {
        if let Method::Walk { batch, .. } = &mut self.method {
            *batch = None;
        }
        self
    }

    /// Whether [`Self::observe_batch`] applies.
    pub(crate) fn batched(&self) -> bool {
        matches!(&self.method, Method::Walk { batch: Some(_), .. })
    }

    /// Observations of a whole batch, as [`Self::observe`] returns them for one
    /// path. With `antithetic`, each averages a path and its mirror image.
    pub(crate) fn observe_batch(
        &self,
        generators: &mut Generators,
        antithetic: bool,
    ) -> [(f64, f64); WIDTH] {
        let mut out = [(0.0, 0.0); WIDTH];
        let Method::Walk { stepper, contract, discount, control, batch: Some(batch) } =
            &self.method
        else {
            return out;
        };
        let (plain, mirrored) = batch.walk(generators, antithetic);
        let observe = |walked: &Walked, path: usize| {
            let price = |relative: f32| stepper.spot * f64::from(relative);
            let summary = PathSummary {
                terminal: price(walked.terminal[path]),
                arithmetic: price(walked.arithmetic[path]),
                geometric: price(walked.geometric[path]),
                maximum: f64::NAN,
            };
            pair(contract, *discount, *control, &summary)
        };
        for (path, slot) in out.iter_mut().enumerate() {
            *slot = observe(&plain, path);
            if let Some(mirrored) = &mirrored {
                let (y, x) = observe(mirrored, path);
                *slot = (f64::midpoint(slot.0, y), f64::midpoint(slot.1, x));
            }
        }
        out
    }

    /// Discounted `(payoff less the known part, control)` of one path. `sign` is `-1.0` for the
    /// antithetic mirror. The control is zero when none is in use.
    pub(crate) fn observe(&self, normals: &[f64], sign: f64) -> (f64, f64) {
        match &self.method {
            Method::Walk { stepper, contract, discount, control, .. } => {
                pair(contract, *discount, *control, &stepper.summarize(normals, sign))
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
