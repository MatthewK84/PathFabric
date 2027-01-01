//! Build the conformal tables that the web demo ships with, then measure
//! coverage on contracts the tables never saw.
//!
//! Usage: `calibrate <tables.json> <coverage.json> <coverage.md>`

use std::error::Error;
use std::fmt::Write as _;
use std::{env, fs};

use mc_conformal::Variance;
use mc_conformal::calibration::{MIN_PRICE_SHARE, PayoffKind, STANDARD_BOX, run_trial};
use mc_conformal::conformal::price_interval;
use mc_conformal::tables::{CONTRACTS, LEVELS, METHODS, PATHS, STEPS, quantile_rows, settings};

const TEST_SEED: u64 = 2_002;
const TEST_CONTRACTS: u32 = 2_000;
const TEST_PATHS: [u32; 4] = [128, 512, 2_048, 8_192];
const TEST_LEVEL: f64 = 0.9;

/// Calibrated quantiles, indexed by path count and then by level.
type Table = Vec<Vec<f64>>;

struct Coverage {
    paths: u32,
    conformal: f64,
    conformal_width: f64,
    normal: f64,
    normal_width: f64,
}

/// Measure both interval types at each test path count.
fn validate(
    kind: PayoffKind,
    variance: Variance,
    table: &Table,
) -> Result<Vec<Coverage>, Box<dyn Error>> {
    let config = settings(kind, variance, 8_192);
    let level_slot = LEVELS.iter().position(|l| (l - TEST_LEVEL).abs() < 1e-9);
    let level_slot = level_slot.ok_or("test level missing from tables")?;
    let mut rows = Vec::new();
    for paths in TEST_PATHS {
        let row = PATHS.iter().position(|p| *p == paths).and_then(|i| table.get(i));
        let quantile = row.and_then(|r| r.get(level_slot)).ok_or("path count missing")?;
        rows.push((
            *quantile,
            Coverage {
                paths,
                conformal: 0.0,
                conformal_width: 0.0,
                normal: 0.0,
                normal_width: 0.0,
            },
        ));
    }
    let share = 1.0 / f64::from(TEST_CONTRACTS);
    for index in 0..TEST_CONTRACTS {
        let trial = run_trial(kind, &config, &TEST_PATHS, TEST_SEED, index)?;
        for ((quantile, row), estimate) in rows.iter_mut().zip(&trial.estimates) {
            let conformal = price_interval(estimate, *quantile);
            let normal = estimate.normal_interval(TEST_LEVEL)?;
            row.conformal += share * f64::from(conformal.contains(trial.truth));
            row.conformal_width += share * conformal.width();
            row.normal += share * f64::from(normal.contains(trial.truth));
            row.normal_width += share * normal.width();
        }
    }
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

fn range(name: &str, (low, high): (f64, f64)) -> String {
    format!("\"{name}\":[{low},{high}]")
}

fn header() -> String {
    let b = STANDARD_BOX;
    let limits = [
        range("moneyness", b.moneyness),
        range("vol", b.vol),
        range("rate", b.rate),
        range("maturity", b.maturity),
        range("barrier", b.barrier),
    ]
    .join(",");
    format!(
        "{{\"steps\":{STEPS},\"contracts\":{CONTRACTS},\"minPriceShare\":{MIN_PRICE_SHARE},\"levels\":{LEVELS:?},\
         \"paths\":{PATHS:?},\"box\":{{{limits}}},\"tables\":{{"
    )
}

fn table_json(table: &Table) -> String {
    let rows: Vec<String> = table
        .iter()
        .map(|row| {
            let cells: Vec<String> = row.iter().map(|q| format!("{q:.5}")).collect();
            format!("[{}]", cells.join(","))
        })
        .collect();
    format!("[{}]", rows.join(","))
}

fn record(
    rows: &[Coverage],
    kind: &str,
    method: &str,
    json: &mut Vec<String>,
    markdown: &mut String,
) -> Result<(), std::fmt::Error> {
    for r in rows {
        json.push(format!(
            "{{\"payoff\":\"{kind}\",\"method\":\"{method}\",\"paths\":{},\"conformal\":{:.4},\
             \"conformal_width\":{:.5},\"normal\":{:.4},\"normal_width\":{:.5}}}",
            r.paths, r.conformal, r.conformal_width, r.normal, r.normal_width
        ));
        writeln!(
            markdown,
            "| {kind} | {method} | {} | {:.1}% | {:.1}% | {:.4} | {:.4} |",
            r.paths,
            100.0 * r.conformal,
            100.0 * r.normal,
            r.conformal_width,
            r.normal_width
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [tables_path, coverage_path, markdown_path] = args.as_slice() else {
        return Err("usage: calibrate <tables.json> <coverage.json> <coverage.md>".into());
    };
    let (mut kinds, mut coverage) = (Vec::new(), Vec::new());
    let mut markdown = String::from(
        "| Payoff | Method | Paths | Conformal | Normal | Conformal width | Normal width |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for kind in PayoffKind::ALL {
        let mut methods = Vec::new();
        for (name, variance) in METHODS {
            let table = quantile_rows(kind, variance, &PATHS)?;
            let rows = validate(kind, variance, &table)?;
            record(&rows, kind.id(), name, &mut coverage, &mut markdown)?;
            methods.push(format!("\"{name}\":{}", table_json(&table)));
            eprintln!("{} {name} done", kind.id());
        }
        kinds.push(format!("\"{}\":{{{}}}", kind.id(), methods.join(",")));
    }
    fs::write(tables_path, format!("{}{}}}}}\n", header(), kinds.join(",")))?;
    fs::write(coverage_path, format!("[{}]\n", coverage.join(",\n")))?;
    fs::write(markdown_path, markdown)?;
    Ok(())
}
