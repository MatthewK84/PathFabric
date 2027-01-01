//! The conformal tables that ship with the web demo.
//!
//! The `calibrate` tool, the demo bindings and the staleness test all read
//! their settings from here, so they cannot disagree.

use crate::calibration::{PayoffKind, Rarity, STANDARD_BOX};
use crate::conformal::conformal_quantile;
use crate::error::EngineError;
use crate::market::{Scheme, SimConfig, Variance};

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

/// Compute one table per group, for the path counts in `paths`, which must
/// increase. Groups follow the order of [`Rarity::ALL`].
///
/// A row does not depend on which other rows are requested, so the first few
/// can be recomputed cheaply and compared with a full table.
///
/// # Errors
/// Returns [`EngineError`] when a path count is not a multiple of the chunk
/// size.
pub fn quantile_tables(
    kind: PayoffKind,
    variance: Variance,
    paths: &[u32],
) -> Result<[Rows; 3], EngineError> {
    let most = paths.iter().copied().max().unwrap_or(0);
    let config = settings(kind, variance, most);
    let mut scores = Rarity::ALL.map(|group| (group, vec![Vec::new(); paths.len()]));
    for index in 0.. {
        if scores.iter().all(|(_, columns)| is_full(columns)) {
            break;
        }
        let draw = STANDARD_BOX.draw(kind, config.steps, SEED, index)?;
        let group = draw.rarity();
        let open = scores.iter_mut().find(|(g, columns)| *g == group && !is_full(columns));
        let Some((_, columns)) = open else { continue };
        for (column, estimate) in columns.iter_mut().zip(draw.estimate(&config, paths)?) {
            column.push(estimate.score(draw.truth));
        }
    }
    let [common, uncommon, rare] = scores.map(|(_, columns)| quantiles(&columns));
    Ok([common?, uncommon?, rare?])
}

fn is_full(columns: &[Vec<f64>]) -> bool {
    columns.iter().all(|column| column.len() >= CONTRACTS)
}

fn quantiles(columns: &[Vec<f64>]) -> Result<Rows, EngineError> {
    columns
        .iter()
        .map(|column| LEVELS.iter().map(|level| conformal_quantile(column, *level)).collect())
        .collect()
}
