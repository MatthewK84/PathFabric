//! Chunked execution, with or without threads.

#[cfg(feature = "parallel")]
use rayon::prelude::{IntoParallelIterator, ParallelIterator};

/// Sampling units per chunk. Price checkpoints fall on chunk boundaries.
pub(crate) const CHUNK_UNITS: u32 = 64;

/// Run `work(chunk, units)` over all chunks and return results in chunk order.
#[cfg(feature = "parallel")]
pub(crate) fn map_chunks<T, F>(units: u32, work: F) -> Vec<T>
where
    T: Send,
    F: Fn(u32, u32) -> T + Sync + Send,
{
    let chunks = units.div_ceil(CHUNK_UNITS);
    (0..chunks).into_par_iter().map(|chunk| work(chunk, chunk_size(units, chunk))).collect()
}

/// Run `work(chunk, units)` over all chunks and return results in chunk order.
#[cfg(not(feature = "parallel"))]
pub(crate) fn map_chunks<T, F>(units: u32, work: F) -> Vec<T>
where
    F: Fn(u32, u32) -> T,
{
    let chunks = units.div_ceil(CHUNK_UNITS);
    (0..chunks).map(|chunk| work(chunk, chunk_size(units, chunk))).collect()
}

fn chunk_size(units: u32, chunk: u32) -> u32 {
    CHUNK_UNITS.min(units - chunk * CHUNK_UNITS)
}
