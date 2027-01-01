//! Prices against closed forms and deterministic references.

mod common;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::analytic::{black_scholes_call, norm_cdf, norm_quantile};
use mc_conformal::calibration::{PayoffKind, STANDARD_BOX, run_trial};
use mc_conformal::{
    Contract, EngineError, Market, Payoff, Scheme, SimConfig, price, price_series, reference_price,
};

#[test]
fn black_scholes_matches_published_value() {
    // Hull's standard example, S=42, K=40, r=10%, vol=20%, T=0.5.
    let market = Market { spot: 42.0, rate: 0.1, vol: 0.2 };
    assert!((black_scholes_call(&market, 40.0, 0.5) - 4.759_422).abs() < 1e-5);
}

#[test]
fn normal_quantile_inverts_cdf() -> TestResult {
    for p in [0.001, 0.05, 0.5, 0.9, 0.975] {
        assert!((norm_cdf(norm_quantile(p)?) - p).abs() < 1e-12);
    }
    assert!((norm_quantile(0.975)? - 1.959_963_985).abs() < 1e-8);
    Ok(())
}

#[test]
fn references_reduce_to_black_scholes() -> TestResult {
    let exact = black_scholes_call(&MARKET, 100.0, 1.0);
    for steps in [1, 2, 50] {
        let far = contract(Payoff::UpAndOutCall { barrier: 2_000.0 });
        let value = reference_price(&MARKET, &far, steps)?;
        assert!((value - exact).abs() < 1e-6, "steps {steps}: {value} vs {exact}");
    }
    let single = reference_price(&MARKET, &contract(Payoff::AsianArithmeticCall), 1)?;
    assert!((single - exact).abs() < 1e-12);
    Ok(())
}

/// Reiner-Rubinstein price of a continuously monitored up-and-out call.
fn continuous_up_and_out(market: &Market, strike: f64, maturity: f64, barrier: f64) -> f64 {
    let sd = market.vol * maturity.sqrt();
    let lambda = market.rate / (market.vol * market.vol) + 0.5;
    let (spot, pv) = (market.spot, strike * (-market.rate * maturity).exp());
    let x = (spot / barrier).ln() / sd + lambda * sd;
    let y = (barrier * barrier / (spot * strike)).ln() / sd + lambda * sd;
    let y1 = (barrier / spot).ln() / sd + lambda * sd;
    let ratio = barrier / spot;
    let (up, down) = (ratio.powf(2.0 * lambda), ratio.powf(2.0 * lambda - 2.0));
    let knocked_in =
        spot * norm_cdf(x) - pv * norm_cdf(x - sd) - spot * up * (norm_cdf(-y) - norm_cdf(-y1))
            + pv * down * (norm_cdf(-y + sd) - norm_cdf(-y1 + sd));
    black_scholes_call(market, strike, maturity) - knocked_in
}

#[test]
fn barrier_reference_matches_independent_quadrature() -> TestResult {
    // Gauss-Legendre induction from the raw payoff, 1,400 nodes, in NumPy.
    let value = reference_price(&MARKET, &contract(PAYOFFS[4]), 50)?;
    assert!((value - 3.821_887).abs() < 1e-5, "{value}");
    Ok(())
}

#[test]
fn barrier_reference_converges_to_shifted_continuous_formula() -> TestResult {
    // Broadie-Glasserman-Kou: discrete monitoring acts like a higher barrier.
    // The formula is approximate, with error that shrinks as 1 / steps.
    for steps in [50_u32, 250, 1_000] {
        let dt = 1.0 / f64::from(steps);
        let shifted = 130.0 * (0.582_597 * MARKET.vol * dt.sqrt()).exp();
        let approx = continuous_up_and_out(&MARKET, 100.0, 1.0, shifted);
        let exact = reference_price(&MARKET, &contract(PAYOFFS[4]), steps)?;
        assert!((approx - exact).abs() < 2.0 * dt, "steps {steps}: {approx} vs {exact}");
    }
    Ok(())
}

#[test]
fn simulation_matches_reference_for_every_payoff_and_method() -> TestResult {
    for payoff in PAYOFFS {
        let truth = reference_price(&MARKET, &contract(payoff), 50)?;
        for (antithetic, control) in [(false, false), (true, false), (false, true), (true, true)] {
            let settings = config(400_000, 50, antithetic, control);
            let estimate = price(&MARKET, &contract(payoff), &settings)?;
            let z = (estimate.price - truth) / estimate.std_error;
            assert!(z.abs() < 4.0, "{payoff:?} {antithetic} {control}: z = {z}");
        }
    }
    Ok(())
}

#[test]
fn control_variates_cut_the_standard_error() -> TestResult {
    for payoff in PAYOFFS {
        let plain = price(&MARKET, &contract(payoff), &config(50_000, 50, false, false))?;
        let reduced = price(&MARKET, &contract(payoff), &config(50_000, 50, false, true))?;
        assert!(reduced.std_error < plain.std_error, "{payoff:?}");
    }
    let plain = price(&MARKET, &contract(PAYOFFS[2]), &config(50_000, 50, false, false))?;
    let reduced = price(&MARKET, &contract(PAYOFFS[2]), &config(50_000, 50, false, true))?;
    assert!(plain.std_error / reduced.std_error > 20.0);
    Ok(())
}

#[test]
fn euler_bias_shrinks_with_step_size() -> TestResult {
    // High rate and vol make the coarse-step bias large relative to noise.
    let market = Market { spot: 100.0, rate: 0.3, vol: 0.5 };
    let exact = black_scholes_call(&market, 100.0, 1.0);
    let error = |steps: u32| -> Result<(f64, f64), EngineError> {
        let settings = SimConfig { scheme: Scheme::Euler, ..config(1_000_000, steps, true, false) };
        let estimate = price(&market, &contract(Payoff::EuropeanCall), &settings)?;
        Ok(((estimate.price - exact).abs(), estimate.std_error))
    };
    let (coarse, coarse_se) = error(2)?;
    let (fine, fine_se) = error(64)?;
    assert!(coarse > 10.0 * coarse_se, "coarse bias {coarse}, se {coarse_se}");
    assert!(fine < coarse / 5.0, "fine {fine} (se {fine_se}), coarse {coarse}");
    Ok(())
}

#[test]
fn results_do_not_depend_on_thread_count() -> TestResult {
    let run = || price(&MARKET, &contract(PAYOFFS[2]), &config(20_000, 50, true, true));
    let many = run()?;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build();
    let Ok(pool) = pool else {
        return Err(EngineError::Unsupported("test thread pool"));
    };
    assert_eq!(many, pool.install(run)?);
    Ok(())
}

#[test]
fn series_checkpoints_equal_separate_runs() -> TestResult {
    let settings = config(4_096, 50, true, true);
    let points = [128, 1_024, 4_096];
    let series = price_series(&MARKET, &contract(PAYOFFS[0]), &settings, &points)?;
    assert_eq!(series.len(), points.len());
    for (estimate, paths) in series.iter().zip(points) {
        let alone = price(&MARKET, &contract(PAYOFFS[0]), &SimConfig { paths, ..settings })?;
        assert_eq!(*estimate, alone);
    }
    Ok(())
}

#[test]
fn bad_inputs_return_errors() {
    let good = config(1_000, 10, true, true);
    let call = contract(Payoff::EuropeanCall);
    for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0] {
        assert!(price(&Market { spot: bad, ..MARKET }, &call, &good).is_err());
        assert!(price(&Market { vol: bad, ..MARKET }, &call, &good).is_err());
        assert!(price(&MARKET, &Contract { strike: bad, ..call }, &good).is_err());
        assert!(price(&MARKET, &Contract { maturity: bad, ..call }, &good).is_err());
        assert!(reference_price(&MARKET, &Contract { maturity: bad, ..call }, 10).is_err());
    }
    for barrier in [99.0, 100.0, f64::NAN, f64::INFINITY] {
        assert!(price(&MARKET, &contract(Payoff::UpAndOutCall { barrier }), &good).is_err());
    }
    for (paths, steps) in [(0, 10), (1_001, 10), (1_000, 0), (1_000, 10_001)] {
        assert!(price(&MARKET, &call, &SimConfig { paths, steps, ..good }).is_err());
    }
    assert!(price(&MARKET, &call, &SimConfig { scheme: Scheme::Euler, ..good }).is_err());
    assert!(reference_price(&MARKET, &call, 0).is_err());
}

fn up_and_out(barrier: f64) -> Payoff {
    Payoff::UpAndOutCall { barrier }
}

/// Barrier distance in standard deviations of the log price at expiry.
fn distance(market: &Market, contract: &Contract, barrier: f64) -> f64 {
    let base = market.spot.max(contract.strike);
    (barrier / base).ln() / (market.vol * contract.maturity.sqrt())
}

#[test]
fn prices_match_the_reference_at_every_distance() -> TestResult {
    for barrier in [102.0, 110.0, 130.0, 145.0, 150.0, 180.0, 220.0] {
        let contract = contract(up_and_out(barrier));
        let truth = reference_price(&MARKET, &contract, 50)?;
        for antithetic in [false, true] {
            let run = price(&MARKET, &contract, &config(200_000, 50, antithetic, true))?;
            let allowed = 4.0 * run.std_error + 1e-7;
            assert!((run.price - truth).abs() < allowed, "{barrier}: {run:?} vs {truth}");
        }
    }
    Ok(())
}

#[test]
fn small_runs_see_the_risk_of_a_far_barrier() -> TestResult {
    // Fewer than one path in 500 knocks out here, so 128 plain paths often see none.
    let contract = contract(up_and_out(200.0));
    let truth = reference_price(&MARKET, &contract, 50)?;
    let loss = black_scholes_call(&MARKET, 100.0, 1.0) - truth;
    for seed in 0..50 {
        let run = price(&MARKET, &contract, &SimConfig { seed, ..config(128, 50, false, true) })?;
        assert!(run.std_error > 0.01 * loss, "seed {seed}: no error reported, {run:?}");
        assert!((run.price - truth).abs() < 0.6 * loss, "seed {seed}: {run:?} vs {truth}");
    }
    Ok(())
}

#[test]
fn an_unreachable_barrier_gives_the_european_price() -> TestResult {
    let european = black_scholes_call(&MARKET, 100.0, 1.0);
    let run = price(&MARKET, &contract(up_and_out(10_000.0)), &config(128, 50, true, true))?;
    assert!((run.price - european).abs() < 1e-9, "{run:?} vs {european}");
    Ok(())
}

#[test]
fn prices_scale_with_the_currency_unit() -> TestResult {
    for payoff_scale in [1e-4, 1e4] {
        for control in [false, true] {
            let settings = config(1_024, 50, false, control);
            let base = price(&MARKET, &contract(up_and_out(130.0)), &settings)?;
            let market = Market { spot: 100.0 * payoff_scale, ..MARKET };
            let payoff = up_and_out(130.0 * payoff_scale);
            let contract = Contract { payoff, strike: 100.0 * payoff_scale, maturity: 1.0 };
            let scaled = price(&market, &contract, &settings)?;
            let ratio = scaled.price / (base.price * payoff_scale);
            assert!((ratio - 1.0).abs() < 1e-9, "{payoff_scale} {control}: {ratio}");
        }
    }
    Ok(())
}

#[test]
fn normal_intervals_cover_far_barriers() -> TestResult {
    let settings = config(512, 50, false, true);
    let (mut hits, mut trials) = (0.0, 0.0);
    for index in 0..1_500 {
        let draw = STANDARD_BOX.draw(PayoffKind::UpAndOutCall, 50, 77, index)?;
        let Payoff::UpAndOutCall { barrier } = draw.contract.payoff else {
            return Err(EngineError::Unsupported("unexpected payoff"));
        };
        if distance(&draw.market, &draw.contract, barrier) <= 2.0 {
            continue;
        }
        let trial = run_trial(PayoffKind::UpAndOutCall, &settings, &[512], 77, index)?;
        hits += f64::from(trial.estimates[0].normal_interval(0.9)?.contains(trial.truth));
        trials += 1.0;
    }
    // Before steering, this was about 31%.
    assert!(trials > 250.0, "only {trials} far contracts");
    assert!(hits / trials > 0.82, "coverage {}", hits / trials);
    Ok(())
}
