//! The Value at Risk backtest, its statistical tests and the price import.

use mc_conformal::EngineError;
use mc_conformal::backtest::{
    Forecast, LEVELS, RiskMethod, WHOLE_POSITION, WINDOW, backtest, breach_tests, evaluate,
    published_returns, summarize, summary_json,
};
use mc_conformal::history::{DailyPrice, daily_returns, parse_prices};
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
            let cautious = method == RiskMethod::Recency && level > 0.98;
            let expected = if cautious { 0.25..0.6 } else { 0.8..1.35 };
            assert!(expected.contains(&ratio), "{method:?} at {level}: {rate}");
        }
    }
    Ok(())
}

#[test]
fn limits_never_use_later_returns() -> TestResult {
    let returns = normal_returns(WINDOW + 200, 3);
    let cut = WINDOW + 100;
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
    let mut returns = normal_returns(WINDOW, 5);
    returns.extend([-0.5, -0.6, -0.7, 0.0]);
    let forecasts = backtest(&returns, 0.99, RiskMethod::Adaptive)?;
    assert!(forecasts[0].limit < 0.1 && forecasts[3].limit >= WHOLE_POSITION, "{forecasts:?}");
    assert!(!forecasts[3].breached());
    Ok(())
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
    let returns = normal_returns(WINDOW + 1, 1);
    assert!(backtest(&returns, 0.999, RiskMethod::Recency).is_err());
    assert!(backtest(&[f64::NAN], 0.95, RiskMethod::Normal).is_err());
    assert!(backtest(&[-1.5], 0.95, RiskMethod::Normal).is_err());
    assert_eq!(backtest(&returns[..WINDOW], 0.95, RiskMethod::Normal), Ok(Vec::new()));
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
        for method in RiskMethod::ALL {
            for (period, summary) in evaluate(&returns, level, method)? {
                let row = summary_json("eurusd", level, method, period, &summary);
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
