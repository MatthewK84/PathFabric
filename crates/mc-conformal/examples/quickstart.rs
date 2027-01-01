//! The example from the README.

use mc_conformal::conformal::outcome_interval;
use mc_conformal::{
    Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance, outcomes, price,
};

fn main() -> Result<(), EngineError> {
    let market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
    let payoff = Payoff::UpAndOutCall { barrier: 130.0 };
    let contract = Contract { payoff, strike: 100.0, maturity: 1.0 };
    let config = SimConfig {
        paths: 65_536,
        steps: 50,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: true, control: true },
    };

    let estimate = price(&market, &contract, &config)?;
    println!("price {:.4} +/- {:.4}", estimate.price, estimate.std_error);

    let sample = outcomes(&market, &contract, &config)?;
    let band = outcome_interval(&sample.terminal, 0.9)?;
    println!("90% of terminal prices: {:.1} to {:.1}", band.lower, band.upper);
    Ok(())
}
