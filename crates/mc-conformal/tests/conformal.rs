//! Conformal quantiles and measured coverage.

mod common;

use std::thread;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::calibration::{Draw, PayoffKind, Rarity, STANDARD_BOX};
use mc_conformal::conformal::{
    conformal_quantile, lower_bound, outcome_interval, price_interval, recency_weights,
    weighted_quantile,
};
use mc_conformal::tables::{CONTRACTS, CalibrationSet, Case, GREEKS, METHODS, STEPS, settings};
use mc_conformal::{EngineError, Market, SimConfig, expected_shortfall, outcomes};

/// Four binomial standard errors around `level`, allowing for the spread that
/// a finite calibration set adds.
fn tolerance(level: f64, tests: f64, calibration: f64) -> f64 {
    4.0 * (level * (1.0 - level) * (1.0 / tests + 1.0 / calibration)).sqrt()
}

#[test]
fn quantile_uses_the_finite_sample_rank() -> TestResult {
    let scores: Vec<f64> = (1..=9_u32).rev().map(f64::from).collect();
    assert!((conformal_quantile(&scores, 0.9)? - 9.0).abs() < 1e-12);
    assert!((conformal_quantile(&scores, 0.5)? - 5.0).abs() < 1e-12);
    assert!(conformal_quantile(&scores, 0.95).is_err());
    assert!(conformal_quantile(&[], 0.5).is_err());
    assert!(conformal_quantile(&[1.0, f64::NAN], 0.5).is_err());
    assert!(conformal_quantile(&scores, 1.0).is_err());
    Ok(())
}

#[test]
fn unit_weights_recover_split_conformal() -> TestResult {
    let scores: Vec<f64> = (0..199_u32).map(|i| f64::from((i * 37) % 199)).collect();
    let weights = vec![1.0; scores.len()];
    for level in [0.5, 0.8, 0.9, 0.95] {
        let (a, b) =
            (weighted_quantile(&scores, &weights, level)?, conformal_quantile(&scores, level)?);
        assert!((a - b).abs() < 1e-12, "{level}: {a} vs {b}");
    }
    assert!(weighted_quantile(&scores, &weights[1..], 0.9).is_err());
    assert!(weighted_quantile(&[1.0], &[2.0], 0.5).is_err());
    Ok(())
}

#[test]
fn outcome_coverage_holds_only_under_the_calibrated_model() -> TestResult {
    let call = contract(PAYOFFS[0]);
    let settings = config(20_000, 1, false, false);
    let calibration = outcomes(&MARKET, &call, &settings)?;
    let interval = outcome_interval(&calibration.terminal, 0.9)?;
    let coverage = |vol: f64| -> Result<f64, EngineError> {
        let fresh = SimConfig { seed: 99, paths: 100_000, ..settings };
        let sample = outcomes(&Market { vol, ..MARKET }, &call, &fresh)?;
        let hits: f64 = sample.terminal.iter().map(|s| f64::from(interval.contains(*s))).sum();
        Ok(hits / 100_000.0)
    };
    assert!((coverage(0.2)? - 0.9).abs() < tolerance(0.9, 1e5, 2e4));
    assert!((coverage(0.3)? - 0.726).abs() < 0.015);
    assert!((coverage(0.4)? - 0.583).abs() < 0.015);
    Ok(())
}

#[test]
fn split_conformal_is_exact_on_average_with_tiny_calibration_sets() -> TestResult {
    // 19 calibration points support 90% exactly: rank 18 of 20.
    let call = contract(PAYOFFS[0]);
    let draws = outcomes(&MARKET, &call, &config(400_000, 1, false, false))?.terminal;
    let (mut hits, mut trials) = (0.0, 0.0);
    let (blocks, _) = draws.as_chunks::<20>();
    for [fresh, calibration @ ..] in blocks {
        hits += f64::from(*fresh <= conformal_quantile(calibration, 0.9)?);
        trials += 1.0;
    }
    assert!((hits / trials - 0.9).abs() < tolerance(0.9, trials, f64::INFINITY));
    Ok(())
}

/// Coverage of price intervals in every group, at low and high path counts.
fn check_prices(kind: PayoffKind, calibration: &CalibrationSet, draws: &[Draw]) -> TestResult {
    let points = [128, 2_048];
    let (_, control) = METHODS[2];
    let tables = calibration.price_tables(control, &points)?;
    let config = settings(kind, control, 2_048);
    let mut tallies = [[(0.0, 0.0); 2]; 3];
    for draw in draws {
        let group = group_of(draw);
        for (slot, run) in draw.estimate(&config, &points)?.iter().enumerate() {
            let interval = price_interval(run, tables[group][slot][1]);
            tallies[group][slot].0 += f64::from(interval.contains(draw.truth));
            tallies[group][slot].1 += 1.0;
        }
    }
    for (group, (hits, trials)) in tallies.iter().flatten().enumerate() {
        let (coverage, allowed) = (hits / trials, tolerance(0.9, *trials, 499.0));
        assert!((coverage - 0.9).abs() < allowed, "{kind:?} {group}: {coverage} of {trials}");
    }
    Ok(())
}

/// Coverage of each Greek's intervals, where normal intervals fall short.
fn check_greeks(kind: PayoffKind, calibration: &CalibrationSet, draws: &[Draw]) -> TestResult {
    let paths = 512;
    let tables = calibration.greek_tables(false, &[paths])?;
    let config = settings(kind, METHODS[0].1, paths);
    let (mut hits, mut trials) = ([0.0; 3], 0.0);
    for draw in draws {
        let case = Case::new(*draw, config.steps)?;
        let run = draw.greeks(&config, &[paths])?[0];
        for (slot, greek) in [run.delta, run.gamma, run.vega].iter().enumerate() {
            let interval = greek.calibrated_interval(tables[slot][group_of(draw)][0][1]);
            hits[slot] += f64::from(interval.contains(case.greeks[slot]));
        }
        trials += 1.0;
    }
    for (name, hit) in GREEKS.iter().zip(hits) {
        let (coverage, allowed) = (hit / trials, tolerance(0.9, trials, 499.0));
        assert!((coverage - 0.9).abs() < allowed, "{kind:?} {name}: {coverage}");
    }
    Ok(())
}

fn group_of(draw: &Draw) -> usize {
    Rarity::ALL.iter().position(|group| *group == draw.rarity()).unwrap_or(0)
}

#[test]
fn calibrated_intervals_cover_new_contracts() -> TestResult {
    assert_eq!(CONTRACTS, 499);
    let check = |kind: PayoffKind| {
        let steps = kind.monitoring_steps(STEPS);
        let draws = (0..1_200)
            .map(|index| STANDARD_BOX.draw(kind, steps, 2, index))
            .collect::<Result<Vec<_>, _>>()?;
        let calibration = CalibrationSet::new(kind)?;
        check_prices(kind, &calibration, &draws)?;
        check_greeks(kind, &calibration, &draws)
    };
    thread::scope(|scope| {
        let workers = PayoffKind::ALL.map(|kind| scope.spawn(move || check(kind)));
        for worker in workers {
            worker.join().map_err(|_| EngineError::Unsupported("coverage, as shown above"))??;
        }
        Ok(())
    })
}

#[test]
fn recency_weighting_recovers_coverage_after_a_regime_shift() -> TestResult {
    let call = contract(PAYOFFS[0]);
    let settings = config(3_000, 1, false, false);
    let quiet = outcomes(&MARKET, &call, &settings)?.terminal;
    let wild = outcomes(&Market { vol: 0.4, ..MARKET }, &call, &SimConfig { seed: 5, ..settings })?;
    let scores: Vec<f64> =
        quiet.iter().chain(&wild.terminal).map(|s| (s / 100.0).ln().abs()).collect();
    let (mut equal, mut recent, mut trials) = (0.0, 0.0, 0.0);
    for now in (3_500..6_000).step_by(5) {
        let window = &scores[now - 1_000..now];
        let weights = recency_weights(window.len(), 100.0)?;
        equal += f64::from(scores[now] <= conformal_quantile(&scores[..now], 0.9)?);
        recent += f64::from(scores[now] <= weighted_quantile(window, &weights, 0.9)?);
        trials += 1.0;
    }
    let (equal, recent) = (equal / trials, recent / trials);
    assert!(equal < 0.84, "equal weights should undercover, got {equal}");
    assert!((recent - 0.9).abs() < 0.05, "recency weights gave {recent}");
    Ok(())
}

#[test]
fn risk_measures_are_ordered() -> TestResult {
    let call = contract(PAYOFFS[0]);
    let sample = outcomes(&MARKET, &call, &config(50_000, 1, false, false))?.terminal;
    let var = 100.0 - lower_bound(&sample, 0.95)?;
    let shortfall = expected_shortfall(&sample, 100.0, 0.05)?;
    // Exact 5% quantile: 100 * exp(0.03 - 1.644854 * 0.2).
    assert!((var - 25.843).abs() < 0.5, "var {var}");
    assert!(shortfall > var);
    assert!(expected_shortfall(&[], 100.0, 0.05).is_err());
    Ok(())
}
