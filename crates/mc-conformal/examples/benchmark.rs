//! Time the contract used by `reference/benchmark.py`.
//!
//! Prints `method price std_error median_milliseconds`, one line per method.

use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use mc_conformal::{Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance, price};

const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
const CONTRACT: Contract =
    Contract { payoff: Payoff::AsianArithmeticCall, strike: 100.0, maturity: 1.0 };

fn config(control: bool) -> SimConfig {
    SimConfig {
        paths: 20_000,
        steps: 50,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic: false, control },
    }
}

/// Run `repeats` times and return each run time in milliseconds, sorted.
fn time(config: &SimConfig, repeats: usize) -> Result<Vec<f64>, EngineError> {
    let mut times = Vec::new();
    for _ in 0..repeats {
        let start = Instant::now();
        black_box(price(&MARKET, &CONTRACT, black_box(config))?);
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    Ok(times)
}

fn main() -> Result<(), Box<dyn Error>> {
    let repeats: usize = std::env::args().nth(1).ok_or("usage: benchmark <repeats>")?.parse()?;
    for (name, control) in [("plain", false), ("control", true)] {
        let config = config(control);
        let estimate = price(&MARKET, &CONTRACT, &config)?;
        // The first pass warms caches and the processor clock, and is not reported.
        time(&config, repeats)?;
        let times = time(&config, repeats)?;
        let median = times.get(times.len() / 2).ok_or("repeats must be at least 1")?;
        println!("{name} {} {} {median}", estimate.price, estimate.std_error);
    }
    Ok(())
}
