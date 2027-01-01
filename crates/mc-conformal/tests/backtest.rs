//! The Value at Risk backtest, its statistical tests and the price import.

use mc_conformal::EngineError;
use mc_conformal::backtest::{
    Evaluation, Forecast, HISTORY, LEVELS, RiskMethod, Rule, Scale, WHOLE_POSITION, backtest,
    comparison_json, evaluate, published_returns, summarize, summary_json,
};
use mc_conformal::history::{DailyPrice, daily_returns, parse_prices};
use mc_conformal::hypothesis::{breach_tests, holm, score_test};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_distr::{Distribution, StandardNormal};

type TestResult = Result<(), EngineError>;

fn normal_returns(days: usize, seed: u64) -> Vec<f64> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    (0..days)
        .map(|_| {
            let z: f64 = StandardNormal.sample(&mut rng);
            0.01 * z
        })
        .collect()
}

fn assert_close(label: &str, got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() < tolerance, "{label}: got {got}, want {want}");
}

/// `breaches` evenly spaced over `days`, with the first on day `offset`.
fn spaced(days: usize, every: usize, offset: usize) -> Vec<bool> {
    (0..days).map(|day| day % every == offset).collect()
}

#[test]
fn breach_tests_match_worked_values() {
    // 10 breaches in 100 days against 5%, never on consecutive days.
    let tests = breach_tests(&spaced(100, 10, 5), 0.05);
    // Worked independently with SciPy from ratios of 4.130844 and 2.251943.
    assert_close("rate", tests.rate, 0.042_108_350, 1e-8);
    assert_close("independence", tests.independence, 0.133_446_718, 1e-8);
    assert_close("joint", tests.joint, 0.041_114_534, 1e-8);
}

#[test]
fn breach_tests_handle_empty_and_clustered_samples() {
    let none = breach_tests(&[false; 250], 0.01);
    // Kupiec's ratio for no breaches is -2 * 250 * ln(0.99).
    assert_close("no breaches", none.rate, 0.024_981_503, 1e-8);
    assert_close("no breaches, independence", none.independence, 1.0, 1e-12);
    let clustered: Vec<bool> = (0..250).map(|day| (100..112).contains(&day)).collect();
    let tests = breach_tests(&clustered, 0.05);
    assert!(tests.rate > 0.5 && tests.independence < 1e-6, "{tests:?}");
}

#[test]
fn every_method_is_calibrated_on_steady_normal_returns() -> TestResult {
    let returns = normal_returns(40_000, 11);
    for level in [0.95, 0.99] {
        for method in RiskMethod::ALL {
            let summary = summarize(&backtest(&returns, level, method)?, level);
            let rate = summary.breaches / summary.days;
            let ratio = rate / (1.0 - level);
            // Recency weights add up to about 113 effective days. A conformal 99%
            // limit is then close to the worst recent loss, so breaches are rare.
            let cautious = method.rule == Rule::Recency && level > 0.98;
            let expected = if cautious { 0.25..0.6 } else { 0.8..1.35 };
            assert!(expected.contains(&ratio), "{method:?} at {level}: {rate}");
        }
    }
    Ok(())
}

#[test]
fn limits_never_use_later_returns() -> TestResult {
    let returns = normal_returns(HISTORY + 200, 3);
    let cut = HISTORY + 100;
    let mut changed = returns.clone();
    for value in &mut changed[cut..] {
        *value = -0.9;
    }
    for method in RiskMethod::ALL {
        let before = backtest(&returns, 0.95, method)?;
        let after = backtest(&changed, 0.95, method)?;
        // The limit for day `cut` is set before that day's return is known.
        let limits = |f: &[Forecast]| -> Vec<f64> { f.iter().take(101).map(|f| f.limit).collect() };
        assert_eq!(limits(&before), limits(&after), "{method:?}");
        assert!(after[100].breached() && after[100].day == cut, "{method:?}");
    }
    Ok(())
}

#[test]
fn repeated_breaches_leave_adaptive_without_a_limit() -> TestResult {
    let mut returns = normal_returns(HISTORY, 5);
    returns.extend([-0.5, -0.6, -0.7, 0.0]);
    let forecasts = backtest(&returns, 0.99, RiskMethod::new(Scale::Raw, Rule::Adaptive))?;
    assert!(forecasts[0].limit < 0.1 && forecasts[3].limit >= WHOLE_POSITION, "{forecasts:?}");
    assert!(!forecasts[3].breached());
    Ok(())
}

#[test]
fn filtered_limits_follow_yesterdays_volatility() -> TestResult {
    // Every return is 1% up or down, so volatility is 1% and scaled losses are
    // 1 or -1. A 5% loss then lifts the variance to 0.94 * 1e-4 + 0.06 * 25e-4.
    let mut returns: Vec<f64> =
        (0..HISTORY).map(|day| if day % 2 == 0 { 0.01 } else { -0.01 }).collect();
    returns.extend([-0.05, 0.0]);
    let filtered = backtest(&returns, 0.95, RiskMethod::FILTERED_HISTORICAL)?;
    assert_close("before the loss", filtered[0].limit, 0.01, 1e-12);
    assert_close("after the loss", filtered[1].limit, 2.44e-4_f64.sqrt(), 1e-12);
    let raw = backtest(&returns, 0.95, RiskMethod::new(Scale::Raw, Rule::Historical))?;
    assert_close("raw, after the loss", raw[1].limit, 0.01, 1e-12);
    Ok(())
}

#[test]
fn no_limit_exceeds_the_whole_position() -> TestResult {
    let mut returns = normal_returns(HISTORY, 7);
    returns.extend([-0.6, 0.5, -0.5, 0.0]);
    for method in RiskMethod::ALL {
        let forecasts = backtest(&returns, 0.99, method)?;
        assert!(forecasts.iter().all(|f| f.limit <= WHOLE_POSITION), "{method:?}");
    }
    // Scaled by its own day, the first loss is 60 times volatility. Times the
    // volatility it caused, that is more than the position.
    let capped = backtest(&returns, 0.99, RiskMethod::new(Scale::Filtered, Rule::Recency))?;
    assert_close("capped", capped[3].limit, WHOLE_POSITION, 1e-12);
    Ok(())
}

#[test]
fn a_market_that_never_moves_has_finite_limits() -> TestResult {
    for method in RiskMethod::ALL {
        let forecasts = backtest(&vec![0.0; HISTORY + 2], 0.95, method)?;
        assert!(forecasts.iter().all(|f| f.limit.abs() < 1e-9), "{method:?}: {forecasts:?}");
    }
    Ok(())
}

#[test]
fn score_test_matches_statsmodels() {
    let wave = |phase: f64| move |day: u32| (f64::from(day) * 0.7 + phase).sin();
    let (steady, late) = (wave(0.0), wave(0.1));
    let first: Vec<f64> =
        (0..200).map(|d| 1.0 + steady(d) + 0.05 * f64::from(u32::from(d % 7 == 0))).collect();
    let second: Vec<f64> = (0..200).map(|d| 1.0 + 0.9 * late(d)).collect();
    let test = score_test(&first, &second);
    // OLS on a constant with 4 Newey-West lags gives the same two numbers.
    assert_close("gap", test.gap, 0.006_978_900_325, 1e-9);
    assert_close("p", test.p_value, 0.429_069_851, 1e-8);
    let reversed = score_test(&second, &first);
    assert_close("reversed gap", reversed.gap, -test.gap, 1e-15);
    assert_close("reversed p", reversed.p_value, test.p_value, 1e-15);
    assert_close("same scores", score_test(&first, &first).p_value, 1.0, 1e-15);
    assert_close("no scores", score_test(&[], &[]).p_value, 1.0, 1e-15);
}

#[test]
fn holm_matches_statsmodels() {
    let adjusted = holm(&[0.04, 0.01, 0.03, 0.2]);
    for (got, want) in adjusted.into_iter().zip([0.09, 0.04, 0.09, 0.2]) {
        assert_close("adjusted", got, want, 1e-12);
    }
    assert_eq!(holm(&[0.7, 0.9]), [1.0, 1.0]);
    assert_eq!(holm(&[]), Vec::<f64>::new());
}

#[test]
fn score_charges_for_breaches_and_for_slack() {
    let forecast = |limit, loss| Forecast { day: 0, limit, loss };
    let breach = summarize(&[forecast(0.02, 0.05)], 0.95);
    let slack = summarize(&[forecast(0.05, 0.02)], 0.95);
    assert_close("breach", breach.score, 0.95 * 0.03, 1e-15);
    assert_close("slack", slack.score, 0.05 * 0.03, 1e-15);
}

#[test]
fn bad_backtest_inputs_return_errors() {
    let returns = normal_returns(HISTORY + 1, 1);
    for method in RiskMethod::ALL {
        assert!(backtest(&returns, 0.999, method).is_err());
        assert!(backtest(&[f64::NAN], 0.95, method).is_err());
        assert!(backtest(&[-1.5], 0.95, method).is_err());
        assert_eq!(backtest(&[], 0.95, method), Ok(Vec::new()));
        assert_eq!(backtest(&returns[..HISTORY], 0.95, method), Ok(Vec::new()));
    }
}

#[test]
fn import_skips_blanks_and_drops_long_gaps() -> TestResult {
    let csv = "date,price\n2007-12-28,100\n2007-12-31,\n2008-01-02,110.0\n2008-01-08,99\n\
               2008-02-28,100\n2008-03-04,90\n";
    let prices = parse_prices(csv)?;
    assert_eq!(prices.len(), 5);
    // Five days stay. Six days and fifty-one days go. 2008 is a leap year.
    let returns = daily_returns(&prices);
    let dates: Vec<String> = returns.iter().map(|r| r.date.to_string()).collect();
    assert_eq!(dates, ["2008-01-02", "2008-03-04"]);
    assert_close("return", returns[0].value, 0.1, 1e-12);
    Ok(())
}

#[test]
fn import_names_the_line_it_rejects() {
    let rejected = |row: &str| parse_prices(&format!("date,price\n2008-01-02,5\n{row}\n"));
    for row in ["2008-01-02,6", "2007-12-31,6", "2008-13-01,6", "2008-01-03,-6", "junk", "a,b"] {
        assert_eq!(rejected(row), Err(EngineError::BadRow { line: 3 }), "{row}");
    }
    let good: Result<Vec<DailyPrice>, EngineError> = rejected("2008-01-03,6");
    assert!(good.is_ok_and(|prices| prices.len() == 2));
}

#[test]
fn published_euro_results_match_the_code() -> Result<(), Box<dyn std::error::Error>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let returns = published_returns(&std::fs::read_to_string(format!("{root}/data/eurusd.csv"))?)?;
    let published = std::fs::read_to_string(format!("{root}/docs/backtest.json"))?;
    for level in LEVELS {
        let all = RiskMethod::ALL
            .iter()
            .map(|method| evaluate(&returns, level, *method))
            .collect::<Result<Vec<Evaluation>, EngineError>>()?;
        let rival = all.iter().find(|e| e.method == RiskMethod::FILTERED_HISTORICAL);
        let rival = rival.ok_or("filtered historical simulation is missing")?;
        for tested in &all {
            let mut rows: Vec<String> = tested
                .periods
                .iter()
                .map(|(period, s)| summary_json("eurusd", level, tested.method, *period, s))
                .collect();
            if tested.method.scale == Scale::Filtered && tested.method.is_conformal() {
                let test = score_test(&tested.scores, &rival.scores);
                rows.push(comparison_json("eurusd", level, tested.method, &test));
            }
            for row in rows {
                assert!(
                    published.contains(&row),
                    "docs/backtest.json is out of date for {row}. Regenerate it as data/README.md \
                     describes."
                );
            }
        }
    }
    Ok(())
}
