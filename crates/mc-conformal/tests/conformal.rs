//! Conformal quantiles and measured coverage.

mod common;

use common::{MARKET, PAYOFFS, TestResult, config, contract};
use mc_conformal::calibration::{PayoffKind, run_trial};
use mc_conformal::conformal::{
    conformal_quantile, lower_bound, outcome_interval, price_interval, recency_weights,
    weighted_quantile,
};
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

#[test]
fn price_intervals_cover_the_true_price_for_new_contracts() -> TestResult {
    let points = [128, 2_048];
    for kind in PayoffKind::ALL {
        let settings = config(2_048, 12, false, true);
        let run = |seed: u64, n: u32| {
            (0..n)
                .map(|i| run_trial(kind, &settings, &points, seed, i))
                .collect::<Result<Vec<_>, _>>()
        };
        let (calibration, held_out) = (run(1, 999)?, run(2, 1_500)?);
        for (slot, paths) in points.iter().enumerate() {
            let scores: Vec<f64> =
                calibration.iter().map(|t| t.estimates[slot].score(t.truth)).collect();
            let q = conformal_quantile(&scores, 0.9)?;
            let hit = |t: &mc_conformal::calibration::Trial| {
                price_interval(&t.estimates[slot], q).contains(t.truth)
            };
            let coverage = held_out.iter().map(|t| f64::from(hit(t))).sum::<f64>() / 1_500.0;
            let gap = (coverage - 0.9).abs();
            assert!(gap < tolerance(0.9, 1_500.0, 999.0), "{kind:?} {paths}: {coverage}");
        }
    }
    Ok(())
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
