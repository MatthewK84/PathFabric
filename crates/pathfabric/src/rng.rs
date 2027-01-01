//! Reproducible random streams.
//!
//! Each chunk of work owns one `ChaCha` stream, addressed by purpose and chunk
//! index. Results therefore do not depend on thread count or scheduling.

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rand_distr::{Distribution, StandardNormal};

/// What a stream is used for. Distinct purposes never share random numbers.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Purpose {
    Price,
    Greeks,
    Outcomes,
    SamplePaths,
    Contracts,
    Bootstrap,
    Hardware,
    Heston,
}

impl Purpose {
    fn tag(self) -> u64 {
        match self {
            Self::Price => 1,
            Self::Greeks => 2,
            Self::Outcomes => 3,
            Self::SamplePaths => 4,
            Self::Contracts => 5,
            Self::Bootstrap => 6,
            Self::Hardware => 7,
            Self::Heston => 8,
        }
    }
}

/// Open the stream for one chunk.
pub(crate) fn stream(seed: u64, purpose: Purpose, chunk: u32) -> ChaCha8Rng {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream((purpose.tag() << 32) | u64::from(chunk));
    rng
}

/// Fill a buffer with standard normal draws.
pub(crate) fn fill_normals(rng: &mut ChaCha8Rng, buffer: &mut [f64]) {
    for slot in buffer {
        *slot = StandardNormal.sample(rng);
    }
}
