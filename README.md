# Conformal Monte Carlo options

[![Checks and deploy](https://github.com/MatthewK84/mc-conformal-options/actions/workflows/pages.yml/badge.svg)](https://github.com/MatthewK84/mc-conformal-options/actions/workflows/pages.yml)

**[Open the live demo](https://matthewk84.github.io/mc-conformal-options/)**. It runs in your browser, with no server.

A Monte Carlo price comes with an error bar. At 128 paths, the standard 90% error bar covered the true price only about 83% of the time.
This project recalibrates it with conformal prediction, then measures the result on contracts it has never seen.

[![Demo: a price estimate narrowing as paths are added, with conformal and normal intervals](docs/demo.png)](https://matthewk84.github.io/mc-conformal-options/)

## What it found

1. **The obvious approach targets the wrong number.** Calibrating on repeated simulations predicts the next simulation, not the true price. Calibrating across contracts with known prices fixes that.
2. **Coverage then lands on target for every kind of contract.** Each payoff is calibrated in three groups, by how unlikely its payoff is. Across 240 settings, coverage ranges from 87% to 94% against a target of 90%.
3. **Simpler fixes work once runs are larger.** A skewness correction nearly matches conformal from 512 paths, with no calibration.
4. **The standard interval is often good enough.** It fails mainly for unlikely payoffs at low path counts, where coverage falls as low as 63%. By about 2,000 paths, it averages 89%.
5. **A better estimator can beat a better interval.** For barrier options, the largest gain came from steering paths toward the barrier. Recalibrating the error bar had only masked the problem.
6. **Barrier Greeks need recalibration most.** At 128 paths, standard 90% intervals hold the true Greek 64% of the time on average. Conformal intervals hold it 90% of the time.
7. **On real prices, tracking volatility matters more than conformal.** Scaling past losses by fast volatility improved the score in 19 of 20 comparisons. Conformal then brought 99% breach rates slightly closer to target, without improving the score.

## Results

### Coverage by kind of contract

![Coverage of conformal and standard intervals for each payoff and contract group](docs/coverage.png)

Each group was calibrated on 499 random contracts. Each payoff was then tested on 6,000 new ones. This table covers all 80 payoff, method and path settings, and their 240 groups.

| Paths | Conformal, average | Conformal, worst group | Normal, average | Normal, worst group | Conformal width / normal width |
|---|---|---|---|---|---|
| 128 | 89.8% | 87.0% | 83.3% | 62.9% | 1.19 |
| 512 | 89.8% | 87.0% | 87.6% | 80.0% | 1.02 |
| 2,048 | 89.9% | 86.9% | 89.4% | 86.1% | 0.98 |
| 8,192 | 90.1% | 87.1% | 89.6% | 86.4% | 0.98 |

Every group is within three standard errors of 90%. Groups describe the event that decides the price:

- **Up-and-out calls:** barrier under 1, 1 to 2, or over 2 standard deviations away.
- **Other payoffs:** strike in the money, up to 1 standard deviation out, or further out.

**Other splits still miss.** Calibrating on one feature does not guarantee coverage on another. The worst case found is expensive barrier options, worth over 10% of spot. With a control variate and 8,192 paths, conformal covers 79% of them and the normal interval covers 88%.

[docs/coverage.md](docs/coverage.md) lists every group. `docs/coverage.json` adds splits by price, strike distance, maturity and barrier distance.

### Conformal against simpler fixes

Conformal needs a table computed in advance. These methods do not. All five saw the same 1,500 contracts per payoff, under four variance-reduction settings.

Coverage for **unlikely payoffs**, the hardest group, against a target of 90%:

| Method | 128 paths | 512 paths | 2,048 paths | Time per interval at 2,048 paths |
|---|---|---|---|---|
| Normal | 76.3% | 84.4% | 88.5% | 3 µs |
| Student t | 76.5% | 84.5% | 88.5% | 3 µs |
| Skewness-corrected | 81.3% | 87.9% | 90.1% | 5 µs |
| Bootstrap t | 83.2% | 88.7% | 90.3% | 7,000 µs |
| **Conformal** | **91.0%** | **90.7%** | **89.9%** | under 1 µs |

- **Conformal wins at 128 paths.** Nothing else reaches the target for unlikely payoffs. Its intervals are also 1.8 times as wide as the normal ones there.
- **The skewness correction nearly ties from 512 paths.** It needs no table, so it is the better default when contracts fall outside the calibrated range.
- **Everything ties by about 2,000 paths.** The normal interval is then good enough for most uses.
- **Student t does not help.** The problem is skewness, not an uncertain variance.
- **The bootstrap is slow for what it adds.** It also gives no finite interval for 5% of unlikely payoffs at 128 paths.

The hardest case for the simpler methods is an arithmetic Asian call with a control variate. At 128 paths, they cover 65% to 70% of unlikely payoffs, and conformal covers 92%. [docs/intervals.md](docs/intervals.md) has the full comparison.

### What steering fixed

A far barrier is rarely hit. Plain runs often saw no knock-out, reported almost no error, and missed the true price. The engine now steers paths toward the barrier and reweights them.

This table shows normal coverage on 6,000 new contracts at 512 paths. Distance runs from the larger of spot and strike to the barrier, in standard deviations of the log price at expiry.

| Barrier distance | Contracts | Before | After |
|---|---|---|---|
| Under 1 | 2,463 | 88.7% | 89.8% |
| 1 to 2 | 2,058 | 82.3% | 90.5% |
| Over 2 | 1,479 | 30.8% | 87.6% |

### Barrier Greeks

Greeks for barrier options used to be lost in noise. At the demo's settings, the error on gamma was as large as gamma itself. Surviving paths and Stein controls fix that:

| Greek | True value | Error before | Error now | Gain at equal run time |
|---|---|---|---|---|
| Delta | 0.0591 | 0.0260 | 0.0016 | 9x |
| Gamma | -0.0127 | 0.0130 | 0.0003 | 23x |
| Vega | -25.70 | 3.66 | 0.35 | 6x |

These figures use 8,192 paths and a barrier 30% above spot. Across five test contracts, gains at equal run time ranged from 3x to 37x. The smallest was for delta when the barrier is very close. [How it works](#greeks) explains the method.

### Coverage for Greeks

Each Greek has its own tables, calibrated the same way as prices and tested on 3,000 new contracts per payoff. All 360 groups are within three standard errors of 90%.

Coverage averaged over groups, with the worst group in brackets:

| Paths | Barrier Greeks, conformal | Barrier Greeks, normal | Other Greeks, conformal | Other Greeks, normal |
|---|---|---|---|---|
| 128 | 89.8% (87.8%) | 63.7% (45.2%) | 90.7% (86.4%) | 86.9% (77.7%) |
| 512 | 90.1% (87.3%) | 77.8% (63.6%) | 90.5% (87.5%) | 89.1% (85.8%) |
| 2,048 | 90.0% (88.1%) | 86.2% (78.9%) | 90.5% (87.2%) | 89.8% (88.0%) |
| 8,192 | 90.4% (88.1%) | 88.7% (86.2%) | 90.5% (86.7%) | 90.5% (87.4%) |

- **Conformal matters most for barriers.** It still helps there at 2,048 paths. For other payoffs, the normal interval is good enough from 512.
- **Correct can still mean too wide to use.** With a far barrier, a short run sees almost no variation and reports almost no error. Honest 90% intervals are then up to 671 times as wide as the normal ones at 128 paths. That falls to 4.7 times at 512 and 1.6 times at 2,048. Unlikely Asian payoffs have the same problem, but only at 128 paths.

### Value at Risk on real prices

Everything above uses simulated data. This backtest sets a one-day loss limit for each trading day from 2008 to 2026, for the euro and for Brent crude oil. All settings were fixed before any results were seen.

Each method reads past losses in one of two ways:

- **Raw:** the last 500 losses as they are.
- **Filtered:** each loss is divided by the volatility known that morning. The limit is then multiplied by today's volatility. Filtered historical simulation dates from the 1990s and is the rival to beat.

![Breaches of each loss limit compared with the expected number, by method and period](docs/backtest.png)

**Does conformal add anything to filtered historical simulation?** Barely. [Issue 19](https://github.com/MatthewK84/mc-conformal-options/issues/19) set the rule before any results existed, and the rule says yes:

- **Two conformal methods pass every 99% breach test in both markets.** Filtered historical simulation fails one of its six, with p = 0.048. One breach fewer and it would have passed.
- **No conformal method scores better.** After adjusting for 12 comparisons, four are significantly worse and none is better.
- **The gain is a small rank correction.** A 99% limit read from 500 past losses is breached 1.2% of the time even in a steady market. Conformal uses the next larger loss, which makes it 1.0%.
- **Other settings can flip the answer.** With slower volatility or a 750-day window, filtered historical simulation passes too.

Each cell shows breaches from 2008 to 2026, then the score. Breaches should be close to the expected number. Lower scores are better.

| Method | Euro, 95% | Euro, 99% | Brent, 95% | Brent, 99% |
|---|---|---|---|---|
| *Expected breaches* | *243* | *49* | *240* | *48* |
| Historical simulation, raw | 262, 6.34 | 60, 1.91 | 281, 30.71 | 86, 11.22 |
| Adaptive conformal, raw | 241, 6.22 | 45, 8.78 | 245, 29.59 | 49, 14.24 |
| Normal, filtered | 255, **5.95** | 91, 1.79 | 277, **27.07** | 84, 8.68 |
| Historical simulation, filtered | 264, 5.99 | 63, **1.76** | 243, 27.30 | 55, **8.55** |
| Conformal, filtered | 252, 6.01 | 55, 1.78 | 234, 27.38 | 49, 8.64 |
| Recency-weighted conformal, filtered | 215, 6.07 | 20, 2.31 | 212, 27.81 | 23, 10.40 |
| Adaptive conformal, filtered | 245, 6.05 | 48, 4.59 | 237, 27.62 | 49, 10.96 |

- **Filtering matters most in a crisis.** In 2008, the euro breached its 95% historical simulation limit 41 times raw and 18 times filtered. About 13 were expected.
- **The normal shape fails in the tail.** Even with filtering, its 99% limits were breached 75% to 87% more often than they should be.
- **Adaptive conformal is accurate but costly.** On about 3% of days at 99%, even the filtered version could not name a limit short of the whole position.
- **Recency weights are too cautious at 99%.** They leave about 113 effective days, so the limit sits near the worst recent loss.

[docs/backtest.md](docs/backtest.md) has every test for all ten methods, with 2008 and 2020 shown separately.

**This is not a new method.** Filtered conformal is filtered historical simulation with one rank added. Hull and White (1998) and Barone-Adesi, Giannopoulos and Vosper (1999) scaled past losses by volatility. Boudoukh, Richardson and Whitelaw (1998) weighted recent losses more. Al-Mashumah and Dani (2026) published conformal intervals on volatility-scaled returns with the same decay and window. Aich, Aich and Jain (2025) also found that volatility models usually score better than conformal, and Schmitt (2026) calibrated several risk models with conformal methods.

Sources: European Central Bank (ECB), euro foreign exchange reference rates. U.S. Energy Information Administration, Crude Oil Prices: Brent - Europe [DCOILBRENTEU], retrieved from FRED, Federal Reserve Bank of St. Louis, January 1, 2027, with underlying prices from Refinitiv, an LSEG business. [data/README.md](data/README.md) lists the terms, changes and download steps.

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
- **Greeks:** delta, gamma and vega, each with a standard error and a conformal interval.
- **Intervals:** split conformal for prices, Greeks and outcomes, a recency-weighted version for drifting data, and skewness, Student t and bootstrap corrections that need no calibration.
- **Value at Risk backtest:** ten methods on any CSV of daily prices, with Kupiec, Christoffersen and Diebold-Mariano tests.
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

Rebuild the calibration tables and coverage report after any change to the engine. This takes about 20 minutes on two cores. The tests fail if the committed tables no longer match the engine.

```sh
cargo run --release --bin calibrate -- web/src/calibration.json docs/coverage.json docs/coverage.md
pip install -r reference/requirements-dev.txt
python3 reference/plot_coverage.py
cargo run --release --bin compare -- docs/intervals.json docs/intervals.md
```

[data/README.md](data/README.md) explains how to rerun the Value at Risk backtest.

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
- **Barriers:** the payoff itself jumps. Pathwise delta gave 0.38 in a test where the true value is 0.06.

Barrier Greeks therefore use a different simulation, in three steps:

1. **Survive every step.** Each step is drawn given that it stays below the barrier, and the path carries the probability of doing so. The last step is integrated exactly. The result is smooth, so it can be differentiated.
2. **Differentiate once.** Each number carries its own derivatives through the calculation, so delta, gamma and vega come from one pass.
3. **Cancel the noise.** Stein's identity gives terms with a known mean of zero that move closely with the Greeks. Regressing on four of them removes most of the remaining error.

### Reference prices

Calibration needs true prices. European and geometric Asian options have closed forms. The other two use deterministic quadrature, with no sampling noise:

- **Arithmetic Asian:** the Carverhill-Clewlow convolution.
- **Up-and-out:** backward induction over monitoring dates. An independent quadrature agrees to 1.5e-6.

The same quadrature gives reference Greeks. Delta and gamma come from one pass, and vega from a small change in volatility. For European calls, delta and gamma match Black-Scholes to within 1e-5, and vega to within 1e-5 of its size.

### Conformal intervals

Split conformal scores a calibration set, then takes the `ceil((n + 1) * level)`-th smallest score as the threshold. Coverage holds at any sample size if old and new scores are exchangeable.

**Price intervals.** Repeating one simulation and calibrating on the repeats predicts the next run, not the true price. This project calibrates across contracts instead:

1. Draw random contracts, compute each true price and sort them into three groups.
2. Score each one: `|estimate - truth| / (standard error + floor)`.
3. Use the score quantile of the contract's own group in place of the normal quantile.

Greek intervals repeat these steps for delta, gamma and vega separately.

**Outcome intervals.** For terminal prices, payoffs and Value at Risk, the simulated outcomes are the calibration set.

**Drifting data.** Recency weights discount old scores. After volatility doubles, they restore coverage much faster than equal weights.

**Adaptive level.** Adaptive conformal inference raises its target level after each breach and lowers it slowly otherwise. The long-run breach rate then reaches the target for any data. The limits themselves can become useless, as the backtest shows.

## Limitations

- **Coverage is an average within each group.** It holds over contracts drawn from the calibration box, not for each contract. Some other splits miss the target, as [shown above](#coverage-by-kind-of-contract).
- **Very small runs have a blind spot.** If no path finishes in the money, an interval can still miss.
- **The box is finite.** Strikes run from 80% to 150% of spot, volatility 10% to 50%, rates 0% to 8%, and maturities 0.1 to 2 years. Barriers sit 5% to 80% above the larger of spot and strike.
- **Nearly worthless contracts are excluded.** The population holds contracts worth at least 0.01% of spot. Including the rest flatters conformal, because the normal interval collapses to zero width on them.
- **Conformal does not fix a wrong model.** A 90% interval calibrated at 20% volatility covers 73% of outcomes at 30%, and 58% at 40%.
- **Recency weights carry no exact guarantee.** Their recovery is measured here, not proven.
- **The backtest covers two markets.** Both are one-day, single-asset positions. Results for single years at 99% rest on two or three expected breaches, and the full-period comparison turns on a handful.
- **Expected shortfall has no coverage claim.** It is a tail average, and conformal coverage concerns single outcomes.
- **Short runs say little about far-barrier Greeks.** The intervals have the right coverage but are too wide to use. Plan on 2,048 paths at the 90% level and 4,096 at 99%.
- **Gamma for Asian options is noisier.** It still uses a likelihood ratio on the first step.
- **Monitoring is discrete.** Asian averages and barriers use path steps only.
- **The market is simple.** One asset, constant rate and volatility, no dividends.

## Design decisions

| Decision | Reason |
|---|---|
| Precomputed calibration tables | References for 1,497 contracts are too slow to compute per click |
| One Web Worker, no Wasm threads | Threads need response headers that GitHub Pages cannot set |
| Plain sampling for outcome intervals | Antithetic pairs are dependent, which breaks exchangeability |
| No Sobol sequences | Their points are not exchangeable either |
| uPlot for charts | The whole site is about 143 KB compressed, including the engine and calibration tables |

## References

- Aich, Aich and Jain (2025), [*Temporal conformal prediction: rolling calibration for financial risk forecasting*](https://arxiv.org/abs/2507.05470).
- Al-Mashumah and Dani (2026), [*Conformal prediction intervals for daily equity returns under volatility regimes*](https://ojs.uajy.ac.id/index.php/jbi/article/download/15190/4690).
- Barber, Candes, Ramdas and Tibshirani (2023), *Conformal prediction beyond exchangeability*.
- Barone-Adesi, Giannopoulos and Vosper (1999), [*VaR without correlations for portfolios of derivative securities*](https://core.ac.uk/download/20642445.pdf).
- Boudoukh, Richardson and Whitelaw (1998), *The best of both worlds*.
- Broadie, Glasserman and Kou (1997), *A continuity correction for discrete barrier options*.
- Carverhill and Clewlow (1990), *Flexible convolution*.
- Christoffersen (1998), *Evaluating interval forecasts*.
- Diebold and Mariano (1995), *Comparing predictive accuracy*.
- Gibbs and Candes (2021), *Adaptive conformal inference under distribution shift*.
- Glasserman and Staum (2001), *Conditioning on one-step survival for barrier option simulations*.
- Glasserman (2003), *Monte Carlo Methods in Financial Engineering*.
- Hall (1992), *On the removal of skewness by transformation*. Source of the skewness correction.
- Holm (1979), *A simple sequentially rejective multiple test procedure*.
- Hull and White (1998), [*Incorporating volatility updating into the historical simulation method for value-at-risk*](https://www.risk.net/journal-of-risk/2161156/incorporating-volatility-updating-into-the-historical-simulation-method-for-value-at-risk).
- J.P. Morgan and Reuters (1996), *RiskMetrics technical document*. Source of the fast volatility model.
- Kupiec (1995), *Techniques for verifying the accuracy of risk measurement models*.
- Newey and West (1987), *A simple, positive semi-definite, heteroskedasticity and autocorrelation consistent covariance matrix*.
- Schmitt (2026), [*Taming tail risk in financial markets: conformal calibration for nonstationary portfolio VaR*](https://arxiv.org/abs/2602.03903).
- Vovk, Gammerman and Shafer (2005), *Algorithmic Learning in a Random World*. Source of group-conditional conformal prediction.

## License

MIT or Apache 2.0, at your option. The price data keeps its sources' own terms, listed in [data/README.md](data/README.md). This is research software, not investment advice.
