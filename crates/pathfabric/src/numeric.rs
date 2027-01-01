//! Small numeric helpers.

/// Convert a count to `f64` without loss. Counts above `u32::MAX` saturate.
#[must_use]
pub(crate) fn count(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::from(u32::MAX), f64::from)
}

/// Average of a sample.
#[must_use]
pub(crate) fn mean(sample: &[f64]) -> f64 {
    sample.iter().sum::<f64>() / count(sample.len())
}

/// Smallest `k` in `1..=n` with `k >= target`, or `None` when `target > n`.
///
/// The tolerance absorbs rounding such as `1000 * 0.9 = 900.0000000000001`.
#[must_use]
pub(crate) fn ceil_rank(target: f64, n: usize) -> Option<usize> {
    (1..=n).find(|&k| count(k) >= target - 1e-9)
}

/// Running means and co-moments of `Y` estimators and `X` shared controls.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moments<const Y: usize, const X: usize> {
    n: f64,
    mean_y: [f64; Y],
    mean_x: [f64; X],
    yy: [f64; Y],
    xx: [[f64; X]; X],
    /// Rows are controls and columns are estimators.
    xy: [[f64; Y]; X],
}

impl<const Y: usize, const X: usize> Default for Moments<Y, X> {
    fn default() -> Self {
        Self {
            n: 0.0,
            mean_y: [0.0; Y],
            mean_x: [0.0; X],
            yy: [0.0; Y],
            xx: [[0.0; X]; X],
            xy: [[0.0; Y]; X],
        }
    }
}

/// Smallest share of a control's variation that must remain, after earlier
/// controls are fitted, for it to be used.
const INDEPENDENT: f64 = 1e-10;

impl<const Y: usize, const X: usize> Moments<Y, X> {
    /// Add one observation.
    pub(crate) fn push(&mut self, y: [f64; Y], x: [f64; X]) {
        self.n += 1.0;
        for (i, value) in y.iter().enumerate() {
            let gap = value - self.mean_y[i];
            self.mean_y[i] += gap / self.n;
            self.yy[i] += gap * (value - self.mean_y[i]);
        }
        let mut gaps = [0.0; X];
        for (i, value) in x.iter().enumerate() {
            gaps[i] = value - self.mean_x[i];
            self.mean_x[i] += gaps[i] / self.n;
        }
        for (i, gap) in gaps.iter().enumerate() {
            for (j, value) in x.iter().enumerate() {
                self.xx[i][j] += gap * (value - self.mean_x[j]);
            }
            for (j, value) in y.iter().enumerate() {
                self.xy[i][j] += gap * (value - self.mean_y[j]);
            }
        }
    }

    /// Combine two disjoint samples.
    #[must_use]
    pub(crate) fn merge(mut self, other: Self) -> Self {
        let n = self.n + other.n;
        if n <= 0.0 {
            return self;
        }
        let (share, weight) = (other.n / n, self.n * other.n / n);
        let mut gap_y = [0.0; Y];
        for (i, gap) in gap_y.iter_mut().enumerate() {
            *gap = other.mean_y[i] - self.mean_y[i];
            self.yy[i] += other.yy[i] + *gap * *gap * weight;
            self.mean_y[i] += *gap * share;
        }
        let mut gap_x = [0.0; X];
        for (i, gap) in gap_x.iter_mut().enumerate() {
            *gap = other.mean_x[i] - self.mean_x[i];
            self.mean_x[i] += *gap * share;
        }
        for (i, gap) in gap_x.iter().enumerate() {
            for (j, paired) in gap_x.iter().enumerate() {
                self.xx[i][j] += other.xx[i][j] + gap * paired * weight;
            }
            for (j, paired) in gap_y.iter().enumerate() {
                self.xy[i][j] += other.xy[i][j] + gap * paired * weight;
            }
        }
        self.n = n;
        self
    }

    /// Sample means and their standard errors.
    #[must_use]
    pub(crate) fn plain(&self) -> [(f64, f64); Y] {
        let mut out = [(0.0, 0.0); Y];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = (self.mean_y[i], standard_error(self.yy[i], self.n, 1.0));
        }
        out
    }

    /// Least-squares slopes of every estimator on the controls, by
    /// Gauss-Jordan elimination, and the number of controls used. Rows are
    /// controls. A control that does not vary, or that repeats earlier ones, is
    /// left out and gets a slope of zero.
    #[must_use]
    pub(crate) fn slopes(&self) -> ([[f64; Y]; X], usize) {
        let (mut left, mut right) = (self.xx, self.xy);
        let mut slopes = [[0.0; Y]; X];
        let mut used = [false; X];
        for k in 0..X {
            let pivot = left[k][k];
            let rounding = f64::EPSILON * self.mean_x[k] * self.mean_x[k] * self.n;
            if pivot <= rounding.max(INDEPENDENT * self.xx[k][k]) {
                continue;
            }
            used[k] = true;
            left[k] = left[k].map(|v| v / pivot);
            right[k] = right[k].map(|v| v / pivot);
            let (row_left, row_right) = (left[k], right[k]);
            for i in (0..X).filter(|i| *i != k) {
                let factor = left[i][k];
                for (value, pivot_value) in left[i].iter_mut().zip(row_left) {
                    *value -= factor * pivot_value;
                }
                for (value, pivot_value) in right[i].iter_mut().zip(row_right) {
                    *value -= factor * pivot_value;
                }
            }
        }
        for (k, slope) in slopes.iter_mut().enumerate().filter(|(k, _)| used[*k]) {
            *slope = right[k];
        }
        (slopes, used.iter().filter(|u| **u).count())
    }

    /// Regression-adjusted means and standard errors, given the control means.
    #[must_use]
    pub(crate) fn controlled(&self, control_means: [f64; X]) -> [(f64, f64); Y] {
        let (slopes, used) = self.slopes();
        let mut out = [(0.0, 0.0); Y];
        for (j, slot) in out.iter_mut().enumerate() {
            let (mut mean, mut residual) = (self.mean_y[j], self.yy[j]);
            for (k, slope) in slopes.iter().enumerate() {
                mean -= slope[j] * (self.mean_x[k] - control_means[k]);
                residual -= slope[j] * self.xy[k][j];
            }
            *slot = (mean, standard_error(residual.max(0.0), self.n, 1.0 + count(used)));
        }
        out
    }
}

fn standard_error(sum_squares: f64, n: f64, used: f64) -> f64 {
    if n <= used {
        return f64::INFINITY;
    }
    (sum_squares / ((n - used) * n)).sqrt()
}
