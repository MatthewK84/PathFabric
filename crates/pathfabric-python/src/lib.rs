//! Python bindings. Every simulation releases the interpreter lock.

use numpy::{IntoPyArray, PyArray1, PyArray2, PyArrayMethods};
use pathfabric::calibration::{Draw, PayoffKind, Rarity, STANDARD_BOX};
use pathfabric::conformal;
use pathfabric::{self as engine, EngineError, Interval, Measured, Scheme, Variance};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// Lower and upper end.
type Ends = (f64, f64);
/// One `NumPy` value per path.
type Column<'py> = Bound<'py, PyArray1<f64>>;

fn refuse(error: &EngineError) -> PyErr {
    PyValueError::new_err(error.to_string())
}

fn ends(interval: Interval) -> Ends {
    (interval.lower, interval.upper)
}

/// Run an engine call without the interpreter lock.
fn run<T: Send>(
    py: Python<'_>,
    work: impl FnOnce() -> Result<T, EngineError> + Send,
) -> PyResult<T> {
    py.detach(work).map_err(|error| refuse(&error))
}

fn kind_of(payoff: &str) -> PyResult<PayoffKind> {
    PayoffKind::ALL.into_iter().find(|kind| kind.id() == payoff).ok_or_else(|| {
        let names: Vec<&str> = PayoffKind::ALL.iter().map(|kind| kind.id()).collect();
        PyValueError::new_err(format!("payoff is {payoff:?}; expected one of {}", names.join(", ")))
    })
}

/// Market state for one asset with constant rate and volatility.
#[pyclass(frozen, get_all, from_py_object, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct Market {
    spot: f64,
    rate: f64,
    vol: f64,
}

#[pymethods]
impl Market {
    #[new]
    #[pyo3(signature = (spot, rate, vol))]
    fn new(spot: f64, rate: f64, vol: f64) -> PyResult<Self> {
        let market = Self { spot, rate, vol };
        market.inner().validate().map_err(|error| refuse(&error))?;
        Ok(market)
    }

    fn __repr__(&self) -> String {
        format!("Market(spot={}, rate={}, vol={})", self.spot, self.rate, self.vol)
    }
}

impl Market {
    fn inner(&self) -> engine::Market {
        engine::Market { spot: self.spot, rate: self.rate, vol: self.vol }
    }
}

/// Contract terms. Averages and barriers are observed at the time steps only.
#[pyclass(frozen, from_py_object, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct Contract {
    kind: PayoffKind,
    #[pyo3(get)]
    strike: f64,
    #[pyo3(get)]
    maturity: f64,
    #[pyo3(get)]
    barrier: Option<f64>,
}

#[pymethods]
impl Contract {
    #[new]
    #[pyo3(signature = (payoff, strike, maturity, barrier = None))]
    fn new(payoff: &str, strike: f64, maturity: f64, barrier: Option<f64>) -> PyResult<Self> {
        let kind = kind_of(payoff)?;
        if (kind == PayoffKind::UpAndOutCall) != barrier.is_some() {
            return Err(PyValueError::new_err("up_and_out_call needs a barrier, and only it does"));
        }
        Ok(Self { kind, strike, maturity, barrier })
    }

    /// Name of the payoff.
    #[getter]
    fn payoff(&self) -> &'static str {
        self.kind.id()
    }

    fn __repr__(&self) -> String {
        let barrier = self.barrier.map_or(String::new(), |level| format!(", barrier={level}"));
        let (payoff, strike, maturity) = (self.kind.id(), self.strike, self.maturity);
        format!("Contract('{payoff}', strike={strike}, maturity={maturity}{barrier})")
    }
}

impl Contract {
    fn inner(&self) -> engine::Contract {
        // A missing barrier belongs to a payoff that never reads it.
        let payoff = self.kind.payoff(self.barrier.unwrap_or(f64::NAN));
        engine::Contract { payoff, strike: self.strike, maturity: self.maturity }
    }
}

/// Simulation settings. Equal settings give equal results on every machine.
#[pyclass(frozen, get_all, from_py_object, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct Simulation {
    paths: u32,
    steps: u32,
    seed: u64,
    antithetic: bool,
    control: bool,
}

#[pymethods]
impl Simulation {
    #[new]
    #[pyo3(signature = (paths = 65_536, steps = 50, seed = 0, *, antithetic = false, control = true))]
    fn new(paths: u32, steps: u32, seed: u64, antithetic: bool, control: bool) -> PyResult<Self> {
        let simulation = Self { paths, steps, seed, antithetic, control };
        simulation.inner().validate().map_err(|error| refuse(&error))?;
        Ok(simulation)
    }

    fn __repr__(&self) -> String {
        let Self { paths, steps, seed, .. } = self;
        let word = |on: bool| if on { "True" } else { "False" };
        let (antithetic, control) = (word(self.antithetic), word(self.control));
        format!(
            "Simulation(paths={paths}, steps={steps}, seed={seed}, \
             antithetic={antithetic}, control={control})"
        )
    }
}

impl Simulation {
    fn inner(&self) -> engine::SimConfig {
        engine::SimConfig {
            paths: self.paths,
            steps: self.steps,
            seed: self.seed,
            scheme: Scheme::Exact,
            variance: Variance { antithetic: self.antithetic, control: self.control },
        }
    }
}

/// An estimate with its sampling error.
#[pyclass(frozen, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct Estimate(Measured);

#[pymethods]
impl Estimate {
    /// Point estimate.
    #[getter]
    fn value(&self) -> f64 {
        self.0.value
    }

    /// Standard error.
    #[getter]
    fn std_error(&self) -> f64 {
        self.0.std_error
    }

    /// Interval from the normal approximation.
    #[pyo3(signature = (level = 0.9))]
    fn normal_interval(&self, level: f64) -> PyResult<Ends> {
        self.0.normal_interval(level).map(ends).map_err(|error| refuse(&error))
    }

    /// Interval from a quantile of scores on similar contracts.
    fn calibrated_interval(&self, quantile: f64) -> Ends {
        ends(self.0.calibrated_interval(quantile))
    }

    /// Conformal score against a known value.
    fn score(&self, truth: f64) -> f64 {
        self.0.score(truth)
    }

    fn __repr__(&self) -> String {
        format!("Estimate(value={}, std_error={})", self.0.value, self.0.std_error)
    }
}

/// Delta, gamma and vega.
#[pyclass(frozen, get_all, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct Greeks {
    delta: Estimate,
    gamma: Estimate,
    vega: Estimate,
}

/// A contract drawn at random, with its price free of sampling noise.
#[pyclass(frozen, module = "pathfabric")]
#[derive(Debug, Clone, Copy)]
struct RandomContract {
    draw: Draw,
    kind: PayoffKind,
}

#[pymethods]
impl RandomContract {
    /// Market state.
    #[getter]
    fn market(&self) -> Market {
        let engine::Market { spot, rate, vol } = self.draw.market;
        Market { spot, rate, vol }
    }

    /// Contract terms.
    #[getter]
    fn contract(&self) -> Contract {
        let engine::Contract { payoff, strike, maturity } = self.draw.contract;
        let barrier = match payoff {
            engine::Payoff::UpAndOutCall { barrier } => Some(barrier),
            _ => None,
        };
        Contract { kind: self.kind, strike, maturity, barrier }
    }

    /// Reference price.
    #[getter]
    fn truth(&self) -> f64 {
        self.draw.truth
    }

    /// Calibration group: common, uncommon or rare.
    #[getter]
    fn group(&self) -> &'static str {
        Rarity::of(&self.draw.market, &self.draw.contract).id()
    }

    /// Price the contract with a seed of its own, at each number of paths.
    #[pyo3(signature = (paths, *, antithetic = false, control = true))]
    fn estimate(
        &self,
        py: Python<'_>,
        paths: Vec<u32>,
        antithetic: bool,
        control: bool,
    ) -> PyResult<Vec<Estimate>> {
        let most = paths.iter().copied().max().unwrap_or(0);
        let variance = Variance { antithetic, control };
        let config = engine::tables::settings(self.kind, variance, most);
        let draw = self.draw;
        let series = run(py, move || draw.estimate(&config, &paths))?;
        Ok(series.iter().map(|estimate| Estimate(estimate.measured())).collect())
    }
}

/// Price a contract by simulation.
#[pyfunction]
fn price(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    simulation: Simulation,
) -> PyResult<Estimate> {
    let (market, contract, config) = (market.inner(), contract.inner(), simulation.inner());
    run(py, || engine::price(&market, &contract, &config)).map(|found| Estimate(found.measured()))
}

/// Estimate delta, gamma and vega by simulation.
#[pyfunction]
fn greeks(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    simulation: Simulation,
) -> PyResult<Greeks> {
    let (market, contract, config) = (market.inner(), contract.inner(), simulation.inner());
    let found = run(py, || engine::greeks(&market, &contract, &config))?;
    Ok(Greeks {
        delta: Estimate(found.delta),
        gamma: Estimate(found.gamma),
        vega: Estimate(found.vega),
    })
}

/// Price without sampling noise, from a closed form or quadrature.
#[pyfunction]
#[pyo3(signature = (market, contract, steps = 50))]
fn reference_price(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    steps: u32,
) -> PyResult<f64> {
    let (market, contract) = (market.inner(), contract.inner());
    run(py, || engine::reference_price(&market, &contract, steps))
}

/// Delta, gamma and vega without sampling noise.
#[pyfunction]
#[pyo3(signature = (market, contract, steps = 50))]
fn reference_greeks(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    steps: u32,
) -> PyResult<(f64, f64, f64)> {
    let (market, contract) = (market.inner(), contract.inner());
    run(py, || engine::reference_greeks(&market, &contract, steps)).map(Into::into)
}

/// Final prices and discounted payoffs, one of each per path.
#[pyfunction]
fn outcomes(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    simulation: Simulation,
) -> PyResult<(Column<'_>, Column<'_>)> {
    let (market, contract, config) = (market.inner(), contract.inner(), simulation.inner());
    let found = run(py, || engine::outcomes(&market, &contract, &config))?;
    Ok((found.terminal.into_pyarray(py), found.payoff.into_pyarray(py)))
}

/// Simulated prices, one path per row, starting at spot.
#[pyfunction]
#[pyo3(signature = (market, contract, simulation, count = 100))]
fn sample_paths(
    py: Python<'_>,
    market: Market,
    contract: Contract,
    simulation: Simulation,
    count: u32,
) -> PyResult<Bound<'_, PyArray2<f64>>> {
    let (market, contract, config) = (market.inner(), contract.inner(), simulation.inner());
    let rows = run(py, || engine::sample_paths(&market, &contract, &config, count))?;
    PyArray2::from_vec2(py, &rows).map_err(|error| PyValueError::new_err(error.to_string()))
}

/// The smallest score that covers `level` of them, corrected for sample size.
#[pyfunction]
fn conformal_quantile(scores: &Bound<'_, PyArray1<f64>>, level: f64) -> PyResult<f64> {
    let scores: Vec<f64> = scores.readonly().as_array().iter().copied().collect();
    conformal::conformal_quantile(&scores, level).map_err(|error| refuse(&error))
}

/// Draw contract number `index` of a payoff from the published range.
#[pyfunction]
fn random_contract(
    py: Python<'_>,
    payoff: &str,
    seed: u64,
    index: u32,
) -> PyResult<RandomContract> {
    let kind = kind_of(payoff)?;
    let steps = kind.monitoring_steps(engine::tables::STEPS);
    let draw = run(py, || STANDARD_BOX.draw(kind, steps, seed, index))?;
    Ok(RandomContract { draw, kind })
}

#[pymodule]
mod _engine {
    #[pymodule_export]
    use super::{
        Contract, Estimate, Greeks, Market, RandomContract, Simulation, conformal_quantile, greeks,
        outcomes, price, random_contract, reference_greeks, reference_price, sample_paths,
    };
}
