# Changelog

Versions follow [semantic versioning](https://semver.org). Before 1.0, a minor version may change the
interface.

## [0.1.0] (2027-01-01)

The first release.

### What is in it

- **Rust library:** prices and Greeks for European, Asian and up-and-out options, with antithetic pairs,
  control variates, importance sampling for barriers, and reference prices without sampling noise.
- **Python package:** the same engine with NumPy arrays, full type stubs, and wheels for Linux, macOS and
  Windows that need no compiler.
- **FPGA design:** an arithmetic Asian pricer in VHDL that matches the Rust model bit for bit, in
  simulation and on a Zybo Z7-20 board.
- **Browser demo:** every payoff, with shareable links, guided examples and charts as tables.
- **Research:** conformal, bootstrap and skewness-corrected intervals, a Value at Risk backtest on real
  prices, and a test in a market with random volatility.

### Known limitations

- **The market is simple.** One asset, a constant rate and volatility, and no dividends. Heston's model
  only generates outcomes for one experiment, and does not price.
- **Averages and barriers are observed at the time steps only.**
- **Gamma for Asian options is noisier** than the other Greeks.
- **Only European and Asian prices are fast.** Barrier options and Greeks run one path at a time.
- **Short runs need care.** The normal interval is too narrow below about 2,000 paths, and far more so for
  unlikely payoffs.
- **The FPGA prices one product** and takes its contracts over a slow debug cable.
- **The same digits are promised within a version.** A later version may draw its random numbers in
  another order.
- **Linux wheels are for x86-64 only.** Other processors build from source, which needs Rust.

This is research software, not investment advice.

[0.1.0]: https://github.com/MatthewK84/PathFabric/releases/tag/v0.1.0
