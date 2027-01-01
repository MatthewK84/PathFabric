//! Numbers that carry their own derivatives.
//!
//! A [`Jet`] holds a value with its first derivatives along four directions,
//! and its second derivatives along log spot paired with three of them. A
//! formula written once on jets yields every derivative the barrier Greeks use.

use core::ops::{Add, Mul, Sub};

use crate::analytic::{norm_cdf, norm_pdf, norm_quantile_fast};

/// Directions of differentiation.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Direction {
    /// Logarithm of spot.
    LogSpot,
    /// Volatility.
    Vol,
    /// Shift of every normal draw.
    AllDraws,
    /// Shift of the draws in the first half of the path.
    EarlyDraws,
}

/// Directions paired with log spot in the second derivatives.
const PAIRED: [usize; 3] = [0, 2, 3];

/// A value and its derivatives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Jet {
    value: f64,
    first: [f64; 4],
    second: [f64; 3],
}

impl Jet {
    /// A number that does not vary.
    pub(crate) fn constant(value: f64) -> Self {
        Self { value, first: [0.0; 4], second: [0.0; 3] }
    }

    /// A function of volatility alone, given its derivative.
    pub(crate) fn of_vol(value: f64, slope: f64) -> Self {
        Self { value, first: [0.0, slope, 0.0, 0.0], second: [0.0; 3] }
    }

    /// The logarithm of spot itself, measured from `value`.
    pub(crate) fn log_spot(value: f64) -> Self {
        Self { value, first: [1.0, 0.0, 0.0, 0.0], second: [0.0; 3] }
    }

    /// A function of one normal draw, given its derivative. `early` marks draws
    /// in the first half of the path.
    pub(crate) fn of_draw(value: f64, slope: f64, early: bool) -> Self {
        let early = if early { slope } else { 0.0 };
        Self { value, first: [0.0, 0.0, slope, early], second: [0.0; 3] }
    }

    pub(crate) fn value(&self) -> f64 {
        self.value
    }

    pub(crate) fn along(&self, direction: Direction) -> f64 {
        let [log_spot, vol, all, early] = self.first;
        match direction {
            Direction::LogSpot => log_spot,
            Direction::Vol => vol,
            Direction::AllDraws => all,
            Direction::EarlyDraws => early,
        }
    }

    /// Second derivatives of log spot paired with itself, all draws and early
    /// draws.
    pub(crate) fn log_spot_pairs(&self) -> [f64; 3] {
        self.second
    }

    pub(crate) fn scale(self, factor: f64) -> Self {
        Self {
            value: factor * self.value,
            first: self.first.map(|d| factor * d),
            second: self.second.map(|d| factor * d),
        }
    }

    /// Apply a function with the given value, slope and curvature here.
    fn chain(self, value: f64, slope: f64, curvature: f64) -> Self {
        let mut second = [0.0; 3];
        for ((out, own), paired) in second.iter_mut().zip(self.second).zip(PAIRED) {
            *out = slope * own + curvature * self.first[0] * self.first[paired];
        }
        Self { value, first: self.first.map(|d| slope * d), second }
    }

    pub(crate) fn exp(self) -> Self {
        let value = self.value.exp();
        self.chain(value, value, value)
    }

    /// Standard normal distribution function.
    pub(crate) fn norm_cdf(self) -> Self {
        let density = norm_pdf(self.value);
        self.chain(norm_cdf(self.value), density, -self.value * density)
    }

    /// Logarithm of a positive number.
    pub(crate) fn ln(self) -> Self {
        let inverse = self.value.recip();
        self.chain(self.value.ln(), inverse, -inverse * inverse)
    }

    /// Standard normal quantile of a number inside `(0, 1)`, to a relative
    /// error near 1e-9.
    pub(crate) fn norm_quantile(self) -> Self {
        let z = norm_quantile_fast(self.value);
        let slope = norm_pdf(z).recip();
        self.chain(z, slope, z * slope * slope)
    }
}

impl Add for Jet {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        let mut sum = self;
        sum.value += other.value;
        for (a, b) in sum.first.iter_mut().zip(other.first) {
            *a += b;
        }
        for (a, b) in sum.second.iter_mut().zip(other.second) {
            *a += b;
        }
        sum
    }
}

impl Sub for Jet {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        self + other.scale(-1.0)
    }
}

impl Mul for Jet {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        let mut product = self.scale(other.value) + other.scale(self.value);
        product.value = self.value * other.value;
        for (out, paired) in product.second.iter_mut().zip(PAIRED) {
            *out += self.first[0] * other.first[paired] + self.first[paired] * other.first[0];
        }
        product
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction, Jet};

    /// A function that uses every operation, on jets.
    fn on_jets(log_spot: f64, vol: f64, draw: f64) -> Jet {
        let spot = Jet::log_spot(log_spot);
        let vol = Jet::of_vol(vol, 1.0);
        let draw = Jet::of_draw(draw, 1.0, false);
        let survival = (spot * vol - draw).norm_cdf();
        let inner = (draw.norm_cdf() * survival).norm_quantile();
        (inner * vol + spot.scale(0.3) + survival.ln()).exp()
    }

    fn close(got: f64, want: f64, tolerance: f64) {
        assert!((got - want).abs() < tolerance, "{got} vs {want}");
    }

    #[test]
    fn derivatives_match_finite_differences() {
        let (log_spot, vol, draw, h) = (0.4, 0.7, -0.2, 1e-3);
        let f =
            |a: f64, b: f64, c: f64| on_jets(log_spot + a * h, vol + b * h, draw + c * h).value();
        let jet = on_jets(log_spot, vol, draw);
        let [curvature, mixed, early] = jet.log_spot_pairs();
        close(
            jet.along(Direction::LogSpot),
            (f(1.0, 0.0, 0.0) - f(-1.0, 0.0, 0.0)) / (2.0 * h),
            1e-5,
        );
        close(jet.along(Direction::Vol), (f(0.0, 1.0, 0.0) - f(0.0, -1.0, 0.0)) / (2.0 * h), 1e-5);
        close(
            jet.along(Direction::AllDraws),
            (f(0.0, 0.0, 1.0) - f(0.0, 0.0, -1.0)) / (2.0 * h),
            1e-5,
        );
        let second = f(1.0, 0.0, 0.0) - 2.0 * f(0.0, 0.0, 0.0) + f(-1.0, 0.0, 0.0);
        close(curvature, second / (h * h), 1e-3);
        let cross = f(1.0, 0.0, 1.0) - f(1.0, 0.0, -1.0) - f(-1.0, 0.0, 1.0) + f(-1.0, 0.0, -1.0);
        close(mixed, cross / (4.0 * h * h), 1e-3);
        close(early, 0.0, 1e-12);
        close(jet.along(Direction::EarlyDraws), 0.0, 1e-12);
    }
}
