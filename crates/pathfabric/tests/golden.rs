//! Pinned results. The browser test pins the same numbers, which ties the
//! native and Wasm builds together.

use pathfabric::{
    Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance, price, reference_price,
};

#[test]
fn native_results_match_pinned_values() -> Result<(), EngineError> {
    let market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
    let payoff = Payoff::UpAndOutCall { barrier: 130.0 };
    let contract = Contract { payoff, strike: 100.0, maturity: 1.0 };
    let config = SimConfig {
        paths: 8_192,
        steps: 50,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control: true },
    };
    let estimate = price(&market, &contract, &config)?;
    let reference = reference_price(&market, &contract, 50)?;
    assert!((estimate.price - 3.786_841_530_0).abs() < 1e-9, "{estimate:?}");
    assert!((estimate.std_error - 0.059_302_153_1).abs() < 1e-9, "{estimate:?}");
    assert!((reference - 3.821_885_756_5).abs() < 1e-9, "{reference}");
    Ok(())
}

#[test]
fn batched_results_match_pinned_values() -> Result<(), EngineError> {
    let market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
    let contract = Contract { payoff: Payoff::AsianArithmeticCall, strike: 100.0, maturity: 1.0 };
    let config = SimConfig {
        paths: 8_192,
        steps: 50,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control: true },
    };
    let estimate = price(&market, &contract, &config)?;
    assert!((estimate.price - 5.858_311_998_7).abs() < 1e-9, "{estimate:?}");
    assert!((estimate.std_error - 0.002_512_175_1).abs() < 1e-9, "{estimate:?}");
    Ok(())
}
