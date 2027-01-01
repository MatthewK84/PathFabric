//! Shared fixtures.

use mc_conformal::{Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance};

pub type TestResult = Result<(), EngineError>;

pub const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };

pub fn contract(payoff: Payoff) -> Contract {
    Contract { payoff, strike: 100.0, maturity: 1.0 }
}

pub fn config(paths: u32, steps: u32, antithetic: bool, control: bool) -> SimConfig {
    SimConfig {
        paths,
        steps,
        seed: 20_261_231,
        scheme: Scheme::Exact,
        variance: Variance { antithetic, control },
    }
}

pub const PAYOFFS: [Payoff; 5] = [
    Payoff::EuropeanCall,
    Payoff::EuropeanPut,
    Payoff::AsianArithmeticCall,
    Payoff::AsianGeometricCall,
    Payoff::UpAndOutCall { barrier: 130.0 },
];
