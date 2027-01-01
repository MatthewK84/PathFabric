//! Conversions between floating point and fixed point.

/// `2^power` as a float.
pub(super) fn power_of_two(power: u32) -> f64 {
    f64::from(power).exp2()
}

/// Nearest integer to `value * 2^fraction`. The result must fit in 62 bits.
pub(super) fn to_fixed(value: f64, fraction: u32) -> i64 {
    let scaled = (value * power_of_two(fraction)).round();
    // A whole float is its 53-bit significand, shifted by its exponent.
    let bits = scaled.abs().to_bits();
    let exponent = bits >> 52;
    let significand = (bits & ((1 << 52) - 1)) | (1 << 52);
    let size = match exponent {
        0..1023 => 0,
        1023..1075 => significand >> (1075 - exponent),
        _ => significand << (exponent - 1075).min(9),
    };
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    if scaled < 0.0 { -size } else { size }
}

/// `value / 2^fraction` as a float, rounded to its 53 bits.
pub(super) fn to_float(value: i128, fraction: u32) -> f64 {
    let limb = |index: u32| -> f64 {
        let bits = (value.unsigned_abs() >> (32 * index)) & u128::from(u32::MAX);
        f64::from(u32::try_from(bits).unwrap_or(u32::MAX)) * power_of_two(32 * index)
    };
    let size = (limb(3) + limb(2) + limb(1) + limb(0)) / power_of_two(fraction);
    if value < 0 { -size } else { size }
}

/// Shift right and round to the nearest integer, with halves rounded up.
pub(super) fn round_shift(value: i64, shift: u32) -> i64 {
    if shift == 0 { value } else { (value + (1 << (shift - 1))) >> shift }
}

/// Table position from bits that are already masked to the table's size.
pub(super) fn position(bits: i64) -> usize {
    usize::try_from(bits).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{round_shift, to_fixed, to_float};

    #[test]
    fn conversions_round_to_nearest_and_keep_the_sign() {
        for (value, fraction, want) in
            [(0.0, 8, 0), (0.3, 0, 0), (0.75, 1, 2), (-1.25, 2, -5), (1.0, 40, 1 << 40)]
        {
            assert_eq!(to_fixed(value, fraction), want, "{value}");
        }
        for value in [0_i64, 1, -1, 12_345_678_901, -(1 << 52)] {
            assert_eq!(to_fixed(to_float(i128::from(value), 0), 0), value);
        }
        let large = to_float(-(3_i128 << 90), 89);
        assert!((large + 6.0).abs() < 1e-12, "{large}");
    }

    #[test]
    fn shifts_round_to_nearest() {
        assert_eq!([5, 6, 7, -5, -6, -7].map(|v| round_shift(v, 2)), [1, 2, 2, -1, -1, -2]);
        assert_eq!(round_shift(-9, 0), -9);
    }
}
