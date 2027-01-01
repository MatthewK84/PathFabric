//! The committed calibration tables must match the current engine.
//!
//! Recomputing every row takes minutes, so this checks the cheapest rows of
//! every payoff, method and group. All rows share the same scoring code.

use std::error::Error;
use std::fs;
use std::thread;

use mc_conformal::calibration::{MIN_PRICE_SHARE, PayoffKind, Rarity, STANDARD_BOX};
use mc_conformal::tables::{CONTRACTS, LEVELS, METHODS, PATHS, STEPS, quantile_tables};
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

/// Compare recomputed rows with the stored table for one payoff and method.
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

#[test]
fn quantiles_match_the_engine() -> TestResult {
    let tables = load()?;
    let (paths, _) = PATHS.split_at(CHECKED_ROWS);
    let jobs = PayoffKind::ALL.iter().flat_map(|kind| METHODS.map(|method| (*kind, method)));
    thread::scope(|scope| {
        let workers: Vec<_> = jobs
            .map(|(kind, (name, variance))| {
                (kind.id(), name, scope.spawn(move || quantile_tables(kind, variance, paths)))
            })
            .collect();
        for (kind, name, worker) in workers {
            let want = worker.join().map_err(|_| format!("{kind} {name} panicked"))??;
            for (group, rows) in Rarity::ALL.iter().zip(&want) {
                let (stored, id) = (&tables["tables"][kind][name], group.id());
                compare(&stored[id], &format!("{kind} {name} {id}"), rows)?;
            }
        }
        Ok(())
    })
}
