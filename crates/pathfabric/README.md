# pathfabric

Monte Carlo prices and Greeks for exotic options, with error bars that were checked against known
prices.

```rust
use pathfabric::{Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance, price};

fn main() -> Result<(), EngineError> {
    let market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
    let contract = Contract { payoff: Payoff::AsianArithmeticCall, strike: 100.0, maturity: 1.0 };
    let config = SimConfig {
        paths: 65_536,
        steps: 50,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control: true },
    };
    let estimate = price(&market, &contract, &config)?;
    println!("{:.4} +/- {:.4}", estimate.price, estimate.std_error);
    Ok(())
}
```

- **Payoffs:** European call and put, arithmetic and geometric Asian calls, up-and-out call.
- **Greeks:** delta, gamma and vega, each with a standard error.
- **Reference prices:** closed forms or quadrature for every payoff, with no sampling noise.
- **Reproducible:** one seed gives the same digits at any number of threads.
- **No unsafe code.** The `parallel` feature uses every core, and is on by default.

Averages and barriers are observed at the time steps only. The market has one asset, a constant rate and
volatility, and no dividends.

The [project page](https://github.com/MatthewK84/PathFabric) has benchmarks, the method and its limits, a
[live demo](https://matthewk84.github.io/PathFabric/) and an FPGA version. This is research software, not
investment advice.
