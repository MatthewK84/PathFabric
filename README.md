# Conformal Monte Carlo options

Price path-dependent options by Monte Carlo in Rust, and attach intervals whose coverage is measured, not assumed.
The same core runs in the browser as WebAssembly.

![Demo](docs/demo.png)

- **Payoffs:** European call and put, arithmetic and geometric Asian calls, up-and-out call.
- **Variance reduction:** antithetic pairs and control variates.
- **Greeks:** delta, gamma and vega, each with a standard error.
- **Intervals:** split conformal for prices and outcomes, and a recency-weighted version for drifting data.
- **Reproducible:** one seed gives the same result at any thread count.

## Results

Each setting was calibrated on 999 random contracts, then tested on 2,000 contracts it never saw. The target is 90%.

| Setting | Paths | Conformal coverage | Normal coverage | Conformal width / normal width |
|---|---|---|---|---|
| Barrier with control variate | 128 | 89.3% | 64.2% | 2.95 |
| Barrier with control variate | 512 | 89.4% | 72.2% | 1.29 |
| Barrier with control variate | 2,048 | 90.1% | 78.7% | 1.05 |
| Barrier with control variate | 8,192 | 91.0% | 80.9% | 1.04 |
| All other settings | 128 | 90.0% | 82.8% | 1.22 |
| All other settings | 512 | 89.7% | 87.7% | 1.02 |
| All other settings | 2,048 | 90.0% | 89.7% | 0.98 |
| All other settings | 8,192 | 90.1% | 89.8% | 0.98 |

Two conclusions follow:

1. Conformal intervals hold their target in all 80 settings. The range is 87.7% to 91.8%, within two standard errors of 90%.
2. The normal interval is adequate for most payoffs by about 2,000 paths. Conformal helps at low path counts, and for barrier options with a control variate.

[docs/coverage.md](docs/coverage.md) lists every setting.

### Speed

Arithmetic Asian call, 20,000 paths of 50 steps, plain Monte Carlo, on a 2.1 GHz Xeon with two cores:

| Implementation | Time | Speedup |
|---|---|---|
| Pure Python 3.13 | 257.6 ms | 1x |
| Rust, 1 thread | 12.3 ms | 21x |
| Rust, 2 threads | 6.1 ms | 42x |

## Use the library

The crate is not on crates.io. Add it from the repository:

```toml
[dependencies]
mc-conformal = { git = "https://github.com/MatthewK84/mc-conformal-options" }
```

```rust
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
```

## Build and test

You need Rust 1.97 or later. The demo also needs Node 22, the `wasm32-unknown-unknown` target and the `wasm-bindgen` version in `Cargo.lock`.

```sh
cargo test --workspace --release
cargo bench
python3 reference/baseline.py

rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.132
cd web
npm ci
npm run wasm
npm run dev
```

Rebuild the calibration tables and coverage report after any change to the engine. This takes about six minutes on two cores.

```sh
cargo run --release --bin calibrate -- web/src/calibration.json docs/coverage.json docs/coverage.md
```

## Deploy the demo

1. Push the repository to GitHub.
2. Open Settings, then Pages. Set the source to GitHub Actions.
3. Push to `main`. The Pages workflow runs every check, then deploys.

## How it works

![Architecture](docs/architecture.png)

### Model

The price follows geometric Brownian motion, `dS = r S dt + sigma S dW`. The exact scheme samples its lognormal transition without bias. An Euler scheme is included to show discretization error.

### Variance reduction

Antithetic sampling averages each path with its mirror image and treats the pair as one observation. Control variates regress the payoff on a quantity with a known mean:

| Payoff | Control |
|---|---|
| European call and put | Discounted terminal price |
| Arithmetic Asian | Geometric Asian payoff |
| Geometric Asian | Arithmetic average price |
| Up-and-out call | European call payoff |

### Greeks

Pathwise derivatives work where the payoff is continuous, so they give delta and vega for European and Asian options. They fail in two places:

- **Gamma:** the payoff slope jumps at the strike. The engine applies a likelihood ratio to the pathwise delta instead.
- **Barriers:** the payoff itself jumps. Pathwise delta gave 0.38 in a test where the true value is 0.06. All barrier Greeks use likelihood ratios.

### Reference prices

Calibration needs true prices. European and geometric Asian options have closed forms. The other two use deterministic quadrature, with no sampling noise:

- **Arithmetic Asian:** the Carverhill-Clewlow convolution.
- **Up-and-out:** backward induction over monitoring dates. An independent quadrature agrees to 1.5e-6.

### Conformal intervals

Split conformal scores a calibration set, then takes the `ceil((n + 1) * level)`-th smallest score as the threshold. Coverage holds at any sample size if old and new scores are exchangeable.

**Price intervals.** Repeating one simulation and calibrating on the repeats predicts the next run, not the true price. This project calibrates across contracts instead:

1. Draw random contracts and compute each true price.
2. Score each one: `|estimate - truth| / (standard error + floor)`.
3. Use the score quantile in place of the normal quantile.

**Outcome intervals.** For terminal prices, payoffs and Value at Risk, the simulated outcomes are the calibration set.

**Drifting data.** Recency weights discount old scores. After volatility doubles, they restore coverage much faster than equal weights.

## Limitations

- **Coverage is an average.** It holds over contracts drawn from the calibration box, not for each contract.
- **The box is finite.** Strikes run from 80% to 150% of spot, volatility 10% to 50%, rates 0% to 8%, and maturities 0.1 to 2 years. Barriers sit 5% to 80% above the larger of spot and strike.
- **Nearly worthless contracts are excluded.** The population holds contracts worth at least 0.01% of spot. Including the rest flatters conformal, because the normal interval collapses to zero width on them.
- **Conformal does not fix a wrong model.** A 90% interval calibrated at 20% volatility covers 73% of outcomes at 30%, and 58% at 40%.
- **Recency weights carry no exact guarantee.** Their recovery is measured here, not proven.
- **Expected shortfall has no coverage claim.** It is a tail average, and conformal coverage concerns single outcomes.
- **Barrier Greeks are noisy.** Likelihood ratios are unbiased but have high variance, most of all for gamma. Read the standard errors.
- **Monitoring is discrete.** Asian averages and barriers use path steps only.
- **The market is simple.** One asset, constant rate and volatility, no dividends.

## Design decisions

| Decision | Reason |
|---|---|
| Precomputed calibration tables | References for 999 contracts are too slow to compute per click |
| One Web Worker, no Wasm threads | Threads need response headers that GitHub Pages cannot set |
| Plain sampling for outcome intervals | Antithetic pairs are dependent, which breaks exchangeability |
| No Sobol sequences | Their points are not exchangeable either |
| uPlot for charts | The whole site is under 90 KB compressed, plus a 10 KB worker script |

## References

- Barber, Candes, Ramdas and Tibshirani (2023), *Conformal prediction beyond exchangeability*.
- Broadie, Glasserman and Kou (1997), *A continuity correction for discrete barrier options*.
- Carverhill and Clewlow (1990), *Flexible convolution*.
- Glasserman (2003), *Monte Carlo Methods in Financial Engineering*.

## License

MIT or Apache 2.0, at your option. This is research software, not investment advice.
