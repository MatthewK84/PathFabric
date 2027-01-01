# Fix the estimator first

*What conformal prediction did, and didn't do, for Monte Carlo option prices.*

On 1,479 barrier options, the standard 90% error bar held the true price 31% of the time. I'd started
this project to show that conformal prediction could repair error bars like that one. On the same
options it got to 80%, which is better and still wrong.

What fixed them was a better simulation. After that change the plain error bar reached 88%, and
conformal prediction had very little left to do. I saw the same order of events in most of the tests
that followed, on simulated prices and on real ones, so I'll defend it here: **improve the estimator or the
model first, and use conformal prediction on whatever error is left.**

If you price options or run risk for a living, you may have been told the reverse. Conformal prediction
makes no assumption about the shape of your errors, its guarantee holds at any sample size, and it wraps
around a model you already have. All of that is true. The trouble is in what the guarantee is about.

## The guarantee can cover the wrong thing

A Monte Carlo price is an average over random paths, and it comes with a standard error. For a short run
or an unlikely payoff, that standard error is too small too often.

The obvious conformal recipe is to repeat the run 99 times and take the range that holds 90% of the
results. The guarantee then works exactly as promised, for the 100th run. Nobody wants the 100th run. You
want the true price, and that range only says how far runs fall from each other. You've also spent 99 runs
to learn how wide one run is, when averaging them would have cut the error by ten.

So you need examples with known answers. Arithmetic Asian and barrier options have no simple formula, but
slow numerical integration gives their prices with no sampling noise. I drew random contracts, computed
each true price that way, and scored every simulation by its error divided by its own standard error. The
90% quantile of those scores replaces the 1.64 from the normal table. Now the next contract is what the
guarantee covers.

Calibrating a numerical method against true answers isn't my idea. Hou and co-authors did it for linear
equation solvers in 2025, and group-by-group calibration goes back to Vovk, Gammerman and Shafer. I
haven't found it applied to the sampling error of option prices, but my search was a short one.

## The average looked fine

The first results were excellent. They were also flattered twice.

The first time was my own population. I'd included contracts worth almost nothing, where a short run sees
no payoff at all and reports an error of zero. The normal interval fails on every one of those, so
conformal looked brilliant beside it. I now leave out anything worth under 0.01% of spot.

The second time was the average. For barrier options at 512 paths, conformal covered 89.4%, close enough
to 90% to stop looking. Split by distance to the barrier, the far ones were at 79.9%. Near barriers had
been making up for them.

Those far barriers are where the estimator was broken. A control variate matches the payoff on every path
that stays below the barrier. When no sampled path gets that high, the match is perfect, and the run
reports almost no error because it never saw the thing that could go wrong. Calibration can stretch a
bad error bar, but it can't see a risk that left no trace in the run.

Steering the paths toward the barrier, and reweighting them to stay unbiased, took the normal interval
from 31% to 88%. It's a textbook method, and it did more than all of my calibration tables.

![Coverage of conformal and standard intervals for each payoff and contract group](coverage.png)

## Where it does earn its place

Once the estimator works, short runs on unlikely payoffs still have skewed errors. At 128 paths the
normal interval covers 75% of them, and a skewness correction gets to 80%. Conformal covers 90%, with
intervals 1.7 times as wide. If 128 paths is all you can afford, that's the one I'd use.

By 2,048 paths the normal interval covers 88.5% on the same contracts. If you can run that many, I'd skip
the tables.

## Real prices were harder to impress

Simulated contracts obey the one assumption conformal prediction needs, that old and new cases come from
the same place. I built them that way. Markets don't.

So I set one-day loss limits for the euro and for Brent crude over 2008 to 2026, and wrote down the rule
for judging them before looking. The rival was filtered historical simulation, which scales past losses
by today's volatility and has been around since the 1990s. By my rule, conformal added something. But the
rule turned on a single day: the old method had 63 breaches at the 99% level, and 62 would have passed.
No conformal method scored better. Four scored worse.

![Breaches of each loss limit compared with the expected number, by method and period](backtest.png)

Nearly all of the improvement came from the volatility scaling, which both sides share. In 2008 it cut
the euro's breaches at the 95% level from 41 to 18, against 13 expected.

The last test has the most awkward result. I built intervals for a constant volatility and ran them in a market where
volatility moves at random. The 90% interval covered 93%, which any dashboard would show in green.
Meanwhile the 99% interval missed large losses more than six times as often as it should have, and almost
never missed a large gain. Total coverage added the two sides together and hid it.

![Coverage and missed losses of constant-volatility intervals against the volatility of volatility](heston.png)

## What I'd check first

Before adding a conformal layer to a pricing or risk model, I'd ask what the scores are measured against.
If the answer is more output from the same model, the guarantee is about the model. I'd split coverage by
whatever makes a case hard, and count misses above and below separately, because both of my worst
failures were hiding in an average that looked fine.

And I'd look at the estimator. Mine was missing the true price two times in three, and the repair was in
a textbook.

---

[research.md](research.md) has every table, limit and source. To redraw the figures:

```sh
pip install -r reference/requirements-dev.txt
python3 reference/make_figures.py
```

**References**

- Hou, Park, Zecchin and others (2025), [*Online conformal probabilistic numerics via adaptive edge-cloud
  offloading*](https://arxiv.org/abs/2503.14453).
- Vovk, Gammerman and Shafer (2005), *Algorithmic learning in a random world*.
- Barone-Adesi, Giannopoulos and Vosper (1999), [*VaR without correlations for portfolios of derivative
  securities*](https://core.ac.uk/download/20642445.pdf).
- Glasserman (2003), *Monte Carlo methods in financial engineering*. The textbook.
- Stutz and others (2023), [*Conformal prediction under ambiguous ground
  truth*](https://arxiv.org/abs/2307.09302). "Monte Carlo conformal prediction" there means something
  else: sampling uncertain labels.
