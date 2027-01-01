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
    CONTRACTS, CalibrationSet, Case, GREEKS, Groups, LEVELS, METHODS, PATHS, Rows, STEPS, settings,
};
use mc_conformal::{EngineError, Interval, Payoff, Variance};

const TEST_SEED: u64 = 2_002;
const TEST_CONTRACTS: u32 = 6_000;
/// Contracts also used to test the Greeks.
const GREEK_CONTRACTS: usize = 3_000;
/// Greeks depend on this setting only.
const GREEK_METHODS: [(&str, bool); 2] = [("plain", false), ("antithetic", true)];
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
    fn add(&mut self, conformal: Interval, normal: Interval, truth: f64) {
        self.contracts += 1.0;
        self.conformal += f64::from(conformal.contains(truth));
        self.conformal_width += conformal.width();
        self.normal += f64::from(normal.contains(truth));
        self.normal_width += normal.width();
    }
}

/// Everything computed for one payoff and method.
struct Outcome {
    method: &'static str,
    tables: Groups,
    coverage: BTreeMap<Slice, Tally>,
}

/// Everything computed for the Greeks of one payoff and sampling method.
struct GreekOutcome {
    method: &'static str,
    tables: [Groups; 3],
    /// One map per Greek.
    coverage: [BTreeMap<Slice, Tally>; 3],
}

/// Everything computed for one payoff.
struct Payoffs {
    kind: PayoffKind,
    prices: Vec<Outcome>,
    greeks: Vec<GreekOutcome>,
}

const NO_TABLE: EngineError = EngineError::Unsupported("a path count outside the tables");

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
fn lookup(tables: &Groups, group: Rarity, paths: u32) -> Option<f64> {
    let (_, rows) = Rarity::ALL.iter().zip(tables).find(|(g, _)| **g == group)?;
    let row = PATHS.iter().position(|p| *p == paths)?;
    rows.get(row)?.get(TEST_COLUMN).copied()
}

/// Measure both interval types on every slice of the test contracts.
fn validate(
    draws: &[Draw],
    kind: PayoffKind,
    variance: Variance,
    tables: &Groups,
) -> Result<BTreeMap<Slice, Tally>, EngineError> {
    let config = settings(kind, variance, 8_192);
    let mut coverage = BTreeMap::new();
    for draw in draws {
        let names = slices(draw);
        for estimate in draw.estimate(&config, &TEST_PATHS)? {
            let quantile = lookup(tables, draw.rarity(), estimate.paths).ok_or(NO_TABLE)?;
            let conformal = price_interval(&estimate, quantile);
            let normal = estimate.normal_interval(TEST_LEVEL)?;
            for (feature, part) in &names {
                let tally: &mut Tally =
                    coverage.entry((estimate.paths, *feature, *part)).or_default();
                tally.add(conformal, normal, draw.truth);
            }
        }
    }
    Ok(coverage)
}

/// Measure both interval types for each Greek, overall and by group.
fn validate_greeks(
    cases: &[Case],
    kind: PayoffKind,
    antithetic: bool,
    tables: &[Groups; 3],
) -> Result<[BTreeMap<Slice, Tally>; 3], EngineError> {
    let config = settings(kind, Variance { antithetic, control: false }, 8_192);
    let mut coverage = [const { BTreeMap::new() }; 3];
    for case in cases {
        let group = case.draw.rarity();
        for (paths, run) in TEST_PATHS.iter().zip(case.draw.greeks(&config, &TEST_PATHS)?) {
            let measured = [run.delta, run.gamma, run.vega];
            for (slot, slices) in coverage.iter_mut().enumerate() {
                let quantile = lookup(&tables[slot], group, *paths).ok_or(NO_TABLE)?;
                let conformal = measured[slot].calibrated_interval(quantile);
                let normal = measured[slot].normal_interval(TEST_LEVEL)?;
                for (feature, part) in [("all", "all"), ("group", group.id())] {
                    let tally: &mut Tally = slices.entry((*paths, feature, part)).or_default();
                    tally.add(conformal, normal, case.greeks[slot]);
                }
            }
        }
    }
    Ok(coverage)
}

/// Calibrate and test every method for one payoff.
fn process(kind: PayoffKind) -> Result<Payoffs, EngineError> {
    let steps = kind.monitoring_steps(STEPS);
    let draws: Vec<Draw> = (0..TEST_CONTRACTS)
        .map(|index| STANDARD_BOX.draw(kind, steps, TEST_SEED, index))
        .collect::<Result<_, _>>()?;
    let cases: Vec<Case> = draws
        .iter()
        .take(GREEK_CONTRACTS)
        .map(|draw| Case::new(*draw, steps))
        .collect::<Result<_, _>>()?;
    let calibration = CalibrationSet::new(kind)?;
    let (mut prices, mut greeks) = (Vec::new(), Vec::new());
    for (method, variance) in METHODS {
        let tables = calibration.price_tables(variance, &PATHS)?;
        let coverage = validate(&draws, kind, variance, &tables)?;
        eprintln!("{} {method} prices done", kind.id());
        prices.push(Outcome { method, tables, coverage });
    }
    for (method, antithetic) in GREEK_METHODS {
        let tables = calibration.greek_tables(antithetic, &PATHS)?;
        let coverage = validate_greeks(&cases, kind, antithetic, &tables)?;
        eprintln!("{} {method} Greeks done", kind.id());
        greeks.push(GreekOutcome { method, tables, coverage });
    }
    Ok(Payoffs { kind, prices, greeks })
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

fn groups_json(groups: &Groups) -> String {
    let parts: Vec<String> = Rarity::ALL
        .iter()
        .zip(groups)
        .map(|(group, rows)| format!("\"{}\":{}", group.id(), rows_json(rows)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn price_tables_json(result: &Payoffs) -> String {
    let methods: Vec<String> = result
        .prices
        .iter()
        .map(|outcome| format!("\"{}\":{}", outcome.method, groups_json(&outcome.tables)))
        .collect();
    format!("\"{}\":{{{}}}", result.kind.id(), methods.join(","))
}

fn greek_tables_json(result: &Payoffs) -> String {
    let methods: Vec<String> = result
        .greeks
        .iter()
        .map(|outcome| {
            let tables: Vec<String> = GREEKS
                .iter()
                .zip(&outcome.tables)
                .map(|(name, groups)| format!("\"{name}\":{}", groups_json(groups)))
                .collect();
            format!("\"{}\":{{{}}}", outcome.method, tables.join(","))
        })
        .collect();
    format!("\"{}\":{{{}}}", result.kind.id(), methods.join(","))
}

fn coverage_json(
    kind: PayoffKind,
    method: &str,
    quantity: &str,
    coverage: &BTreeMap<Slice, Tally>,
) -> Vec<String> {
    let rows = coverage.iter().map(|((paths, feature, part), t)| {
        format!(
            "{{\"payoff\":\"{}\",\"quantity\":\"{quantity}\",\"method\":\"{method}\",\
             \"paths\":{paths},\"feature\":\"{feature}\",\"part\":\"{part}\",\
             \"contracts\":{},\"conformal\":{:.4},\"conformal_width\":{:.5},\
             \"normal\":{:.4},\"normal_width\":{:.5}}}",
            kind.id(),
            t.contracts,
            t.conformal / t.contracts,
            t.conformal_width / t.contracts,
            t.normal / t.contracts,
            t.normal_width / t.contracts
        )
    });
    rows.collect()
}

/// Average and per-group coverage at each path count, as
/// `conformal / normal` percentages. `label` fills the leading columns.
fn markdown(
    label: &str,
    coverage: &BTreeMap<Slice, Tally>,
    out: &mut String,
) -> Result<(), std::fmt::Error> {
    for paths in TEST_PATHS {
        let cell = |feature, part| {
            coverage.get(&(paths, feature, part)).map_or_else(String::new, |t| {
                let share = 100.0 / t.contracts;
                format!("{:.1}% / {:.1}%", share * t.conformal, share * t.normal)
            })
        };
        let groups = Rarity::ALL.map(|group| cell("group", group.id())).join(" | ");
        writeln!(out, "| {label} | {paths} | {} | {groups} |", cell("all", "all"))?;
    }
    Ok(())
}

const GREEK_REPORT: &str = "
## Greeks

Tested on 3,000 contracts per payoff. The control setting does not affect the Greeks.

| Payoff | Greek | Method | Paths | Average | Common | Uncommon | Rare |
|---|---|---|---|---|---|---|---|
";

const REPORT: &str = "# Coverage report

Generated by `calibrate`. Each cell shows conformal coverage, then normal coverage. The target is 90%.

Groups describe the event that decides the price. For up-and-out calls, they follow the distance to
the barrier: under 1, 1 to 2, and over 2 standard deviations. For other payoffs, they follow the
strike: in the money, up to 1 standard deviation out, and further out.

## Prices

`coverage.json` holds the same results split by price, strike distance, maturity and barrier distance.

| Payoff | Method | Paths | Average | Common | Uncommon | Rare |
|---|---|---|---|---|---|---|
";

/// Coverage of every quantity, as JSON rows and as a Markdown report.
fn reports(results: &[Payoffs]) -> Result<(Vec<String>, String), std::fmt::Error> {
    let (mut rows, mut report) = (Vec::new(), String::from(REPORT));
    for result in results {
        for Outcome { method, coverage, .. } in &result.prices {
            rows.extend(coverage_json(result.kind, method, "price", coverage));
            markdown(&format!("{} | {method}", result.kind.id()), coverage, &mut report)?;
        }
    }
    report.push_str(GREEK_REPORT);
    for result in results {
        for (slot, name) in GREEKS.iter().enumerate() {
            for outcome in &result.greeks {
                let coverage = &outcome.coverage[slot];
                rows.extend(coverage_json(result.kind, outcome.method, name, coverage));
                let label = format!("{} | {name} | {}", result.kind.id(), outcome.method);
                markdown(&label, coverage, &mut report)?;
            }
        }
    }
    Ok((rows, report))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [tables_path, coverage_path, markdown_path] = args.as_slice() else {
        return Err("usage: calibrate <tables.json> <coverage.json> <coverage.md>".into());
    };
    let results: Vec<Payoffs> = thread::scope(|scope| {
        let workers = PayoffKind::ALL.map(|kind| scope.spawn(move || process(kind)));
        workers
            .into_iter()
            .map(|worker| Ok(worker.join().map_err(|_| "a worker thread panicked")??))
            .collect::<Result<_, Box<dyn Error>>>()
    })?;
    let prices: Vec<String> = results.iter().map(price_tables_json).collect();
    let greeks: Vec<String> = results.iter().map(greek_tables_json).collect();
    let (rows, report) = reports(&results)?;
    let (prices, greeks) = (prices.join(","), greeks.join(","));
    fs::write(tables_path, format!("{}{prices}}},\"greeks\":{{{greeks}}}}}\n", header()))?;
    fs::write(coverage_path, format!("[{}]\n", rows.join(",\n")))?;
    fs::write(markdown_path, report)?;
    Ok(())
}
