//! The conformal tables that ship with the web demo.
//!
//! The `calibrate` tool, the demo bindings and the staleness test all read
//! their settings from here, so they cannot disagree.

use crate::calibration::{PayoffKind, run_trial};
use crate::conformal::conformal_quantile;
use crate::error::EngineError;
use crate::market::{Scheme, SimConfig, Variance};

/// Monitoring dates per path.
pub const STEPS: u32 = 50;
/// Contracts scored per table.
pub const CONTRACTS: u32 = 999;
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

/// Compute table rows for the path counts in `paths`, which must increase.
///
/// A row does not depend on which other rows are requested, so the first few
/// can be recomputed cheaply and compared with a full table.
///
/// # Errors
/// Returns [`EngineError`] when a path count is not a multiple of the chunk
/// size.
pub fn quantile_rows(
    kind: PayoffKind,
    variance: Variance,
    paths: &[u32],
) -> Result<Vec<Vec<f64>>, EngineError> {
    let most = paths.iter().copied().max().unwrap_or(0);
    let config = settings(kind, variance, most);
    let mut scores = vec![Vec::new(); paths.len()];
    for index in 0..CONTRACTS {
        let trial = run_trial(kind, &config, paths, SEED, index)?;
        for (column, estimate) in scores.iter_mut().zip(&trial.estimates) {
            column.push(estimate.score(trial.truth));
        }
    }
    scores
        .iter()
        .map(|column| LEVELS.iter().map(|level| conformal_quantile(column, *level)).collect())
        .collect()
}
