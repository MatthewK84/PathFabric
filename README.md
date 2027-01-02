# PathFabric

[![Checks and deploy](https://github.com/MatthewK84/PathFabric/actions/workflows/pages.yml/badge.svg)](https://github.com/MatthewK84/PathFabric/actions/workflows/pages.yml)
[![crates.io](https://img.shields.io/crates/v/pathfabric.svg)](https://crates.io/crates/pathfabric)
[![PyPI](https://img.shields.io/pypi/v/pathfabric.svg)](https://pypi.org/project/pathfabric/)
[![docs.rs](https://img.shields.io/docsrs/pathfabric)](https://docs.rs/pathfabric)

**[Open the live demo](https://matthewk84.github.io/PathFabric/)**. It runs in your browser, with no server. Three examples show where to look, and **Copy link** shares exactly what you see.

Exotic option pricing in Rust, built around one question: **how little computing does a trustworthy price need?**

Most speed claims count paths per second. This project counts the time to reach a fixed pricing error, and every payoff has a reference price with no sampling noise. The same pricer also runs on an FPGA, written in VHDL, where it matches the Rust model bit for bit. [The roadmap](#roadmap) shows what is built and what is planned.

[![Demo: a price estimate narrowing as paths are added, with Greeks and simulated paths](docs/demo.png)](https://matthewk84.github.io/PathFabric/)

## What it shows

1. **Better math beats faster code.** For an arithmetic Asian call, a control variate cuts the time to a fixed error by more than 1,000 times. Moving from NumPy to Rust gains about 5 times.
2. **It reaches the same accuracy about 140 times sooner than QuantLib.** The same call takes 7.7 ms on one thread, against 1,091 ms. QuantLib solves a more general problem, which costs it time.
3. **Far barriers break plain Monte Carlo.** For the farthest barriers, standard 90% intervals held the true price only 31% of the time at 512 paths. Steering paths toward the barrier raised that to 88%.
4. **Barrier Greeks can be 3 to 37 times cheaper.** That is the gain at equal run time over this engine's first version.
5. **A correct price needs few bits.** Keeping 14 fraction bits of each price moves the result by under 0.0001 on a $100 spot. Random draws and log prices need only 8.
6. **An FPGA saves energy, not time.** At the same pricing error, a Zybo Z7-20 board took 2.5 ms and 4.9 mJ. A laptop took 1.6 ms, but its processor alone used 22 mJ.
7. **The usual error bar is fine for longer runs.** By about 2,000 paths, a 90% interval covers the true price 89% of the time. Shorter runs need more care, which the [research notes](docs/research.md) measure.

## Results

### Speed

An arithmetic Asian call with 50 observation dates, on one thread unless stated. The last column combines speed with accuracy: it scales each run time to a fixed standard error of 0.001.

| Implementation | Control variate | 20,000 paths | Standard error | Time to reach a 0.001 standard error |
|---|---|---|---|---|
| Pure Python | No | 252 ms | 0.0576 | 836 s |
| QuantLib | No | 189 ms | 0.0575 | 626 s |
| QuantLib | Yes | 174 ms | 0.0025 | 1,091 ms |
| NumPy, vectorized | No | 15.8 ms | 0.0574 | 52 s |
| NumPy, vectorized | Yes | 16.9 ms | 0.0016 | 42 ms |
| **This engine** | No | 3.0 ms | 0.0573 | 9.9 s |
| **This engine** | Yes | 3.0 ms | 0.0016 | 7.7 ms |
| **This engine**, two threads | Yes | 1.5 ms | 0.0016 | 3.9 ms |

- **The control variate matters most.** It cuts the time to a fixed error by more than 1,000 times in this engine.
- **Batches closed the gap left by one path at a time.** The first version led NumPy by only 1.3 times. Stepping [64 paths together](#batches) made this engine about 4 times faster.
- **QuantLib solves a more general problem.** It supports arbitrary rate and volatility curves, which costs time. Its control variate also uses a fixed coefficient, where the other two fit one.

Measured on an Intel Xeon at 2.10 GHz as the median of 41 runs. Versions: Python 3.13.18, NumPy 2.5.3, QuantLib 1.44.1 and Rust 1.100.1. Reproduce the table with:

```sh
pip install -r reference/requirements.txt
python3 reference/benchmark.py
```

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

These figures use 8,192 paths and a barrier 30% above spot. Across five test contracts, gains at equal run time ranged from 3x to 37x. The smallest was for delta when the barrier is very close. [The method](#greeks) is below.

### From Rust to hardware

![Largest price change from rounding each stage, against the number of bits kept](docs/bits.png)

The FPGA design prices arithmetic Asian calls with the same control variate, in integers only. A fixed-point Rust model sets the width of every number and supplies the tests. The VHDL returns the same integers on all 25 test contracts, in simulation and on a Zybo Z7-20 board.

| Same contract, same 0.001 standard error | Time | Energy, whole machine | Energy, processor only |
|---|---|---|---|
| Laptop, one thread | 6.6 ms | 70 mJ | 40 mJ |
| Laptop, all 12 threads | **1.6 ms** | 32 mJ | 22 mJ |
| FPGA board, eight pipelines at 125 MHz | 2.5 ms | **4.9 mJ** | |

The board also ran for 30 minutes and 3,350 pricings without one wrong bit, using 44% of the chip's multipliers. [docs/board-results.md](docs/board-results.md) has every measurement.

**The laptop wins on time, and the FPGA on energy.** The laptop's Core i7-1255U is about 1.6 times faster with every thread busy, and the board needs 4.6 times less energy than that processor alone. Loading the contract is left out. Over the board's USB debug cable it would cost more energy than the saving, so a real system needs a faster link. [docs/energy-results.md](docs/energy-results.md) has the measurements and their limits. [docs/hardware.md](docs/hardware.md) explains the design, [docs/vhdl-walkthrough.md](docs/vhdl-walkthrough.md) walks through the code, and [docs/board-guide.md](docs/board-guide.md) tests it on a board step by step.

### Can you trust the error bar?

Each estimate comes with a standard error. This table compares 90% intervals built from it with conformal intervals, which are recalibrated on contracts with known prices. Each payoff was tested on 6,000 new contracts.

| Paths | Standard interval, average | Standard interval, worst group | Conformal, average | Conformal, worst group |
|---|---|---|---|---|
| 128 | 83.2% | 62.9% | 89.4% | 85.2% |
| 512 | 87.7% | 79.4% | 90.2% | 86.7% |
| 2,048 | 89.2% | 86.9% | 90.0% | 87.2% |
| 8,192 | 89.7% | 86.4% | 90.1% | 87.5% |

Conformal prediction is worth its cost for short runs and barrier Greeks, and adds little elsewhere. [**Fix the estimator first**](docs/article.md) tells the story in five minutes. [docs/research.md](docs/research.md) has the evidence, including a market risk backtest on euro and oil prices where it barely helped.

## Roadmap

| Step | Status |
|---|---|
| Rust engine, variance reduction, Greeks and reference prices | Done |
| Browser demo and benchmarks against NumPy and QuantLib | Done |
| [Faster Rust engine](#batches), as a fair rival for hardware | Done |
| [Fixed-point Rust model](docs/hardware.md#how-many-bits), showing how many bits a correct price needs | Done |
| [VHDL pricer](docs/hardware.md) that matches the fixed-point model bit for bit | Done |
| [Vivado build](docs/board-results.md#chip-usage-and-timing) for a Zybo Z7-20 board | Done, at 125 MHz |
| [Board run](docs/board-results.md) | Done, with no mismatches |
| [Time and energy per price](docs/energy-results.md), against a laptop | Done |

The [open issues](https://github.com/MatthewK84/PathFabric/issues) list what could come next.

## Features

- **Payoffs:** European call and put, arithmetic and geometric Asian calls, up-and-out call.
- **Variance reduction:** antithetic pairs, control variates and importance sampling for barriers.
- **Greeks:** delta, gamma and vega, each with a standard error.
- **Reference values:** closed forms and deterministic quadrature for every payoff.
- **Python and Rust:** the same engine and the same digits from either.
- **Reproducible:** one seed gives the same result at any thread count, and in the browser.
- **Tested demo:** Chrome, Firefox, Safari's engine and a phone layout, with an accessibility scan and every chart as a table.
- **FPGA design:** VHDL for one product, a bit-exact Rust model and tests that compare them.
- **Research tools:** conformal, bootstrap and skewness-corrected intervals, and a Value at Risk backtest with ten methods.

## Use it from Python

On Linux (x86-64), macOS and Windows, this needs no compiler:

```sh
pip install pathfabric
```

```python
import pathfabric as pf

market = pf.Market(spot=100, rate=0.05, vol=0.2)
contract = pf.Contract("up_and_out_call", strike=100, maturity=1, barrier=130)
estimate = pf.price(market, contract, pf.Simulation(paths=65_536, seed=7))
print(estimate.value, "+/-", estimate.std_error)
```

[The package page](crates/pathfabric-python/README.md) lists the rest, and [a notebook](notebooks/coverage.ipynb) reproduces the published coverage.

## Use it from Rust

```sh
cargo add pathfabric
```

[docs.rs](https://docs.rs/pathfabric) has the full interface.

```rust
use pathfabric::conformal::outcome_interval;
use pathfabric::{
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
hw/sim/run.sh   # needs GHDL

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
cargo run --release --bin heston -- docs/heston.json
python3 reference/plot_heston.py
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

### Batches

European and Asian prices step 64 paths at a time in 32-bit numbers, so the compiler can use vector instructions:

- **Random numbers:** each path has its own xoshiro128++ generator, and Box-Muller turns its output into normal draws.
- **Log prices:** sums stay in base 2, as in the FPGA. Only basic arithmetic is used, so every machine returns the same digits.
- **Accuracy:** rounding to 32 bits moves a price by less than 0.00001 in tests against a 64-bit copy.

Barrier options, Greeks and the Euler scheme still run one path at a time in 64-bit numbers.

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

## Limitations

- **Gamma for Asian options is noisier.** It still uses a likelihood ratio on the first step.
- **Monitoring is discrete.** Asian averages and barriers use path steps only.
- **The market is simple.** One asset, constant rate and volatility, no dividends.
- **Error bars have limits too.** [docs/research.md](docs/research.md#limitations) lists where intervals fail.
- **The hardware is a demonstration.** It prices one product, the arithmetic Asian call, and takes its contracts over a slow debug cable.
- **Batches cover prices only.** Barrier options and Greeks did not get faster.

## Design decisions

| Decision | Reason |
|---|---|
| Time to a fixed error, not paths per second | More paths do not help if each one tells you less |
| Precomputed calibration tables | References for 1,497 contracts are too slow to compute per click |
| One Web Worker, no Wasm threads | Threads need response headers that GitHub Pages cannot set |
| uPlot for charts | The whole site is about 152 KB compressed, including the engine and calibration tables |

## References

- Blackman and Vigna (2021), [*Scrambled linear pseudorandom number generators*](https://arxiv.org/abs/1805.01407). Source of xoshiro128++.
- Box and Muller (1958), *A note on the generation of random normal deviates*.
- Broadie, Glasserman and Kou (1997), *A continuity correction for discrete barrier options*.
- Carverhill and Clewlow (1990), *Flexible convolution*.
- Glasserman and Staum (2001), *Conditioning on one-step survival for barrier option simulations*.
- Glasserman (2003), *Monte Carlo Methods in Financial Engineering*.
- Steele, Lea and Flood (2014), *Fast splittable pseudorandom number generators*. Source of SplitMix64, which seeds each path.

[docs/research.md](docs/research.md#references) lists the sources for intervals and market risk.

## Cite

[CITATION.cff](CITATION.cff) has the details, and GitHub's "Cite this repository" button formats them. [CHANGELOG.md](CHANGELOG.md) lists each release and its known limitations.

## License

MIT or Apache 2.0, at your option. The price data keeps its sources' own terms, listed in [data/README.md](data/README.md). This is research software, not investment advice.
