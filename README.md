# Conformal Monte Carlo options

[![Checks and deploy](https://github.com/MatthewK84/mc-conformal-options/actions/workflows/pages.yml/badge.svg)](https://github.com/MatthewK84/mc-conformal-options/actions/workflows/pages.yml)

**[Open the live demo](https://matthewk84.github.io/mc-conformal-options/)**. It runs in your browser, with no server.

A Monte Carlo price comes with an error bar. At 128 paths, the standard 90% error bar covered the true price only about 83% of the time.
This project recalibrates it with conformal prediction, then measures the result on contracts it has never seen.

[![Demo: a price estimate narrowing as paths are added, with conformal and normal intervals](docs/demo.png)](https://matthewk84.github.io/mc-conformal-options/)

## What it found

1. **The obvious approach targets the wrong number.** Calibrating on repeated simulations predicts the next simulation, not the true price. Calibrating across contracts with known prices fixes that.
2. **Average coverage then lands on target.** Across 80 settings, it ranges from 87.7% to 91.8% against a target of 90%.
3. **The standard interval is often good enough.** For most payoffs it catches up by about 2,000 paths.
4. **A better estimator can beat a better interval.** For barrier options, the largest gain came from steering paths toward the barrier. Recalibrating the error bar had only masked the problem.

## Results

### Average coverage

Each setting was calibrated on 999 random contracts, then tested on 2,000 new ones. The target is 90%.

| Setting | Paths | Conformal coverage | Normal coverage | Conformal width / normal width |
|---|---|---|---|---|
| Barrier with control variate | 128 | 90.5% | 87.6% | 0.99 |
| Barrier with control variate | 512 | 90.2% | 88.7% | 0.93 |
| Barrier with control variate | 2,048 | 90.5% | 89.2% | 0.93 |
| Barrier with control variate | 8,192 | 89.8% | 89.5% | 0.88 |
| All other settings | 128 | 90.0% | 82.8% | 1.22 |
| All other settings | 512 | 89.7% | 87.7% | 1.02 |
| All other settings | 2,048 | 90.0% | 89.7% | 0.98 |
| All other settings | 8,192 | 90.1% | 89.8% | 0.98 |

[docs/coverage.md](docs/coverage.md) lists every setting.

### What steering fixed

A far barrier is rarely hit. Plain runs often saw no knock-out, reported almost no error, and missed the true price. The engine now steers paths toward the barrier and reweights them.

This table compares both versions on 6,000 new contracts at 512 paths. Distance runs from the larger of spot and strike to the barrier, in standard deviations of the log price at expiry.

| Barrier distance | Contracts | Normal coverage, before | Normal coverage, after | Conformal coverage, before | Conformal coverage, after |
|---|---|---|---|---|---|
| Under 1 | 2,463 | 88.7% | 89.8% | 95.8% | 88.8% |
| 1 to 2 | 2,058 | 82.3% | 90.5% | 91.0% | 90.4% |
| Over 2 | 1,479 | 30.8% | 87.6% | 79.9% | 96.9% |

Conformal intervals are now too wide for far barriers. [Issue 3](https://github.com/MatthewK84/mc-conformal-options/issues/3) covers calibrating each group separately.

### Speed

An arithmetic Asian call with 50 observation dates, on one thread. The last column combines speed with accuracy: it scales each run time to a fixed standard error of 0.001.

| Implementation | Control variate | 20,000 paths | Standard error | Time to reach a 0.001 standard error |
|---|---|---|---|---|
| Pure Python | No | 275 ms | 0.0576 | 912 s |
| QuantLib | No | 191 ms | 0.0575 | 631 s |
| QuantLib | Yes | 192 ms | 0.0025 | 1,199 ms |
| NumPy, vectorized | No | 15.9 ms | 0.0574 | 52 s |
| NumPy, vectorized | Yes | 16.6 ms | 0.0016 | 42 ms |
| **This engine** | No | 12.7 ms | 0.0577 | 42 s |
| **This engine** | Yes | 12.7 ms | 0.0016 | 31 ms |

- **The control variate matters most.** It cuts the time to a fixed error by more than 1,000 times in this engine.
- **The lead over NumPy is small, at about 1.3 times.** [Issue 8](https://github.com/MatthewK84/mc-conformal-options/issues/8) covers vectorizing the engine.
- **QuantLib solves a more general problem.** It supports arbitrary rate and volatility curves, which costs time. Its control variate also uses a fixed coefficient, where the other two fit one.

Measured on an Intel Xeon at 2.10 GHz as the median of 41 runs. Versions: Python 3.13.18, NumPy 2.5.3, QuantLib 1.44.1 and Rust 1.100.1. Reproduce the table with:

```sh
pip install -r reference/requirements.txt
python3 reference/benchmark.py
```

## Features

- **Payoffs:** European call and put, arithmetic and geometric Asian calls, up-and-out call.
- **Variance reduction:** antithetic pairs and control variates.
- **Greeks:** delta, gamma and vega, each with a standard error.
- **Intervals:** split conformal for prices and outcomes, and a recency-weighted version for drifting data.
- **Reproducible:** one seed gives the same result at any thread count.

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

rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.132
cd web
npm ci
npm run wasm
npm run dev
```

Rebuild the calibration tables and coverage report after any change to the engine. This takes about six minutes on two cores. The tests fail if the committed tables no longer match the engine.

```sh
cargo run --release --bin calibrate -- web/src/calibration.json docs/coverage.json docs/coverage.md
```

## Deploy your own copy

1. Fork the repository.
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
| Up-and-out call | European value when the path stops |

Up-and-out calls with a control variate also change how paths are drawn:

1. Shift every draw so that the median path ends at the barrier, and reweight to stay unbiased.
2. Stop at the first knock-out, and use the exact European price there.
3. Estimate only the value lost to knock-outs, and subtract it from the exact European price.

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
- **Coverage differs by contract type.** Far barriers are covered too often. See [what steering fixed](#what-steering-fixed).
- **Very small runs have a blind spot.** If no path finishes in the money, an interval can still miss.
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
