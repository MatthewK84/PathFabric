//! The misspecification experiments behave as documented.

use pathfabric::conformal::{recency_weights, weighted_quantile};
use pathfabric::experiments::{
    RegimeShift, covered, misspecification_curve, random_vol_curve, regime_shift_coverage,
};
use pathfabric::heston::Heston;
use pathfabric::{EngineError, Market};

type TestResult = Result<(), EngineError>;

const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };

const SHIFT: RegimeShift = RegimeShift {
    length: 1_200,
    shift_at: 600,
    start: 400,
    stride: 20,
    multiple: 2.0,
    half_life: 80.0,
    replicates: 2_000,
};

#[test]
fn covered_agrees_with_weighted_quantile() -> TestResult {
    let past: Vec<f64> = (0..300_u32).map(|i| f64::from((i * 113) % 300)).collect();
    let weights = recency_weights(past.len(), 80.0)?;
    for level in [0.5, 0.8, 0.9, 0.95] {
        let q = weighted_quantile(&past, &weights, level)?;
        for fresh in past.iter().map(|s| s + 0.5).chain(past.iter().copied()) {
            assert_eq!(covered(&past, &weights, fresh, level), fresh <= q, "{fresh} vs {q}");
        }
    }
    Ok(())
}

#[test]
fn coverage_falls_as_actual_volatility_rises() -> TestResult {
    let curve = misspecification_curve(&MARKET, 1.0, 0.9, &[0.5, 1.0, 1.5, 2.0], 4)?;
    assert!((curve[1].coverage - 0.9).abs() < 0.015);
    assert!(curve.windows(2).all(|w| w[1].coverage < w[0].coverage));
    assert!(curve[3].coverage < 0.62);
    Ok(())
}

#[test]
fn random_volatility_hides_missed_losses() -> TestResult {
    let truth = Heston {
        spot: 100.0,
        rate: 0.05,
        variance: 0.04,
        long_variance: 0.04,
        reversion: 2.0,
        vol_of_vol: 0.0,
        correlation: -0.7,
    };
    let curve = |level| random_vol_curve(&MARKET, &truth, 1.0, level, &[0.0, 1.0], 5);
    let (usual, strict) = (curve(0.9)?, curve(0.99)?);
    assert!((usual[0].coverage - 0.9).abs() < 0.005);
    assert!(usual[1].coverage > 0.91, "{:?}", usual[1]);
    assert!(strict[1].below > 5.0 * strict[0].below, "{:?}", strict[1]);
    assert!(strict[1].above < 2.0 * strict[0].above, "{:?}", strict[1]);
    Ok(())
}

#[test]
fn recency_weights_recover_and_equal_weights_do_not() -> TestResult {
    let track = regime_shift_coverage(&SHIFT, 0.9, 8)?;
    let before: Vec<_> = track.iter().filter(|p| p.time < 600).collect();
    for point in &before {
        assert!((point.equal - 0.9).abs() < 0.035, "{point:?}");
    }
    let Some(last) = track.last() else { return Ok(()) };
    assert!(last.equal < 0.87, "{last:?}");
    assert!((last.recent - 0.9).abs() < 0.03, "{last:?}");
    Ok(())
}

#[test]
fn bad_schedules_return_errors() {
    for bad in [RegimeShift { stride: 0, ..SHIFT }, RegimeShift { start: 1_200, ..SHIFT }] {
        assert!(regime_shift_coverage(&bad, 0.9, 1).is_err());
    }
    assert!(regime_shift_coverage(&SHIFT, 1.5, 1).is_err());
}
