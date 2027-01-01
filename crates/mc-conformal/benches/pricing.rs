//! Throughput of the pricing engine.

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use mc_conformal::calibration::PayoffKind;
use mc_conformal::{Contract, Market, Scheme, SimConfig, Variance, greeks, price, reference_price};

const PATHS: u32 = 20_000;
const STEPS: u32 = 50;
const MARKET: Market = Market { spot: 100.0, rate: 0.05, vol: 0.2 };

fn contract(kind: PayoffKind) -> Contract {
    Contract { payoff: kind.payoff(130.0), strike: 100.0, maturity: 1.0 }
}

fn config(antithetic: bool, control: bool) -> SimConfig {
    SimConfig {
        paths: PATHS,
        steps: STEPS,
        seed: 7,
        scheme: Scheme::Exact,
        variance: Variance { antithetic, control },
    }
}

fn pricing(c: &mut Criterion) {
    let mut group = c.benchmark_group("price_20k_paths_50_steps");
    group.throughput(Throughput::Elements(u64::from(PATHS) * u64::from(STEPS)));
    group.sample_size(20);
    for kind in PayoffKind::ALL {
        group.bench_function(kind.id(), |b| {
            b.iter(|| price(&MARKET, &contract(kind), &config(false, false)));
        });
    }
    let asian = contract(PayoffKind::AsianArithmeticCall);
    group.bench_function("asian_arithmetic_both_methods", |b| {
        b.iter(|| price(&MARKET, &asian, &config(true, true)));
    });
    group.bench_function("asian_arithmetic_greeks", |b| {
        b.iter(|| greeks(&MARKET, &asian, &config(false, false)));
    });
    group.finish();
}

fn references(c: &mut Criterion) {
    let mut group = c.benchmark_group("reference_50_steps");
    group.sample_size(20);
    for kind in [PayoffKind::AsianArithmeticCall, PayoffKind::UpAndOutCall] {
        group.bench_function(kind.id(), |b| {
            b.iter(|| reference_price(&MARKET, &contract(kind), STEPS));
        });
    }
    group.finish();
}

criterion_group!(benches, pricing, references);
criterion_main!(benches);
