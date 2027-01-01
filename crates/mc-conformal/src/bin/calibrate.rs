//! Build the conformal tables that the web demo ships with, then measure
//! coverage on contracts the tables never saw.
//!
//! Usage: `calibrate <tables.json> <coverage.json> <coverage.md>`

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::{env, fs, thread};

use mc_conformal::calibration::{
    Draw, MIN_PRICE_SHARE, PayoffKind, Rarity, STANDARD_BOX, barrier_distance, strike_distance,
};
use mc_conformal::conformal::price_interval;
use mc_conformal::tables::{
    CONTRACTS, LEVELS, METHODS, PATHS, Rows, STEPS, quantile_tables, settings,
};
use mc_conformal::{EngineError, Estimate, Payoff, Variance};

const TEST_SEED: u64 = 2_002;
const TEST_CONTRACTS: u32 = 6_000;
const TEST_PATHS: [u32; 4] = [128, 512, 2_048, 8_192];
/// Coverage is measured at this level, which is a column of every table.
const TEST_LEVEL: f64 = LEVELS[TEST_COLUMN];
const TEST_COLUMN: usize = 1;

/// Path count, the feature contracts are split by, and the part of the split.
type Slice = (u32, &'static str, &'static str);

/// Running totals for one slice of the test contracts.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    contracts: f64,
    conformal: f64,
    conformal_width: f64,
    normal: f64,
    normal_width: f64,
}

impl Tally {
    fn add(&mut self, estimate: &Estimate, quantile: f64, truth: f64) -> Result<(), EngineError> {
        let conformal = price_interval(estimate, quantile);
        let normal = estimate.normal_interval(TEST_LEVEL)?;
        self.contracts += 1.0;
        self.conformal += f64::from(conformal.contains(truth));
        self.conformal_width += conformal.width();
        self.normal += f64::from(normal.contains(truth));
        self.normal_width += normal.width();
        Ok(())
    }
}

/// Everything computed for one payoff and method.
struct Outcome {
    method: &'static str,
    tables: [Rows; 3],
    coverage: BTreeMap<Slice, Tally>,
}

/// Name of the bucket that `value` falls in, given increasing upper limits.
fn bucket(value: f64, limits: &[(f64, &'static str)], last: &'static str) -> &'static str {
    limits.iter().find(|(limit, _)| value <= *limit).map_or(last, |(_, name)| name)
}

/// Every way a contract is classified in the coverage report.
fn slices(draw: &Draw) -> Vec<(&'static str, &'static str)> {
    let Draw { market, contract, truth, .. } = draw;
    let strike = strike_distance(market, contract);
    let mut names = vec![
        ("all", "all"),
        ("group", draw.rarity().id()),
        ("price", {
            let share = truth / market.spot;
            bucket(
                share,
                &[(0.005, "under 0.5%"), (0.02, "0.5% to 2%"), (0.1, "2% to 10%")],
                "over 10%",
            )
        }),
        ("strike distance", bucket(strike, &[(0.0, "in the money"), (1.0, "0 to 1")], "over 1")),
        ("maturity", bucket(contract.maturity, &[(0.5, "under 0.5"), (1.0, "0.5 to 1")], "over 1")),
    ];
    if let Payoff::UpAndOutCall { barrier } = contract.payoff {
        let distance = barrier_distance(market, contract, barrier);
        names.push((
            "barrier distance",
            bucket(distance, &[(1.0, "under 1"), (2.0, "1 to 2")], "over 2"),
        ));
    }
    names
}

/// Calibrated quantile for one group and path count at the test level.
fn lookup(tables: &[Rows; 3], group: Rarity, paths: u32) -> Option<f64> {
    let (_, rows) = Rarity::ALL.iter().zip(tables).find(|(g, _)| **g == group)?;
    let row = PATHS.iter().position(|p| *p == paths)?;
    rows.get(row)?.get(TEST_COLUMN).copied()
}

/// Measure both interval types on every slice of the test contracts.
fn validate(
    draws: &[Draw],
    kind: PayoffKind,
    variance: Variance,
    tables: &[Rows; 3],
) -> Result<BTreeMap<Slice, Tally>, EngineError> {
    let config = settings(kind, variance, 8_192);
    let mut coverage = BTreeMap::new();
    for draw in draws {
        let names = slices(draw);
        for estimate in draw.estimate(&config, &TEST_PATHS)? {
            let quantile = lookup(tables, draw.rarity(), estimate.paths)
                .ok_or(EngineError::Unsupported("a path count outside the tables"))?;
            for (feature, part) in &names {
                let tally: &mut Tally =
                    coverage.entry((estimate.paths, *feature, *part)).or_default();
                tally.add(&estimate, quantile, draw.truth)?;
            }
        }
    }
    Ok(coverage)
}

/// Calibrate and test every method for one payoff.
fn process(kind: PayoffKind) -> Result<Vec<Outcome>, EngineError> {
    let steps = kind.monitoring_steps(STEPS);
    let draws: Vec<Draw> = (0..TEST_CONTRACTS)
        .map(|index| STANDARD_BOX.draw(kind, steps, TEST_SEED, index))
        .collect::<Result<_, _>>()?;
    METHODS
        .iter()
        .map(|&(method, variance)| {
            let tables = quantile_tables(kind, variance, &PATHS)?;
            let coverage = validate(&draws, kind, variance, &tables)?;
            eprintln!("{} {method} done", kind.id());
            Ok(Outcome { method, tables, coverage })
        })
        .collect()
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

fn rows_json(rows: &Rows) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|row| {
            let cells: Vec<String> = row.iter().map(|q| format!("{q:.5}")).collect();
            format!("[{}]", cells.join(","))
        })
        .collect();
    format!("[{}]", rows.join(","))
}

fn tables_json(kind: PayoffKind, outcomes: &[Outcome]) -> String {
    let methods: Vec<String> = outcomes
        .iter()
        .map(|outcome| {
            let groups: Vec<String> = Rarity::ALL
                .iter()
                .zip(&outcome.tables)
                .map(|(group, rows)| format!("\"{}\":{}", group.id(), rows_json(rows)))
                .collect();
            format!("\"{}\":{{{}}}", outcome.method, groups.join(","))
        })
        .collect();
    format!("\"{}\":{{{}}}", kind.id(), methods.join(","))
}

fn coverage_json(kind: PayoffKind, outcome: &Outcome) -> Vec<String> {
    let rows = outcome.coverage.iter().map(|((paths, feature, part), t)| {
        format!(
            "{{\"payoff\":\"{}\",\"method\":\"{}\",\"paths\":{paths},\"feature\":\"{feature}\",\
             \"part\":\"{part}\",\"contracts\":{},\"conformal\":{:.4},\"conformal_width\":{:.5},\
             \"normal\":{:.4},\"normal_width\":{:.5}}}",
            kind.id(),
            outcome.method,
            t.contracts,
            t.conformal / t.contracts,
            t.conformal_width / t.contracts,
            t.normal / t.contracts,
            t.normal_width / t.contracts
        )
    });
    rows.collect()
}

/// Average and per-group coverage, as `conformal / normal` percentages.
fn markdown(kind: PayoffKind, outcome: &Outcome, out: &mut String) -> Result<(), std::fmt::Error> {
    for paths in TEST_PATHS {
        let cell = |feature, part| {
            outcome.coverage.get(&(paths, feature, part)).map_or_else(String::new, |t| {
                let share = 100.0 / t.contracts;
                format!("{:.1}% / {:.1}%", share * t.conformal, share * t.normal)
            })
        };
        let groups = Rarity::ALL.map(|group| cell("group", group.id())).join(" | ");
        let average = cell("all", "all");
        writeln!(out, "| {} | {} | {paths} | {average} | {groups} |", kind.id(), outcome.method)?;
    }
    Ok(())
}

const REPORT: &str = "# Coverage report

Generated by `calibrate`. Each cell shows conformal coverage, then normal coverage. The target is 90%.

Groups describe the event that decides the price. For up-and-out calls, they follow the distance to
the barrier: under 1, 1 to 2, and over 2 standard deviations. For other payoffs, they follow the
strike: in the money, up to 1 standard deviation out, and further out.

`coverage.json` holds the same results split by price, strike distance, maturity and barrier distance.

| Payoff | Method | Paths | Average | Common | Uncommon | Rare |
|---|---|---|---|---|---|---|
";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [tables_path, coverage_path, markdown_path] = args.as_slice() else {
        return Err("usage: calibrate <tables.json> <coverage.json> <coverage.md>".into());
    };
    let results: Vec<(PayoffKind, Vec<Outcome>)> = thread::scope(|scope| {
        let workers = PayoffKind::ALL.map(|kind| (kind, scope.spawn(move || process(kind))));
        workers
            .into_iter()
            .map(|(kind, worker)| {
                let outcomes = worker.join().map_err(|_| "a worker thread panicked")??;
                Ok::<_, Box<dyn Error>>((kind, outcomes))
            })
            .collect::<Result<_, _>>()
    })?;
    let (mut tables, mut coverage, mut report) = (Vec::new(), Vec::new(), String::from(REPORT));
    for (kind, outcomes) in &results {
        tables.push(tables_json(*kind, outcomes));
        for outcome in outcomes {
            coverage.extend(coverage_json(*kind, outcome));
            markdown(*kind, outcome, &mut report)?;
        }
    }
    fs::write(tables_path, format!("{}{}}}}}\n", header(), tables.join(",")))?;
    fs::write(coverage_path, format!("[{}]\n", coverage.join(",\n")))?;
    fs::write(markdown_path, report)?;
    Ok(())
}
