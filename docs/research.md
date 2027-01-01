# Research notes: when is conformal prediction worth it?

PathFabric began as a project on conformal prediction. These notes keep that work, with its failures. [article.md](article.md) is the short version.

**Short answer:** improve the estimator or the model first. Then use conformal prediction to correct the error that is left.

| Problem | Did conformal help? | What mattered more |
|---|---|---|
| Unlikely payoffs at 128 paths | Yes. Coverage of 90%, against 75% for the normal interval | |
| Barrier Greeks at 128 paths | Yes. Coverage of 90%, against 64% | |
| Prices from 512 paths | Barely | A skewness correction, which needs no calibration |
| Far barriers | It hid the problem | Steering paths toward the barrier |
| One-day loss limits on real prices | Barely | Scaling losses by fast volatility |
| A model with the wrong volatility | No | A better model |
| A market with random volatility | No, and total coverage hides it | A better model |

Two lessons apply throughout:

- **Calibrate against the truth.** Calibrating on repeated simulations predicts the next simulation, not the true price. Calibrating across contracts with known prices fixes that.
- **The past must resemble the future.** Here, calibration and test contracts come from the same population by design. Markets make no such promise.

## Results

### Coverage by kind of contract

![Coverage of conformal and standard intervals for each payoff and contract group](coverage.png)

Each group was calibrated on 499 random contracts. Each payoff was then tested on 6,000 new ones. This table covers all 80 payoff, method and path settings, and their 240 groups.

| Paths | Conformal, average | Conformal, worst group | Normal, average | Normal, worst group | Conformal width / normal width |
|---|---|---|---|---|---|
| 128 | 89.4% | 85.2% | 83.2% | 62.9% | 1.17 |
| 512 | 90.2% | 86.7% | 87.7% | 79.4% | 1.03 |
| 2,048 | 90.0% | 87.2% | 89.2% | 86.9% | 0.99 |
| 8,192 | 90.1% | 87.5% | 89.7% | 86.4% | 0.98 |

Every group is within three standard errors of 90%. Groups describe the event that decides the price:

- **Up-and-out calls:** barrier under 1, 1 to 2, or over 2 standard deviations away.
- **Other payoffs:** strike in the money, up to 1 standard deviation out, or further out.

**Other splits still miss.** Calibrating on one feature does not guarantee coverage on another. The worst case found is expensive barrier options, worth over 10% of spot. With a control variate and 8,192 paths, conformal covers 79% of them and the normal interval covers 88%.

[coverage.md](coverage.md) lists every group. `coverage.json` adds splits by price, strike distance, maturity and barrier distance.

### Conformal against simpler fixes

Conformal needs a table computed in advance. These methods do not. All five saw the same 1,500 contracts per payoff, under four variance-reduction settings.

Coverage for **unlikely payoffs**, the hardest group, against a target of 90%:

| Method | 128 paths | 512 paths | 2,048 paths | Time per interval at 2,048 paths |
|---|---|---|---|---|
| Normal | 75.3% | 84.1% | 88.5% | under 1 µs |
| Student t | 75.7% | 84.1% | 88.6% | under 1 µs |
| Skewness-corrected | 80.3% | 86.9% | 90.1% | 3 µs |
| Bootstrap t | 81.8% | 87.6% | 90.0% | 5,900 µs |
| **Conformal** | **89.7%** | **89.4%** | **90.4%** | under 1 µs |

- **Conformal wins at 128 paths.** Nothing else comes close to the target for unlikely payoffs. Its intervals are also 1.7 times as wide as the normal ones there.
- **The skewness correction is a close second.** It is 2.5 points behind at 512 paths and level at 2,048. It needs no table, so it is the better default when contracts fall outside the calibrated range.
- **Everything ties by about 2,000 paths.** The normal interval is then good enough for most uses.
- **Student t does not help.** The problem is skewness, not an uncertain variance.
- **The bootstrap is slow for what it adds.** It also gives no finite interval for 5% of unlikely payoffs at 128 paths.

The hardest case for the simpler methods is an arithmetic Asian call with a control variate. At 128 paths, they cover 61% to 67% of unlikely payoffs, and conformal covers 91%. [intervals.md](intervals.md) has the full comparison.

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

### When volatility is random

Everything so far assumes a constant volatility. Here the intervals still do, but the prices come from Heston's market, where volatility moves at random and tends to rise when prices fall. Its average variance matches the constant one, so only the shape differs.

![Coverage and missed losses of constant-volatility intervals against the volatility of volatility](heston.png)

- **Total coverage is a poor alarm.** The one-year 90% interval holds 93% of prices at the strongest setting, which looks safe.
- **The misses move to one side.** A 99% interval should miss large losses 0.5% of the time. It misses them 3.3% of the time, more than six times as often, and nearly never misses on the way up.
- **Calibration cannot see it.** The interval does what it promised for the market it was built on. Only a better model, or data from the real market, helps.

Volatility returns to its average at a speed of 2 per year, with a correlation of -0.7 to the price. [`heston.json`](heston.json) also has one-month intervals. The simulator matches two exact prices published by Broadie and Kaya (2006), 6.8061 and 34.9998, within sampling error.

### Value at Risk on real prices

Everything above uses simulated data. This backtest sets a one-day loss limit for each trading day from 2008 to 2026, for the euro and for Brent crude oil. All settings were fixed before any results were seen.

Each method reads past losses in one of two ways:

- **Raw:** the last 500 losses as they are.
- **Filtered:** each loss is divided by the volatility known that morning. The limit is then multiplied by today's volatility. Filtered historical simulation dates from the 1990s and is the rival to beat.

![Breaches of each loss limit compared with the expected number, by method and period](backtest.png)

**Does conformal add anything to filtered historical simulation?** Barely. [Issue 19](https://github.com/MatthewK84/PathFabric/issues/19) set the rule before any results existed, and the rule says yes:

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

[backtest.md](backtest.md) has every test for all ten methods, with 2008 and 2020 shown separately.

**This is not a new method.** Filtered conformal is filtered historical simulation with one rank added. Hull and White (1998) and Barone-Adesi, Giannopoulos and Vosper (1999) scaled past losses by volatility. Boudoukh, Richardson and Whitelaw (1998) weighted recent losses more. Al-Mashumah and Dani (2026) published conformal intervals on volatility-scaled returns with the same decay and window. Aich, Aich and Jain (2025) also found that volatility models usually score better than conformal, and Schmitt (2026) calibrated several risk models with conformal methods.

Sources: European Central Bank (ECB), euro foreign exchange reference rates. U.S. Energy Information Administration, Crude Oil Prices: Brent - Europe [DCOILBRENTEU], retrieved from FRED, Federal Reserve Bank of St. Louis, January 1, 2027, with underlying prices from Refinitiv, an LSEG business. [data/README.md](../data/README.md) lists the terms, changes and download steps.

## Method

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

## Design decisions

| Decision | Reason |
|---|---|
| Plain sampling for outcome intervals | Antithetic pairs are dependent, which breaks exchangeability |
| No Sobol sequences | Their points are not exchangeable either |

## References

- Aich, Aich and Jain (2025), [*Temporal conformal prediction: rolling calibration for financial risk forecasting*](https://arxiv.org/abs/2507.05470).
- Al-Mashumah and Dani (2026), [*Conformal prediction intervals for daily equity returns under volatility regimes*](https://ojs.uajy.ac.id/index.php/jbi/article/download/15190/4690).
- Andersen (2008), *Simple and efficient simulation of the Heston stochastic volatility model*. Source of the time steps.
- Barber, Candes, Ramdas and Tibshirani (2023), *Conformal prediction beyond exchangeability*.
- Barone-Adesi, Giannopoulos and Vosper (1999), [*VaR without correlations for portfolios of derivative securities*](https://core.ac.uk/download/20642445.pdf).
- Boudoukh, Richardson and Whitelaw (1998), *The best of both worlds*.
- Broadie and Kaya (2006), [*Exact simulation of stochastic volatility and other affine jump diffusion processes*](https://business.columbia.edu/sites/default/files-efs/pubfiles/1854/1854.pdf). Source of the two benchmark prices.
- Christoffersen (1998), *Evaluating interval forecasts*.
- Diebold and Mariano (1995), *Comparing predictive accuracy*.
- Gibbs and Candes (2021), *Adaptive conformal inference under distribution shift*.
- Hall (1992), *On the removal of skewness by transformation*. Source of the skewness correction.
- Heston (1993), *A closed-form solution for options with stochastic volatility*.
- Holm (1979), *A simple sequentially rejective multiple test procedure*.
- Hull and White (1998), [*Incorporating volatility updating into the historical simulation method for value-at-risk*](https://www.risk.net/journal-of-risk/2161156/incorporating-volatility-updating-into-the-historical-simulation-method-for-value-at-risk).
- J.P. Morgan and Reuters (1996), *RiskMetrics technical document*. Source of the fast volatility model.
- Kupiec (1995), *Techniques for verifying the accuracy of risk measurement models*.
- Newey and West (1987), *A simple, positive semi-definite, heteroskedasticity and autocorrelation consistent covariance matrix*.
- Schmitt (2026), [*Taming tail risk in financial markets: conformal calibration for nonstationary portfolio VaR*](https://arxiv.org/abs/2602.03903).
- Vovk, Gammerman and Shafer (2005), *Algorithmic Learning in a Random World*. Source of group-conditional conformal prediction.
