//! Bit-exact model of the FPGA pricer.
//!
//! The hardware prices one product: an arithmetic Asian call, with the
//! geometric average as its control variate. Every value inside [`Design::run`]
//! is an integer, and the VHDL computes the same ones.
//!
//! Three choices keep the hardware small:
//!
//! - **Logs are in base 2.** The whole part of a log is then a shift, and only
//!   the fraction needs a table.
//! - **Logs are never rounded while a path grows.** One 48-bit adder holds
//!   every bit of the product.
//! - **The control's coefficient is fixed in advance.** Each path then adds one
//!   corrected payoff and its square, and the chip does no division.

mod number;
mod units;

pub use units::{
    COEFFICIENT_BITS, LOG_BITS, MANTISSA_BITS, NormalTable, OFFSET_BITS, PRICE_WHOLE_BITS,
    PowerTable, Random, uniform,
};

use self::number::{power_of_two, round_shift, to_fixed, to_float};
use crate::analytic::lognormal_call;
use crate::engine::control_slope;
use crate::error::{EngineError, in_range};
use crate::market::{Contract, Market, Payoff, Scheme, SimConfig, Variance};
use crate::parallel::map_chunks;

/// Fraction bits of the volatility of one step.
pub const SCALE_BITS: u32 = 23;
/// Fraction bits of one over the number of steps.
pub const RECIPROCAL_BITS: u32 = 16;
/// Fraction bits kept of the summed logs before they are averaged.
pub const LOG_SUM_BITS: u32 = 13;
/// Fraction bits of the control's coefficient.
pub const SLOPE_BITS: u32 = 8;
/// Most steps in a path.
pub const MAX_STEPS: u32 = 256;
/// Most paths in one lane.
pub const MAX_LANE_PATHS: u32 = 1 << 30;
/// Paths behind the control's coefficient.
const PILOT_PATHS: u32 = 4_096;

/// Fraction bits at the three points where the pipeline rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widths {
    /// Normal draws.
    pub normal: u32,
    /// Logs read by the exponential.
    pub log: u32,
    /// Prices relative to spot.
    pub price: u32,
}

impl Widths {
    /// Widths of the hardware. A draw with its sign and three whole bits fills
    /// one 18-bit multiplier input.
    pub const BUILT: Self = Self { normal: 14, log: LOG_BITS, price: 16 };

    fn validate(self) -> Result<(), EngineError> {
        in_range("normal bits", f64::from(self.normal), 3.0, 20.0, "3 to 20")?;
        in_range("log bits", f64::from(self.log), 2.0, f64::from(LOG_BITS), "2 to 26")?;
        in_range("price bits", f64::from(self.price), 2.0, 20.0, "2 to 20")?;
        Ok(())
    }
}

/// Contract as the hardware's registers hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Job {
    /// Steps in each path.
    pub steps: u32,
    /// Volatility of one step, in base-2 logs.
    pub scale: i64,
    /// Drift of one step, in base-2 logs, as precise as scale times a draw.
    pub drift: i64,
    /// One over the number of steps.
    pub reciprocal: i64,
    /// Strike times the number of steps, relative to spot.
    pub strike_sum: i64,
    /// Strike relative to spot.
    pub strike: i64,
    /// Coefficient of the control, times the number of steps.
    pub slope: i64,
}

/// Running sums of one or more lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sums {
    /// Paths simulated.
    pub paths: u32,
    /// Sum of corrected payoffs.
    pub total: i128,
    /// Sum of their squares.
    pub squares: i128,
}

impl Sums {
    /// Combine two lanes.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        Self {
            paths: self.paths + other.paths,
            total: self.total + other.total,
            squares: self.squares + other.squares,
        }
    }
}

/// Price from the hardware's sums.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HardwarePrice {
    /// Discounted price estimate.
    pub price: f64,
    /// Standard error of `price`.
    pub std_error: f64,
}

/// A contract prepared for the hardware.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    /// Registers to write.
    pub job: Job,
    /// Exact mean of what the slope multiplies, in units of spot.
    control_mean: f64,
    /// Discounted spot.
    discounted_spot: f64,
    widths: Widths,
}

impl Plan {
    /// Prepare an arithmetic Asian call observed at `steps` equal dates.
    ///
    /// # Errors
    /// Returns [`EngineError`] for another payoff, invalid inputs, too many
    /// steps, or a market so volatile that prices would leave the hardware's
    /// range.
    pub fn new(
        market: &Market,
        contract: &Contract,
        steps: u32,
        widths: Widths,
    ) -> Result<Self, EngineError> {
        contract.validate(market)?;
        widths.validate()?;
        in_range("steps", f64::from(steps), 1.0, f64::from(MAX_STEPS), "1 to 256")?;
        if contract.payoff != Payoff::AsianArithmeticCall {
            return Err(EngineError::Unsupported("hardware pricing of this payoff"));
        }
        let (m, dt) = (f64::from(steps), contract.maturity / f64::from(steps));
        let in_logs = std::f64::consts::LOG2_E;
        let scale = market.vol * dt.sqrt() * in_logs;
        let drift = (market.rate - 0.5 * market.vol * market.vol) * dt * in_logs;
        let reach = (drift * m).abs() + 6.0 * scale * m.sqrt();
        let strike = contract.strike / market.spot;
        let most = power_of_two(PRICE_WHOLE_BITS);
        if reach > f64::from(PRICE_WHOLE_BITS) || strike >= most || scale >= 2.0 {
            return Err(EngineError::Unsupported("market outside the hardware's range"));
        }
        let slope = control_slope(market, contract, &pilot(steps))?;
        let job = Job {
            steps,
            scale: to_fixed(scale, SCALE_BITS),
            drift: to_fixed(drift, SCALE_BITS + widths.normal),
            reciprocal: to_fixed(1.0 / m, RECIPROCAL_BITS),
            strike_sum: to_fixed(strike * m, widths.price),
            strike: to_fixed(strike, widths.price),
            slope: to_fixed(slope * m, SLOPE_BITS).clamp(0, (1 << 17) - 1),
        };
        let discounted_spot = contract.discount(market) * market.spot;
        Ok(Self { control_mean: control_mean(&job, widths), job, discounted_spot, widths })
    }

    /// Turn the hardware's sums into a price.
    #[must_use]
    pub fn price(&self, sums: &Sums) -> HardwarePrice {
        let paths = f64::from(sums.paths);
        let mean = to_float(sums.total, self.widths.price) / paths;
        let squares = to_float(sums.squares, 2 * self.widths.price) / paths;
        // One path says nothing about the spread, so its error is infinite.
        let variance = if sums.paths > 1 {
            (squares - mean * mean).max(0.0) / (paths - 1.0)
        } else {
            f64::INFINITY
        };
        let unit = self.discounted_spot / f64::from(self.job.steps);
        HardwarePrice {
            price: unit * (mean + self.control_mean),
            std_error: unit * variance.sqrt(),
        }
    }
}

/// Run that fits the control's coefficient.
fn pilot(steps: u32) -> SimConfig {
    let variance = Variance { antithetic: false, control: true };
    SimConfig { paths: PILOT_PATHS, steps, seed: 1, scheme: Scheme::Exact, variance }
}

/// Exact mean of slope times control, for the registers as rounded. Rounding
/// them changes the control, but not how well its mean is known.
fn control_mean(job: &Job, widths: Widths) -> f64 {
    let m = f64::from(job.steps);
    let real = |value: i64, fraction: u32| to_float(i128::from(value), fraction);
    let natural = real(job.reciprocal, RECIPROCAL_BITS) * std::f64::consts::LN_2;
    let mean = natural * real(job.drift, SCALE_BITS + widths.normal) * 0.5 * m * (m + 1.0);
    let spread = (m * (m + 1.0) * (2.0 * m + 1.0) / 6.0).sqrt();
    let sd = natural * real(job.scale, SCALE_BITS) * spread;
    let forward = (mean + 0.5 * sd * sd).exp();
    let strike = real(job.strike, widths.price);
    real(job.slope, SLOPE_BITS) * lognormal_call(forward, strike, sd)
}

/// The pipeline: its tables and widths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Design {
    normal: NormalTable,
    power: PowerTable,
    widths: Widths,
}

impl Design {
    /// Build the tables.
    ///
    /// # Errors
    /// Returns [`EngineError`] when a width is out of range.
    pub fn new(widths: Widths) -> Result<Self, EngineError> {
        widths.validate()?;
        Ok(Self { normal: NormalTable::new()?, power: PowerTable::new(), widths })
    }

    /// Simulate one path and return its corrected payoff.
    fn path(&self, job: &Job, random: &mut Random) -> i64 {
        let Widths { normal, log, price } = self.widths;
        let fraction = SCALE_BITS + normal;
        let (mut position, mut log_sum, mut price_sum) = (0, 0, 0);
        for _ in 0..job.steps {
            position += job.scale * self.normal.draw(random.draw(), normal) + job.drift;
            log_sum += position;
            let rounded = round_shift(position, fraction - log) << (LOG_BITS - log);
            price_sum += self.power.power(rounded, price);
        }
        // Cutting bits off here instead of rounding would shift every price by
        // about 0.00005, because the control's mean assumes no bias.
        let kept = round_shift(log_sum, fraction - LOG_SUM_BITS);
        let average = (kept * job.reciprocal) >> (LOG_SUM_BITS + RECIPROCAL_BITS - LOG_BITS);
        let control = (self.power.power(average, price) - job.strike).max(0);
        let payoff = (price_sum - job.strike_sum).max(0);
        payoff - round_shift(job.slope * control, SLOPE_BITS)
    }

    /// Simulate one lane from its starting state.
    #[must_use]
    pub fn run(&self, job: &Job, paths: u32, state: [u32; 4]) -> Sums {
        let mut random = Random::new(state);
        let mut sums = Sums { paths, ..Sums::default() };
        for _ in 0..paths {
            let value = i128::from(self.path(job, &mut random));
            sums.total += value;
            sums.squares += value * value;
        }
        sums
    }

    /// Simulate `lanes` lanes of `paths` paths each, as the hardware would.
    ///
    /// # Errors
    /// Returns [`EngineError::OutOfRange`] when a lane has no paths or too many.
    pub fn run_lanes(
        &self,
        job: &Job,
        lanes: u32,
        paths: u32,
        seed: u64,
    ) -> Result<Sums, EngineError> {
        in_range("paths", f64::from(paths), 1.0, f64::from(MAX_LANE_PATHS), "1 to 2^30")?;
        in_range("lanes", f64::from(lanes), 1.0, 1e6, "1 to 1,000,000")?;
        let chunks = map_chunks(lanes, |chunk, units| {
            let first = chunk * crate::parallel::CHUNK_UNITS;
            let run = |lane| self.run(job, paths, Random::seed(seed, first + lane));
            (0..units).map(run).fold(Sums::default(), Sums::merge)
        });
        Ok(chunks.into_iter().fold(Sums::default(), Sums::merge))
    }
}
