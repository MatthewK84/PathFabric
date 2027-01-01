//! Time the contract used by `reference/benchmark.py` and `reference/energy.ps1`.
//!
//! - `benchmark <repeats>` prints `method price std_error median_milliseconds`,
//!   one line per method.
//! - `benchmark hold <warm-up seconds> <seconds>` prices without a pause, so
//!   that power can be measured meanwhile. It prints `prices seconds price
//!   std_error`, and leaves the warm-up out.

use std::error::Error;
use std::hint::black_box;
use std::time::{Duration, Instant};

use pathfabric::{Contract, EngineError, Market, Payoff, Scheme, SimConfig, Variance, price};

const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
const CONTRACT: Contract =
    Contract { payoff: Payoff::AsianArithmeticCall, strike: 100.0, maturity: 1.0 };
/// Paths for the comparison with other libraries.
const PATHS: u32 = 20_000;
/// Paths for a standard error of 0.001, the same number as on the FPGA.
const FPGA_PATHS: u32 = 50_000;
const USAGE: &str = "usage: benchmark <repeats>, or benchmark hold <warm-up seconds> <seconds>";

fn config(paths: u32, control: bool) -> SimConfig {
    SimConfig {
        paths,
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

fn compare(repeats: usize) -> Result<(), Box<dyn Error>> {
    for (name, control) in [("plain", false), ("control", true)] {
        let config = config(PATHS, control);
        let estimate = price(&MARKET, &CONTRACT, &config)?;
        // The first pass warms caches and the processor clock, and is not reported.
        time(&config, repeats)?;
        let times = time(&config, repeats)?;
        let median = times.get(times.len() / 2).ok_or("repeats must be at least 1")?;
        println!("{name} {} {} {median}", estimate.price, estimate.std_error);
    }
    Ok(())
}

/// Price until `length` has passed. Return the number of prices and the time.
fn price_for(config: &SimConfig, length: Duration) -> Result<(u64, Duration), EngineError> {
    let start = Instant::now();
    let mut prices = 0;
    while start.elapsed() < length {
        black_box(price(&MARKET, &CONTRACT, black_box(config))?);
        prices += 1;
    }
    Ok((prices, start.elapsed()))
}

fn hold(warm_up: Duration, length: Duration) -> Result<(), EngineError> {
    let config = config(FPGA_PATHS, true);
    price_for(&config, warm_up)?;
    let (prices, taken) = price_for(&config, length)?;
    let estimate = price(&MARKET, &CONTRACT, &config)?;
    println!("{prices} {} {} {}", taken.as_secs_f64(), estimate.price, estimate.std_error);
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["hold", warm_up, length] => {
            let seconds = |word: &str| word.parse().map(Duration::from_secs);
            hold(seconds(warm_up)?, seconds(length)?)?;
        }
        [repeats] => compare(repeats.parse()?)?,
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
