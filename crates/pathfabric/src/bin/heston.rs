//! Measure intervals built for a constant volatility in Heston's market.
//!
//! Usage: `heston <heston.json>`

use std::error::Error;
use std::{env, fs};

use pathfabric::experiments::{RandomVolPoint, random_vol_curve};
use pathfabric::heston::Heston;
use pathfabric::{EngineError, Market};

const SEED: u64 = 4_004;
const LEVELS: [f64; 3] = [0.8, 0.9, 0.99];
const MATURITIES: [(&str, f64); 2] = [("1 month", 1.0 / 12.0), ("1 year", 1.0)];
const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };
/// Only the last three fields matter. The rest follow `MARKET`.
const TRUTH: Heston = Heston {
    spot: 100.0,
    rate: 0.05,
    variance: 0.04,
    long_variance: 0.04,
    reversion: 2.0,
    vol_of_vol: 0.0,
    correlation: -0.7,
};

fn row(name: &str, level: f64, point: &RandomVolPoint) -> String {
    format!(
        "  {{\"maturity\": \"{name}\", \"level\": {level}, \"vol_of_vol\": {:.1}, \
         \"coverage\": {:.4}, \"below\": {:.4}, \"above\": {:.4}}}",
        point.vol_of_vol, point.coverage, point.below, point.above
    )
}

fn measure() -> Result<Vec<String>, EngineError> {
    let vols: Vec<f64> = (0..=10_u32).map(|tenth| f64::from(tenth) / 10.0).collect();
    let mut rows = Vec::new();
    for (name, maturity) in MATURITIES {
        for level in LEVELS {
            let curve = random_vol_curve(&MARKET, &TRUTH, maturity, level, &vols, SEED)?;
            rows.extend(curve.iter().map(|point| row(name, level, point)));
        }
    }
    Ok(rows)
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("usage: heston <heston.json>")?;
    fs::write(path, format!("[\n{}\n]\n", measure()?.join(",\n")))?;
    Ok(())
}
