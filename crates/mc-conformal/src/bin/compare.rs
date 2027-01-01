//! Compare conformal intervals with methods that need no calibration.
//!
//! Usage: `compare <intervals.json> <intervals.md>`

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;
use std::{env, fs, thread};

use mc_conformal::calibration::{Draw, PayoffKind, Rarity, STANDARD_BOX};
use mc_conformal::conformal::price_interval;
use mc_conformal::intervals::RunMethod;
use mc_conformal::tables::{CalibrationSet, LEVELS, METHODS, STEPS, settings};
use mc_conformal::{EngineError, Interval};

const SEED: u64 = 3_003;
const CONTRACTS: u32 = 1_500;
const PATHS: [u32; 3] = [128, 512, 2_048];
const LEVEL: f64 = LEVELS[LEVEL_COLUMN];
const LEVEL_COLUMN: usize = 1;
/// Groups smaller than this are too noisy to call the worst.
const MIN_GROUP: f64 = 200.0;
const NAMES: [&str; 5] = ["Normal", "Student t", "Skewness-corrected", "Bootstrap t", "Conformal"];

/// Results of one method on one group of contracts.
#[derive(Debug, Clone, Default)]
struct Tally {
    contracts: f64,
    hits: f64,
    /// Width relative to the normal interval, one entry per contract.
    relative_widths: Vec<f64>,
    unbounded: f64,
    microseconds: Vec<f64>,
}

impl Tally {
    fn add(&mut self, interval: Interval, normal: Interval, truth: f64, microseconds: f64) {
        self.contracts += 1.0;
        self.hits += f64::from(interval.contains(truth));
        self.microseconds.push(microseconds);
        self.unbounded += f64::from(!interval.width().is_finite());
        if normal.width() > 0.0 {
            self.relative_widths.push(interval.width() / normal.width());
        }
    }

    fn coverage(&self) -> f64 {
        self.hits / self.contracts
    }
}

/// One payoff, variance-reduction method, path count and group.
struct Cell {
    kind: PayoffKind,
    variance: &'static str,
    paths: u32,
    group: Rarity,
    tallies: [Tally; 5],
}

fn timed<E>(build: impl FnOnce() -> Result<Interval, E>) -> Result<(Interval, f64), E> {
    let start = Instant::now();
    let interval = build()?;
    Ok((interval, start.elapsed().as_secs_f64() * 1e6))
}

/// Score every method on one contract.
fn score(draw: &Draw, cell: &mut Cell, quantile: f64) -> Result<(), EngineError> {
    let (_, variance) = METHODS
        .iter()
        .find(|(name, _)| *name == cell.variance)
        .ok_or(EngineError::Unsupported("an unknown variance method"))?;
    let config = settings(cell.kind, *variance, cell.paths);
    let sample = draw.sample(&config)?;
    let normal = sample.interval(RunMethod::Normal, LEVEL)?;
    for (tally, method) in cell.tallies.iter_mut().zip(RunMethod::ALL) {
        let (interval, time) = timed(|| sample.interval(method, LEVEL))?;
        tally.add(interval, normal, draw.truth, time);
    }
    for estimate in draw.estimate(&config, &[cell.paths])? {
        let (interval, time) = timed(|| Ok::<_, EngineError>(price_interval(&estimate, quantile)))?;
        if let Some(tally) = cell.tallies.last_mut() {
            tally.add(interval, normal, draw.truth, time);
        }
    }
    Ok(())
}

fn process(kind: PayoffKind) -> Result<Vec<Cell>, EngineError> {
    let steps = kind.monitoring_steps(STEPS);
    let draws: Vec<Draw> = (0..CONTRACTS)
        .map(|index| STANDARD_BOX.draw(kind, steps, SEED, index))
        .collect::<Result<_, _>>()?;
    let calibration = CalibrationSet::new(kind)?;
    let mut cells = Vec::new();
    for (name, variance) in METHODS {
        let tables = calibration.price_tables(variance, &PATHS)?;
        for (group, rows) in Rarity::ALL.into_iter().zip(tables) {
            for (paths, row) in PATHS.into_iter().zip(rows) {
                let tallies = NAMES.map(|_| Tally::default());
                let mut cell = Cell { kind, variance: name, paths, group, tallies };
                for draw in draws.iter().filter(|draw| draw.rarity() == group) {
                    score(draw, &mut cell, row[LEVEL_COLUMN])?;
                }
                cells.push(cell);
            }
        }
        eprintln!("{} {name} done", kind.id());
    }
    Ok(cells)
}

fn json(cells: &[Cell]) -> String {
    let rows: Vec<String> = cells
        .iter()
        .flat_map(|cell| {
            NAMES.iter().zip(&cell.tallies).map(move |(name, t)| {
                format!(
                    "{{\"payoff\":\"{}\",\"variance\":\"{}\",\"paths\":{},\"group\":\"{}\",\
                     \"interval\":\"{name}\",\"contracts\":{},\"coverage\":{:.4},\
                     \"relative_width\":{:.4},\"unbounded\":{:.4}}}",
                    cell.kind.id(),
                    cell.variance,
                    cell.paths,
                    cell.group.id(),
                    t.contracts,
                    t.coverage(),
                    median(t.relative_widths.clone()),
                    t.unbounded / t.contracts
                )
            })
        })
        .collect();
    format!("[{}]\n", rows.join(",\n"))
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Averages over the cells of one table row.
struct Summary {
    coverage: f64,
    worst: f64,
    width: f64,
    unbounded: f64,
    microseconds: f64,
}

fn summarize(cells: &[&Cell], slot: usize) -> Summary {
    let tallies: Vec<&Tally> = cells.iter().map(|cell| &cell.tallies[slot]).collect();
    let total: f64 = tallies.iter().map(|t| t.contracts).sum();
    let large = tallies.iter().filter(|t| t.contracts >= MIN_GROUP);
    Summary {
        coverage: tallies.iter().map(|t| t.hits).sum::<f64>() / total,
        worst: large.map(|t| t.coverage()).fold(1.0, f64::min),
        width: median(tallies.iter().flat_map(|t| t.relative_widths.clone()).collect()),
        unbounded: tallies.iter().map(|t| t.unbounded).sum::<f64>() / total,
        microseconds: median(tallies.iter().flat_map(|t| t.microseconds.clone()).collect()),
    }
}

const REPORT: &str = "# Interval comparison

Generated by `compare`. Each method saw the same 1,500 contracts per payoff, under all four
variance-reduction settings. The target is 90%.

- **Worst group:** lowest coverage among groups of at least 200 contracts.
- **Width:** median width relative to the normal interval.
- **Unbounded:** share of intervals with no finite end.
- **Time:** median time to build one interval from a finished run. Conformal also needs a table
  computed in advance.

`intervals.json` holds the results for every payoff, setting and group.
";

fn markdown(cells: &[Cell]) -> Result<String, std::fmt::Error> {
    let mut out = String::from(REPORT);
    for (title, groups) in
        [("All contracts", Rarity::ALL.to_vec()), ("Unlikely payoffs only", vec![Rarity::Rare])]
    {
        writeln!(out, "\n## {title}\n")?;
        writeln!(out, "| Paths | Method | Coverage | Worst group | Width | Unbounded | Time |")?;
        writeln!(out, "|---|---|---|---|---|---|---|")?;
        for paths in PATHS {
            let chosen: Vec<&Cell> = cells
                .iter()
                .filter(|cell| cell.paths == paths && groups.contains(&cell.group))
                .collect();
            for (slot, name) in NAMES.iter().enumerate() {
                let s = summarize(&chosen, slot);
                writeln!(
                    out,
                    "| {paths} | {name} | {:.1}% | {:.1}% | {:.2} | {:.1}% | {:.1} us |",
                    100.0 * s.coverage,
                    100.0 * s.worst,
                    s.width,
                    100.0 * s.unbounded,
                    s.microseconds
                )?;
            }
        }
    }
    Ok(out)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [json_path, markdown_path] = args.as_slice() else {
        return Err("usage: compare <intervals.json> <intervals.md>".into());
    };
    let cells = thread::scope(|scope| {
        let workers = PayoffKind::ALL.map(|kind| scope.spawn(move || process(kind)));
        let mut cells = Vec::new();
        for worker in workers {
            cells.extend(worker.join().map_err(|_| "a worker thread panicked")??);
        }
        Ok::<_, Box<dyn Error>>(cells)
    })?;
    fs::write(json_path, json(&cells))?;
    fs::write(markdown_path, markdown(&cells)?)?;
    Ok(())
}
