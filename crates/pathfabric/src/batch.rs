//! Sixty-four paths at a time, in 32-bit floats.
//!
//! Every function works on whole arrays with basic arithmetic only. The
//! compiler turns that into vector instructions, and every platform gets the
//! same bits. The study in `docs/bits.md` shows that prices need about 14
//! fraction bits. A 32-bit float carries 23.
//!
//! As in the hardware, logs are in base 2, so that the whole part of a log goes
//! straight into a float's exponent.

use std::f32::consts::{FRAC_PI_2, LN_2};
use std::f64::consts::LOG2_E;

use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::parallel::CHUNK_UNITS;
use crate::paths::Stepper;

/// Paths in a batch. It equals the chunk size, so a chunk is one batch.
pub(crate) const WIDTH: usize = 64;
const _: () = assert!(CHUNK_UNITS == 64);

type Floats = [f32; WIDTH];
type Words = [u32; WIDTH];

/// Largest log, in base 2, that a batch may plausibly reach. Floats end at 128.
const REACH: f64 = 100.0;
/// Smallest spread of the final log, in base 2. Below it, a payoff would rest on
/// the last few bits of prices that are all close to spot.
const SPREAD: f64 = 1e-3;

/// A float whose last bit is worth one. Adding it to a small number rounds that
/// number to a whole one, which then sits in the lowest bits.
const ROUNDER: f32 = 12_582_912.0;

/// Exact float of a whole number below 2^23, without a cast.
#[inline]
fn whole(value: u32) -> f32 {
    f32::from_bits(0x4B00_0000 | value) - 8_388_608.0
}

/// Nearest 32-bit float, for magnitudes from about 1e-37 to 1e38. Anything
/// smaller becomes zero.
fn narrow(value: f64) -> f32 {
    let rounded = value.abs().to_bits() + (1 << 28);
    // Both formats store a shifted exponent, and the shifts differ by 896.
    let bits = (rounded >> 29).saturating_sub(896 << 23);
    let size = f32::from_bits(u32::try_from(bits).unwrap_or(u32::MAX >> 1));
    if value < 0.0 { -size } else { size }
}

/// Two to the power of `x`, for `x` between -126 and 127.
#[inline]
fn power_of_two(x: f32) -> f32 {
    let shifted = x + ROUNDER;
    let r = x - (shifted - ROUNDER);
    // Taylor series in `r ln 2`, for `r` up to one half.
    let mut sum = 1.540_353e-4;
    for term in [1.333_355_8e-3, 9.618_129e-3, 5.550_411e-2, 2.402_265e-1, LN_2, 1.0] {
        sum = sum * r + term;
    }
    f32::from_bits((shifted.to_bits() << 23).wrapping_add(sum.to_bits()))
}

/// Squared radius `-2 ln((word + 1/2) / 2^32)`.
#[inline]
fn squared_radius(word: u32) -> f32 {
    /// Bits of the square root of one half, which centers the reduced range.
    const LOWEST: u32 = 0x3F35_04F3;
    let value = whole(word >> 16) * 65_536.0 + (whole(word & 0xFFFF) + 0.5);
    let bits = value.to_bits().wrapping_add(1 << 23).wrapping_sub(LOWEST);
    let exponent = whole(bits >> 23) - 33.0;
    let reduced = f32::from_bits((bits & 0x007F_FFFF) + LOWEST);
    let f = (reduced - 1.0) / (reduced + 1.0);
    let s = f * f;
    let series = 1.0 + s * (1.0 / 3.0 + s * (0.2 + s * (1.0 / 7.0 + s / 9.0)));
    (-2.0 * (exponent * LN_2 + 2.0 * f * series)).max(0.0)
}

/// Sine and cosine of a uniform angle.
#[inline]
fn sine_cosine(word: u32) -> (f32, f32) {
    // The top two bits pick a quarter turn. The rest is an angle from its middle.
    let quarter = word >> 30;
    let rest = word & 0x3FFF_FFFF;
    let centered = (whole(rest >> 15) - 16_384.0) * 32_768.0 + (whole(rest & 0x7FFF) + 0.5);
    let angle = centered * (FRAC_PI_2 / 1_073_741_824.0);
    let z = angle * angle;
    let sine = angle * (1.0 + z * (-1.0 / 6.0 + z * (1.0 / 120.0 + z * (-1.0 / 5_040.0))));
    let cosine = 1.0 + z * (-0.5 + z * (1.0 / 24.0 + z * (-1.0 / 720.0 + z * (1.0 / 40_320.0))));
    // Turning by a quarter swaps the two and changes signs.
    let swap = 0_u32.wrapping_sub(quarter & 1);
    let (s, c) = (sine.to_bits(), cosine.to_bits());
    let turned_sine = ((s & !swap) | (c & swap)) ^ ((quarter & 2) << 30);
    let turned_cosine = ((c & !swap) | (s & swap)) ^ (((quarter + 1) & 2) << 30);
    (f32::from_bits(turned_sine), f32::from_bits(turned_cosine))
}

/// Independent xoshiro128++ generators (Blackman and Vigna, 2021), one per path.
pub(crate) struct Generators {
    state: [Words; 4],
}

impl Generators {
    /// Seed every generator from one draw of `source`, through `SplitMix64` as
    /// the authors advise.
    pub(crate) fn new(source: &mut ChaCha8Rng) -> Self {
        let mut counter = source.next_u64();
        let mut mixed = || {
            counter = counter.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let first = (counter ^ (counter >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let second = (first ^ (first >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            second ^ (second >> 31)
        };
        let mut state = [[0; WIDTH]; 4];
        for words in &mut state {
            // The high half of each mixed word is the better half.
            for word in words {
                *word = u32::try_from(mixed() >> 32).unwrap_or_default();
            }
        }
        Self { state }
    }

    #[inline]
    fn draw(&mut self) -> Words {
        let mut out = [0; WIDTH];
        let [a, b, c, d] = &mut self.state;
        let lanes = a.iter_mut().zip(b).zip(c).zip(d);
        for (word, (((a, b), c), d)) in out.iter_mut().zip(lanes) {
            *word = a.wrapping_add(*d).rotate_left(7).wrapping_add(*a);
            let shifted = *b << 9;
            *c ^= *a;
            *d ^= *b;
            *b ^= *c;
            *a ^= *d;
            *c ^= shifted;
            *d = d.rotate_left(11);
        }
        out
    }

    /// Two independent rows of normal draws, by the method of Box and Muller.
    #[inline]
    fn normals(&mut self) -> [Floats; 2] {
        let (lengths, angles) = (self.draw(), self.draw());
        let [mut first, mut second] = [[0.0; WIDTH]; 2];
        let words = lengths.iter().zip(&angles);
        for ((first, second), (length, angle)) in first.iter_mut().zip(&mut second).zip(words) {
            let radius = squared_radius(*length).sqrt();
            let (sine, cosine) = sine_cosine(*angle);
            *first = radius * sine;
            *second = radius * cosine;
        }
        [first, second]
    }
}

/// What payoffs need from a batch of paths, relative to spot.
pub(crate) struct Walked {
    pub(crate) terminal: Floats,
    pub(crate) arithmetic: Floats,
    pub(crate) geometric: Floats,
}

/// Running state of a batch.
struct Walk {
    log: Floats,
    log_sum: Floats,
    price: Floats,
    price_sum: Floats,
}

impl Walk {
    fn new() -> Self {
        let zero = [0.0; WIDTH];
        Self { log: zero, log_sum: zero, price: zero, price_sum: zero }
    }

    #[inline]
    fn step(&mut self, normals: &Floats, drift: f32, scale: f32) {
        for ((log, log_sum), z) in self.log.iter_mut().zip(&mut self.log_sum).zip(normals) {
            *log += drift + scale * z;
            *log_sum += *log;
        }
        let prices = self.price.iter_mut().zip(&mut self.price_sum);
        for ((price, sum), log) in prices.zip(&self.log) {
            *price = power_of_two(*log);
            *sum += *price;
        }
    }

    fn finish(self, steps: f32) -> Walked {
        Walked {
            terminal: self.price,
            arithmetic: self.price_sum.map(|sum| sum / steps),
            geometric: self.log_sum.map(|sum| power_of_two(sum / steps)),
        }
    }
}

/// A market prepared for batches, in base-2 logs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BatchStepper {
    drift: f32,
    scale: f32,
    steps: u32,
}

impl BatchStepper {
    /// Prepare a market, or return `None` when 32-bit floats do not suit it:
    /// prices could leave their range, or hardly move at all.
    pub(crate) fn new(stepper: &Stepper, steps: u32) -> Option<Self> {
        let (drift, scale) = (stepper.log_drift * LOG2_E, stepper.diffusion * LOG2_E);
        let count = f64::from(steps);
        let spread = scale * count.sqrt();
        let fits = spread > SPREAD && (drift * count).abs() + 8.0 * spread < REACH;
        fits.then(|| Self { drift: narrow(drift), scale: narrow(scale), steps })
    }

    /// Walk one batch. With `mirror`, also walk it with every draw negated.
    pub(crate) fn walk(
        &self,
        generators: &mut Generators,
        mirror: bool,
    ) -> (Walked, Option<Walked>) {
        let (mut plain, mut mirrored) = (Walk::new(), Walk::new());
        let mut remaining = self.steps;
        while remaining > 0 {
            let rows = generators.normals();
            // An odd number of steps leaves one row unused.
            for normals in rows.iter().take(if remaining == 1 { 1 } else { 2 }) {
                plain.step(normals, self.drift, self.scale);
                if mirror {
                    mirrored.step(normals, self.drift, -self.scale);
                }
                remaining -= 1;
            }
        }
        let steps = narrow(f64::from(self.steps));
        (plain.finish(steps), mirror.then(|| mirrored.finish(steps)))
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    use super::{
        BatchStepper, Generators, WIDTH, narrow, power_of_two, sine_cosine, squared_radius,
    };
    use crate::error::EngineError;
    use crate::market::{Market, Scheme, SimConfig, Variance};
    use crate::paths::Stepper;

    /// Exact draws that a pair of words stands for.
    fn exact_pair(length: u32, angle: u32) -> (f64, f64) {
        let radius = (-2.0 * ((f64::from(length) + 0.5) / 4_294_967_296.0).ln()).sqrt();
        let quarter = f64::from(angle >> 30);
        let rest = (f64::from(angle & 0x3FFF_FFFF) + 0.5) / 1_073_741_824.0 - 0.5;
        let turn = (quarter + rest) * std::f64::consts::FRAC_PI_2;
        (radius * turn.sin(), radius * turn.cos())
    }

    #[test]
    fn narrow_matches_the_nearest_float() {
        for (wide, near) in [(0.1, 0.1_f32), (-2.5, -2.5), (1.0e-30, 1.0e-30), (0.0, 0.0)] {
            assert_eq!(narrow(wide).to_bits(), near.to_bits(), "{wide}");
        }
        assert_eq!(narrow(1.0 + 2.0_f64.powi(-25)).to_bits(), 1.0_f32.to_bits());
        assert_eq!(narrow(1.0e-60).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn powers_match_exact_values() {
        let (mut worst, mut total): (f64, f64) = (0.0, 0.0);
        for index in 0..400_000_u32 {
            let x = narrow(f64::from(index) * 5e-4 - 100.0);
            let gap = f64::from(power_of_two(x)) / f64::from(x).exp2() - 1.0;
            worst = worst.max(gap.abs());
            total += gap;
        }
        assert!(worst < 3e-7 && (total / 400_000.0).abs() < 1e-8, "{worst} {total}");
    }

    #[test]
    fn draws_match_exact_values() {
        let mut worst: f64 = 0.0;
        for index in 0..1_000_000_u32 {
            let length = index.wrapping_mul(2_654_435_761) >> (index % 32);
            let angle = index.wrapping_mul(1_640_531_527);
            let radius = squared_radius(length).sqrt();
            let (sine, cosine) = sine_cosine(angle);
            let (first, second) = exact_pair(length, angle);
            worst = worst.max((f64::from(radius * sine) - first).abs());
            worst = worst.max((f64::from(radius * cosine) - second).abs());
        }
        assert!(worst < 5e-6, "{worst}");
    }

    #[test]
    fn draws_have_normal_moments() {
        let mut generators = Generators::new(&mut ChaCha8Rng::seed_from_u64(4));
        let mut sums = [0.0; 4];
        let mut products = 0.0;
        for _ in 0..400_000 {
            let [first, second] = generators.normals();
            for (a, b) in first.iter().zip(&second) {
                let (a, b) = (f64::from(*a), f64::from(*b));
                products += a * b;
                for z in [a, b] {
                    for (sum, power) in sums.iter_mut().zip(1..) {
                        *sum += z.powi(power);
                    }
                }
            }
        }
        // Standard errors come from the moments of a normal draw.
        let count: f64 = 400_000.0 * 128.0;
        for ((sum, want), variance) in
            sums.iter().zip([0.0, 1.0, 0.0, 3.0]).zip([1.0, 2.0, 15.0, 96.0])
        {
            let errors = (sum / count - want) / (variance / count).sqrt();
            assert!(errors.abs() < 4.0, "{errors} for a moment of {want}");
        }
        let errors = products / (count / 2.0).sqrt();
        assert!(errors.abs() < 4.0, "{errors} between the two rows");
    }

    /// Average call payoffs of one batch on the arithmetic, geometric and final
    /// price, in 64-bit arithmetic from the same random words.
    fn exact_payoffs(stepper: &Stepper, steps: u32, source: &mut Generators) -> [f64; 3] {
        let (mut logs, mut log_sums, mut sums) = ([0.0; WIDTH], [0.0; WIDTH], [0.0; WIDTH]);
        for step in (0..steps).step_by(2) {
            let (lengths, angles) = (source.draw(), source.draw());
            for path in 0..WIDTH {
                let (first, second) = exact_pair(lengths[path], angles[path]);
                for z in [Some(first), (step + 1 < steps).then_some(second)].into_iter().flatten() {
                    logs[path] += stepper.log_drift + stepper.diffusion * z;
                    log_sums[path] += logs[path];
                    sums[path] += f64::exp(logs[path]);
                }
            }
        }
        let count = f64::from(steps);
        let call = |price: f64| (100.0 * (price - 1.0)).max(0.0) / 64.0;
        let mut totals = [0.0; 3];
        for path in 0..WIDTH {
            totals[0] += call(sums[path] / count);
            totals[1] += call((log_sums[path] / count).exp());
            totals[2] += call(logs[path].exp());
        }
        totals
    }

    #[test]
    fn rounding_hardly_moves_prices() -> Result<(), EngineError> {
        for (vol, maturity, steps) in
            [(0.2, 1.0, 50), (0.5, 2.0, 252), (0.1, 0.1, 7), (0.3, 1.0, 1)]
        {
            let market = Market { spot: 100.0, rate: 0.05, vol };
            let variance = Variance { antithetic: false, control: false };
            let config = SimConfig { paths: 64, steps, seed: 0, scheme: Scheme::Exact, variance };
            let stepper = Stepper::new(&market, maturity, &config);
            let batch = BatchStepper::new(&stepper, steps)
                .ok_or(EngineError::Unsupported("an ordinary market"))?;
            let mut shifts = [0.0; 3];
            for seed in 0..400 {
                let start = || Generators::new(&mut ChaCha8Rng::seed_from_u64(seed));
                let (walked, _) = batch.walk(&mut start(), false);
                let exact = exact_payoffs(&stepper, steps, &mut start());
                let call = |prices: &[f32; WIDTH]| -> f64 {
                    prices.iter().map(|p| (100.0 * (f64::from(*p) - 1.0)).max(0.0) / 64.0).sum()
                };
                let got = [&walked.arithmetic, &walked.geometric, &walked.terminal].map(call);
                for ((shift, got), want) in shifts.iter_mut().zip(got).zip(exact) {
                    *shift += (got - want) / 400.0;
                }
            }
            for shift in shifts {
                assert!(shift.abs() < 1e-5, "{shifts:?} at volatility {vol} and {steps} steps");
            }
        }
        Ok(())
    }

    #[test]
    fn unsuitable_markets_are_left_to_64_bit_arithmetic() {
        let fits = |vol: f64, maturity: f64| {
            let market = Market { spot: 100.0, rate: 0.05, vol };
            let variance = Variance { antithetic: false, control: false };
            let config =
                SimConfig { paths: 64, steps: 4, seed: 0, scheme: Scheme::Exact, variance };
            BatchStepper::new(&Stepper::new(&market, maturity, &config), 4).is_some()
        };
        assert!(fits(0.2, 1.0) && fits(0.05, 0.01));
        assert!(!fits(5.0, 50.0) && !fits(1e-4, 1e-4));
    }
}
