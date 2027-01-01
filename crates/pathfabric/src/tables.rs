//! The conformal tables that ship with the web demo.
//!
//! The `calibrate` tool, the demo bindings and the staleness test all read
//! their settings from here, so they cannot disagree.

use crate::calibration::{Draw, PayoffKind, Rarity, STANDARD_BOX};
use crate::conformal::conformal_quantile;
use crate::error::EngineError;
use crate::greeks::Greeks;
use crate::market::{Scheme, SimConfig, Variance};
use crate::reference::reference_greeks;

/// Monitoring dates per path.
pub const STEPS: u32 = 50;
/// Contracts scored in each group of a table.
pub const CONTRACTS: usize = 499;
/// Target coverage levels, one per table column.
pub const LEVELS: [f64; 4] = [0.8, 0.9, 0.95, 0.99];
/// Path counts, one per table row.
pub const PATHS: [u32; 10] = [128, 256, 512, 1_024, 2_048, 4_096, 8_192, 16_384, 32_768, 65_536];
/// Variance-reduction settings with their stable identifiers.
pub const METHODS: [(&str, Variance); 4] = [
    ("plain", Variance { antithetic: false, control: false }),
    ("antithetic", Variance { antithetic: true, control: false }),
    ("control", Variance { antithetic: false, control: true }),
    ("both", Variance { antithetic: true, control: true }),
];

const SEED: u64 = 1_001;

/// Simulation settings behind a table. Each trial replaces the seed.
#[must_use]
pub fn settings(kind: PayoffKind, variance: Variance, paths: u32) -> SimConfig {
    let steps = kind.monitoring_steps(STEPS);
    SimConfig { paths, steps, seed: 0, scheme: Scheme::Exact, variance }
}

/// Quantiles for one group, indexed by path count and then by level.
pub type Rows = Vec<Vec<f64>>;

/// One table per group, in the order of [`Rarity::ALL`].
pub type Groups = [Rows; 3];

/// Names of the Greeks, in the order the tables use.
pub const GREEKS: [&str; 3] = ["delta", "gamma", "vega"];

/// A contract with its deterministic Greeks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Case {
    /// Contract, market and reference price.
    pub draw: Draw,
    /// Reference delta, gamma and vega.
    pub greeks: [f64; 3],
}

impl Case {
    /// Compute the reference Greeks of a drawn contract.
    ///
    /// # Errors
    /// Returns [`EngineError`] when `steps` is zero.
    pub fn new(draw: Draw, steps: u32) -> Result<Self, EngineError> {
        Ok(Self { draw, greeks: reference_greeks(&draw.market, &draw.contract, steps)? })
    }
}

/// The contracts that calibrate one payoff, with the same number per group.
///
/// Every table for a payoff scores the same contracts, so their reference
/// values are computed once.
#[derive(Debug, Clone)]
pub struct CalibrationSet {
    kind: PayoffKind,
    groups: [Vec<Case>; 3],
}

impl CalibrationSet {
    /// Draw contracts until every group is full.
    ///
    /// # Errors
    /// Returns [`EngineError`] when a contract cannot be priced.
    pub fn new(kind: PayoffKind) -> Result<Self, EngineError> {
        let steps = kind.monitoring_steps(STEPS);
        let mut groups = [const { Vec::new() }; 3];
        for index in 0.. {
            if groups.iter().all(|cases: &Vec<Case>| cases.len() >= CONTRACTS) {
                break;
            }
            let draw = STANDARD_BOX.draw(kind, steps, SEED, index)?;
            for (group, cases) in Rarity::ALL.iter().zip(&mut groups) {
                if *group == draw.rarity() && cases.len() < CONTRACTS {
                    cases.push(Case::new(draw, steps)?);
                }
            }
        }
        Ok(Self { kind, groups })
    }

    /// Quantiles for price intervals, at the path counts in `paths`, which must
    /// increase.
    ///
    /// A row does not depend on which other rows are requested, so the first
    /// few can be recomputed cheaply and compared with a full table.
    ///
    /// # Errors
    /// Returns [`EngineError`] when a path count is not a multiple of the chunk
    /// size.
    pub fn price_tables(&self, variance: Variance, paths: &[u32]) -> Result<Groups, EngineError> {
        let [tables] = self.score(variance, paths, |case, config| {
            let series = case.draw.estimate(config, paths)?;
            Ok(series.iter().map(|estimate| [estimate.score(case.draw.truth)]).collect())
        })?;
        Ok(tables)
    }

    /// Quantiles for delta, gamma and vega. Only the antithetic setting
    /// matters, because the Greeks always use their own controls.
    ///
    /// # Errors
    /// Returns [`EngineError`] when a path count is not a multiple of the chunk
    /// size.
    pub fn greek_tables(
        &self,
        antithetic: bool,
        paths: &[u32],
    ) -> Result<[Groups; 3], EngineError> {
        let variance = Variance { antithetic, control: false };
        self.score(variance, paths, |case, config| {
            let series = case.draw.greeks(config, paths)?;
            let scores = |run: &Greeks| {
                let [delta, gamma, vega] = case.greeks;
                [run.delta.score(delta), run.gamma.score(gamma), run.vega.score(vega)]
            };
            Ok(series.iter().map(scores).collect())
        })
    }

    /// Score `N` quantities on every contract. `measure` returns one row of
    /// scores per path count.
    fn score<const N: usize>(
        &self,
        variance: Variance,
        paths: &[u32],
        measure: impl Fn(&Case, &SimConfig) -> Result<Vec<[f64; N]>, EngineError>,
    ) -> Result<[Groups; N], EngineError> {
        let most = paths.iter().copied().max().unwrap_or(0);
        let config = settings(self.kind, variance, most);
        let mut tables = [const { [const { Vec::new() }; 3] }; N];
        for (slot, cases) in self.groups.iter().enumerate() {
            let runs: Vec<Vec<[f64; N]>> =
                cases.iter().map(|case| measure(case, &config)).collect::<Result<_, _>>()?;
            for row in 0..paths.len() {
                for (quantity, table) in tables.iter_mut().enumerate() {
                    let scores: Vec<f64> = runs.iter().map(|run| run[row][quantity]).collect();
                    let quantiles = LEVELS.iter().map(|level| conformal_quantile(&scores, *level));
                    table[slot].push(quantiles.collect::<Result<Vec<f64>, _>>()?);
                }
            }
        }
        Ok(tables)
    }
}
