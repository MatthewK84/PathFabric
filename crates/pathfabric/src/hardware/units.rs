//! The three arithmetic units of the pipeline, in integers only.

use rand::Rng;

use super::number::{position, power_of_two, round_shift, to_fixed};
use crate::analytic::norm_quantile;
use crate::error::EngineError;
use crate::rng::{Purpose, stream};

/// Fraction bits of the coefficients behind a normal draw.
pub const COEFFICIENT_BITS: u32 = 24;
/// Fraction bits of a position inside a table segment, in both units.
pub const OFFSET_BITS: u32 = 17;
/// Fraction bits of the logarithm that the exponential reads.
pub const LOG_BITS: u32 = 26;
/// Fraction bits of a power of two before it is shifted into place.
pub const MANTISSA_BITS: u32 = 22;
/// Whole bits of a price relative to spot. Larger prices saturate.
pub const PRICE_WHOLE_BITS: u32 = 7;
/// Halvings of the uniform range that the normal table covers.
const OCTAVES: u32 = 31;
/// Segments in each halving.
const SEGMENTS: u32 = 8;

/// Combined Tausworthe generator with 128 bits of state, from L'Ecuyer (1999).
/// It needs only shifts and exclusive ors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Random {
    state: [u32; 4],
}

impl Random {
    /// Start from a state. Each word must exceed 127.
    #[must_use]
    pub fn new(state: [u32; 4]) -> Self {
        Self { state }
    }

    /// Starting state for one lane, from the engine's own streams.
    #[must_use]
    pub fn seed(seed: u64, lane: u32) -> [u32; 4] {
        let mut rng = stream(seed, Purpose::Hardware, lane);
        // The generator ignores up to seven low bits, so those must not hold
        // the only ones.
        [(); 4].map(|()| rng.next_u32() | 0x100)
    }

    /// Next 32 random bits.
    pub fn draw(&mut self) -> u32 {
        let [a, b, c, d] = self.state;
        self.state = [
            ((a & 0xFFFF_FFFE) << 18) ^ (((a << 6) ^ a) >> 13),
            ((b & 0xFFFF_FFF8) << 2) ^ (((b << 2) ^ b) >> 27),
            ((c & 0xFFFF_FFF0) << 7) ^ (((c << 13) ^ c) >> 21),
            ((d & 0xFFFF_FF80) << 13) ^ (((d << 3) ^ d) >> 12),
        ];
        self.state.iter().fold(0, |sum, word| sum ^ word)
    }
}

/// Inverse of the normal distribution, as a quadratic on each of 248 segments.
///
/// Segments halve in width toward the tail, where the curve is steepest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalTable {
    /// Constant, slope and curvature of each segment.
    rows: Vec<[i64; 3]>,
}

/// Middle 31 bits of a draw, with the last bit set. Its value over `2^32` is a
/// probability strictly between zero and one half.
fn tail(draw: u32) -> u32 {
    (draw & 0x7FFF_FFFF) | 1
}

/// Probability that a draw stands for, from either tail.
#[must_use]
pub fn uniform(draw: u32) -> f64 {
    let lower = f64::from(tail(draw)) / power_of_two(32);
    if draw >> 31 == 1 { lower } else { 1.0 - lower }
}

impl NormalTable {
    /// Fit every segment.
    ///
    /// # Errors
    /// Never in practice. The quantile function rejects only probabilities
    /// that the table does not use.
    pub fn new() -> Result<Self, EngineError> {
        let mut rows = Vec::new();
        for octave in 0..OCTAVES {
            for segment in 0..SEGMENTS {
                rows.push(Self::segment(octave, segment)?);
            }
        }
        Ok(Self { rows })
    }

    /// Quadratic through three Chebyshev points, which keeps the largest error
    /// close to the smallest possible.
    fn segment(octave: u32, segment: u32) -> Result<[i64; 3], EngineError> {
        let start = 1.0 / power_of_two(octave + 2);
        let at = |offset: f64| -> Result<f64, EngineError> {
            let share = (f64::from(segment) + offset) / f64::from(SEGMENTS);
            norm_quantile(start * (1.0 + share)).map(|z| -z)
        };
        let reach = 0.5 * (std::f64::consts::PI / 6.0).cos();
        let (low, middle, high) = (at(0.5 - reach)?, at(0.5)?, at(0.5 + reach)?);
        let slope = (high - low) / (2.0 * reach);
        let curve = (high - 2.0 * middle + low) / (2.0 * reach * reach);
        let terms = [middle - 0.5 * slope + 0.25 * curve, slope - curve, curve];
        Ok(terms.map(|term| to_fixed(term, COEFFICIENT_BITS)))
    }

    /// Coefficients of every segment, for the hardware's memory.
    #[must_use]
    pub fn rows(&self) -> &[[i64; 3]] {
        &self.rows
    }

    /// Normal draw with `fraction` fraction bits.
    #[must_use]
    pub fn draw(&self, random: u32, fraction: u32) -> i64 {
        let value = tail(random);
        // Drop the sign bit and the leading one. What follows is the segment,
        // then the offset inside it.
        let octave = value.leading_zeros() - 1;
        let rest = i64::from((value << (octave + 1)) & 0x7FFF_FFFF);
        let segment = rest >> 28;
        let offset = (rest >> (28 - OFFSET_BITS)) & ((1 << OFFSET_BITS) - 1);
        let [constant, slope, curve] = self.rows[position(i64::from(octave * SEGMENTS) + segment)];
        let inner = slope + ((curve * offset) >> OFFSET_BITS);
        let size = constant + ((inner * offset) >> OFFSET_BITS);
        let size = round_shift(size, COEFFICIENT_BITS - fraction);
        if random >> 31 == 1 { -size } else { size }
    }
}

/// Powers of two by linear interpolation between 512 points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerTable {
    /// Value less one, and the rise to the next point.
    rows: Vec<[i64; 2]>,
}

/// Address bits of the power table.
const POWER_ADDRESS_BITS: u32 = LOG_BITS - OFFSET_BITS;

impl PowerTable {
    /// Compute every point.
    #[must_use]
    pub fn new() -> Self {
        let points = 1_u32 << POWER_ADDRESS_BITS;
        let gap = 1.0 / f64::from(points);
        let rows = (0..points).map(|point| {
            let value = (f64::from(point) * gap).exp2();
            let rise = value * (gap.exp2() - 1.0);
            // A chord lies above the curve. Lowering it by the average excess
            // leaves no bias.
            let excess = value * (gap * std::f64::consts::LN_2).powi(2) / 12.0;
            let start = to_fixed(value - 1.0 - excess, MANTISSA_BITS).max(0);
            [start, to_fixed(rise, MANTISSA_BITS)]
        });
        Self { rows: rows.collect() }
    }

    /// Values and rises, for the hardware's memory.
    #[must_use]
    pub fn rows(&self) -> &[[i64; 2]] {
        &self.rows
    }

    /// `2^log` with `fraction` fraction bits. `log` has [`LOG_BITS`] of them.
    #[must_use]
    pub fn power(&self, log: i64, fraction: u32) -> i64 {
        let whole = log >> LOG_BITS;
        let offset = log & ((1 << OFFSET_BITS) - 1);
        let address = (log >> OFFSET_BITS) & ((1 << POWER_ADDRESS_BITS) - 1);
        let [start, rise] = self.rows[position(address)];
        let mantissa = (1 << MANTISSA_BITS) + start + round_shift(rise * offset, OFFSET_BITS);
        if whole >= i64::from(PRICE_WHOLE_BITS) {
            return (1 << (PRICE_WHOLE_BITS + fraction)) - 1;
        }
        let shift = i64::from(MANTISSA_BITS) - i64::from(fraction) - whole;
        match u32::try_from(shift) {
            Ok(right) if right > MANTISSA_BITS + 2 => 0,
            Ok(right) => round_shift(mantissa, right),
            Err(_) => mantissa << shift.unsigned_abs(),
        }
    }
}

impl Default for PowerTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{LOG_BITS, MANTISSA_BITS, NormalTable, PowerTable, Random, uniform};
    use crate::analytic::norm_quantile;
    use crate::error::EngineError;
    use crate::hardware::number::{to_fixed, to_float};

    #[test]
    fn random_matches_the_published_generator() {
        // First draws of lfsr113 from four words of 12345, as in L'Ecuyer's C code.
        let mut random = Random::new([12_345; 4]);
        let draws: Vec<u32> = (0..3).map(|_| random.draw()).collect();
        assert_eq!(draws, [3_338_197_162, 227_261_592, 1_979_908_174]);
    }

    #[test]
    fn normal_draws_follow_the_exact_inverse() -> Result<(), EngineError> {
        let table = NormalTable::new()?;
        // Steps of a large odd number reach both tails and every segment.
        let mut worst: f64 = 0.0;
        for step in 0..400_000_u32 {
            let low_half = step.wrapping_mul(2_654_435_761) >> (step % 31);
            let draw = low_half ^ (step << 31);
            let got = to_float(i128::from(table.draw(draw, 20)), 20);
            worst = worst.max((got - norm_quantile(uniform(draw))?).abs());
        }
        assert!(worst < 1.2e-5, "{worst}");
        for draw in [0, 1, u32::MAX, 0x7FFF_FFFF, 0x8000_0000] {
            assert_eq!(table.draw(draw, 14), -table.draw(draw ^ 0x8000_0000, 14));
        }
        Ok(())
    }

    #[test]
    fn powers_are_accurate_and_saturate() {
        let table = PowerTable::new();
        let (mut worst, mut total): (f64, f64) = (0.0, 0.0);
        for sample in 0..100_000 {
            let log = to_fixed(f64::from(sample) / 100_000.0, LOG_BITS);
            let got = to_float(i128::from(table.power(log, MANTISSA_BITS)), MANTISSA_BITS);
            let gap = got / to_float(i128::from(log), LOG_BITS).exp2() - 1.0;
            worst = worst.max(gap.abs());
            total += gap;
        }
        assert!(worst < 6e-7 && (total / 100_000.0).abs() < 2e-8, "{worst} {total}");
        let at = |log: f64| table.power(to_fixed(log, LOG_BITS), 16);
        assert_eq!([at(0.0), at(1.0), at(-1.0)], [1 << 16, 1 << 17, 1 << 15]);
        assert_eq!([at(-30.0), at(7.0), at(12.0)], [0, (1 << 23) - 1, (1 << 23) - 1]);
    }
}
