# pathfabric

Fast Monte Carlo prices and Greeks for exotic options, with honest error bars. The engine is written
in Rust, and this package needs no compiler.

```sh
pip install pathfabric
```

```python
import pathfabric as pf

market = pf.Market(spot=100, rate=0.05, vol=0.2)
contract = pf.Contract("asian_arithmetic_call", strike=100, maturity=1.0)

estimate = pf.price(market, contract, pf.Simulation(paths=65_536, seed=7))
print(estimate.value, estimate.std_error)
print(estimate.normal_interval(0.9))
print(pf.reference_price(market, contract))  # no sampling noise

greeks = pf.greeks(market, contract, pf.Simulation(paths=65_536, seed=7))
terminal, payoff = pf.outcomes(market, contract, pf.Simulation(paths=10_000))  # NumPy arrays
```

- **Payoffs:** `european_call`, `european_put`, `asian_arithmetic_call`, `asian_geometric_call` and
  `up_and_out_call`, which also takes a `barrier`.
- **Reproducible:** the same settings give the same digits at any number of threads.
- **Threads:** simulations use every core and release Python's interpreter lock.
- **Typed:** the package ships full type stubs.

Averages and barriers are observed at the time steps only. The market has one asset, a constant rate
and volatility, and no dividends.

The [project page](https://github.com/MatthewK84/PathFabric) has the method, benchmarks and limits.
This is research software, not investment advice.
