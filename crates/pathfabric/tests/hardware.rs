//! The fixed-point model prices correctly, and rejects what it cannot hold.

use pathfabric::hardware::{Design, Plan, Widths};
use pathfabric::{Contract, EngineError, Market, Payoff, reference_price};

const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };

fn asian(strike: f64) -> Contract {
    Contract { payoff: Payoff::AsianArithmeticCall, strike, maturity: 1.0 }
}

#[test]
fn hardware_prices_match_the_reference() -> Result<(), EngineError> {
    let design = Design::new(Widths::BUILT)?;
    for (strike, vol, steps) in [(100.0, 0.2, 50), (130.0, 0.4, 12), (80.0, 0.1, 252)] {
        let market = Market { vol, ..MARKET };
        let plan = Plan::new(&market, &asian(strike), steps, Widths::BUILT)?;
        let sums = design.run_lanes(&plan.job, 64, 4_096, 3)?;
        let got = plan.price(&sums);
        let truth = reference_price(&market, &asian(strike), steps)?;
        let gap = (got.price - truth) / got.std_error;
        assert!(gap.abs() < 3.5 && got.std_error < 0.01, "{strike} {vol} {steps}: {got:?} {truth}");
    }
    Ok(())
}

#[test]
fn hardware_rejects_what_it_cannot_hold() -> Result<(), EngineError> {
    let plan = |market: &Market, contract: &Contract, steps| {
        Plan::new(market, contract, steps, Widths::BUILT).is_err()
    };
    assert!(plan(&MARKET, &asian(100.0), 257));
    assert!(plan(&MARKET, &asian(20_000.0), 50));
    assert!(plan(&Market { vol: 2.0, ..MARKET }, &asian(100.0), 50));
    let european = Contract { payoff: Payoff::EuropeanCall, ..asian(100.0) };
    assert!(plan(&MARKET, &european, 50));
    assert!(Design::new(Widths { price: 30, ..Widths::BUILT }).is_err());
    let job = Plan::new(&MARKET, &asian(100.0), 50, Widths::BUILT)?.job;
    assert!(Design::new(Widths::BUILT)?.run_lanes(&job, 1, 0, 1).is_err());
    Ok(())
}
