//! Small numeric helpers.

/// Convert a count to `f64` without loss. Counts above `u32::MAX` saturate.
#[must_use]
pub(crate) fn count(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::from(u32::MAX), f64::from)
}

/// Smallest `k` in `1..=n` with `k >= target`, or `None` when `target > n`.
///
/// The tolerance absorbs rounding such as `1000 * 0.9 = 900.0000000000001`.
#[must_use]
pub(crate) fn ceil_rank(target: f64, n: usize) -> Option<usize> {
    (1..=n).find(|&k| count(k) >= target - 1e-9)
}

/// Running means and co-moments of an estimator `y` and its control `x`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Moments {
    n: f64,
    mean_y: f64,
    mean_x: f64,
    yy: f64,
    xx: f64,
    xy: f64,
}

impl Moments {
    /// Add one observation.
    pub(crate) fn push(&mut self, y: f64, x: f64) {
        self.n += 1.0;
        let dy = y - self.mean_y;
        let dx = x - self.mean_x;
        self.mean_y += dy / self.n;
        self.mean_x += dx / self.n;
        self.yy += dy * (y - self.mean_y);
        self.xx += dx * (x - self.mean_x);
        self.xy += dx * (y - self.mean_y);
    }

    /// Combine two disjoint samples.
    #[must_use]
    pub(crate) fn merge(self, other: Self) -> Self {
        let n = self.n + other.n;
        if n <= 0.0 {
            return self;
        }
        let dy = other.mean_y - self.mean_y;
        let dx = other.mean_x - self.mean_x;
        let w = self.n * other.n / n;
        Self {
            n,
            mean_y: self.mean_y + dy * other.n / n,
            mean_x: self.mean_x + dx * other.n / n,
            yy: self.yy + other.yy + dy * dy * w,
            xx: self.xx + other.xx + dx * dx * w,
            xy: self.xy + other.xy + dx * dy * w,
        }
    }

    /// Sample mean and its standard error.
    #[must_use]
    pub(crate) fn plain(&self) -> (f64, f64) {
        (self.mean_y, standard_error(self.yy, self.n, 1.0))
    }

    /// Least-squares slope of `y` on the control, when the control varies.
    #[must_use]
    pub(crate) fn slope(&self) -> Option<f64> {
        let varies = self.xx > f64::EPSILON * self.mean_x * self.mean_x * self.n;
        varies.then(|| self.xy / self.xx)
    }

    /// Regression-adjusted mean and standard error, given the control mean.
    #[must_use]
    pub(crate) fn controlled(&self, control_mean: f64) -> (f64, f64) {
        let Some(beta) = self.slope() else {
            return self.plain();
        };
        let residual = (self.yy - beta * self.xy).max(0.0);
        let mean = self.mean_y - beta * (self.mean_x - control_mean);
        (mean, standard_error(residual, self.n, 2.0))
    }
}

fn standard_error(sum_squares: f64, n: f64, used: f64) -> f64 {
    if n <= used {
        return f64::INFINITY;
    }
    (sum_squares / ((n - used) * n)).sqrt()
}
