//! The committed calibration tables must match the current engine.
//!
//! Recomputing every row takes minutes, so this checks the cheapest rows of
//! every payoff, method, group and Greek. All rows share the same scoring code.

use std::error::Error;
use std::fs;
use std::thread;

use mc_conformal::EngineError;
use mc_conformal::calibration::{MIN_PRICE_SHARE, PayoffKind, Rarity, STANDARD_BOX};
use mc_conformal::tables::{
    CONTRACTS, CalibrationSet, GREEKS, Groups, LEVELS, METHODS, PATHS, STEPS,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn Error>>;

const TABLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/src/calibration.json");
/// Rows to recompute: 128 to 1,024 paths.
const CHECKED_ROWS: usize = 4;
/// Tables store five decimals. This allows for rounding in the last place.
const TOLERANCE: f64 = 2e-5;
const REMEDY: &str = "The calibration tables are out of date. Regenerate them with:\n\n    \
     cargo run --release --bin calibrate -- web/src/calibration.json docs/coverage.json \
     docs/coverage.md\n";

fn load() -> Result<Value, Box<dyn Error>> {
    Ok(serde_json::from_str(&fs::read_to_string(TABLES)?)?)
}

/// Numbers in a JSON array.
fn numbers(value: &Value) -> Result<Vec<f64>, Box<dyn Error>> {
    let items = value.as_array().ok_or("expected an array of numbers")?;
    items.iter().map(|v| v.as_f64().ok_or_else(|| "expected a number".into())).collect()
}

fn assert_numbers(tables: &Value, field: &str, want: &[f64]) -> TestResult {
    let pointer = format!("/{field}");
    let got = numbers(tables.pointer(&pointer).ok_or(format!("{field} is missing"))?)?;
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-12),
        "{field} is {got:?} in the file but {want:?} in the engine.\n{REMEDY}"
    );
    Ok(())
}

#[test]
fn settings_match_the_engine() -> TestResult {
    let tables = load()?;
    assert_eq!(tables["steps"], json!(STEPS), "steps differ.\n{REMEDY}");
    assert_eq!(tables["contracts"], json!(CONTRACTS), "contracts differ.\n{REMEDY}");
    assert_eq!(tables["minPriceShare"], json!(MIN_PRICE_SHARE), "minimum differs.\n{REMEDY}");
    assert_numbers(&tables, "levels", &LEVELS)?;
    assert_numbers(&tables, "paths", &PATHS.map(f64::from))?;
    let limits = STANDARD_BOX;
    for (name, (low, high)) in [
        ("moneyness", limits.moneyness),
        ("vol", limits.vol),
        ("rate", limits.rate),
        ("maturity", limits.maturity),
        ("barrier", limits.barrier),
    ] {
        assert_numbers(&tables, &format!("box/{name}"), &[low, high])?;
    }
    Ok(())
}

/// Compare recomputed rows with one stored table.
fn compare(stored: &Value, label: &str, want: &[Vec<f64>]) -> TestResult {
    let rows = stored.as_array().map_or(0, Vec::len);
    assert_eq!(rows, PATHS.len(), "{label} has the wrong number of rows.\n{REMEDY}");
    for (slot, row) in want.iter().enumerate() {
        let got = numbers(&stored[slot])?;
        let same =
            got.len() == row.len() && got.iter().zip(row).all(|(a, b)| (a - b).abs() <= TOLERANCE);
        assert!(
            same,
            "{label} at {} paths is {got:?} in the file but {row:.5?} now.\n{REMEDY}",
            PATHS[slot],
        );
    }
    Ok(())
}

/// Recomputed tables for one payoff, each with its place in the file.
fn recompute(kind: PayoffKind) -> Result<Vec<(String, Groups)>, EngineError> {
    let (paths, _) = PATHS.split_at(CHECKED_ROWS);
    let calibration = CalibrationSet::new(kind)?;
    let mut tables = Vec::new();
    for (method, variance) in METHODS {
        let place = format!("/tables/{}/{method}", kind.id());
        tables.push((place, calibration.price_tables(variance, paths)?));
    }
    for (method, antithetic) in [("plain", false), ("antithetic", true)] {
        for (greek, groups) in GREEKS.iter().zip(calibration.greek_tables(antithetic, paths)?) {
            tables.push((format!("/greeks/{}/{method}/{greek}", kind.id()), groups));
        }
    }
    Ok(tables)
}

#[test]
fn quantiles_match_the_engine() -> TestResult {
    let file = load()?;
    thread::scope(|scope| {
        let workers = PayoffKind::ALL.map(|kind| scope.spawn(move || recompute(kind)));
        for worker in workers {
            for (place, groups) in worker.join().map_err(|_| "a worker thread panicked")?? {
                for (group, rows) in Rarity::ALL.iter().zip(&groups) {
                    let place = format!("{place}/{}", group.id());
                    compare(file.pointer(&place).unwrap_or(&Value::Null), &place, rows)?;
                }
            }
        }
        Ok(())
    })
}
