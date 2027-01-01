# Price data

The Value at Risk backtest uses two public price histories. Neither is covered by this repository's
MIT or Apache license. Each keeps its source's terms. None of the organizations below endorses this
project.

## Euro in US dollars

**Source: European Central Bank (ECB), [euro foreign exchange reference rates](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html).**
Downloaded January 1, 2027.

- **File here:** `eurusd.csv`, one rate per trading day from January 4, 1999 to December 31, 2026.
- **Changes made:** only the US dollar column is kept, and dates are sorted oldest first. The rates
  themselves are unchanged. The project calculates daily returns from them.
- **Terms:** the ECB [allows reuse](https://www.ecb.europa.eu/services/disclaimer/html/index.en.html)
  when it is credited and changes are stated. The original data is free of charge on its website.

To rebuild the file from the ECB's "Time series" CSV download:

```sh
(echo "date,usd"; unzip -p eurofxref-hist.zip | awk -F, 'NR > 1 { print $1 "," $2 }' | sort) > data/eurusd.csv
```

A newer download adds later dates. The backtest stops at December 31, 2026, so they don't change it.

## Brent crude oil

**Source: U.S. Energy Information Administration, Crude Oil Prices: Brent - Europe [DCOILBRENTEU],
retrieved from FRED, Federal Reserve Bank of St. Louis;
<https://fred.stlouisfed.org/series/DCOILBRENTEU>, January 1, 2027.**

- **No file here.** EIA [credits its spot prices](https://www.eia.gov/dnav/pet/tbldefs/pet_pri_spt_tbldef2.asp)
  to Refinitiv, an LSEG business, and [FRED's terms](https://fred.stlouisfed.org/legal/) restrict
  archiving its content. This repository publishes results calculated from the prices, not the
  prices.
- **Used:** daily prices in dollars per barrel. The project drops returns that span more than five
  days, and calculates the rest.

To reproduce the Brent results:

1. Open the [series on FRED](https://fred.stlouisfed.org/series/DCOILBRENTEU) and choose **Max**.
2. Download the CSV and save it as `data/brent.csv`. Git ignores that file.
3. Check that it matches the version used here:

```sh
head -n 10336 data/brent.csv | sha256sum
# 26cfe358debe1d4fb104c467b602961e2951fa676e5b3915a2def08c4d4a07da
```

A different checksum means that a price was revised after January 1, 2027.

## Run the backtest

```sh
cargo run --release --bin backtest -- data/eurusd.csv data/brent.csv docs/backtest.json docs/backtest.md
pip install -r reference/requirements-dev.txt
python3 reference/plot_backtest.py
python3 reference/check_backtest.py
```

The last command recomputes every result without the Rust code. GitHub runs it for the euro on every
push. It can't check Brent there, because those prices aren't in the repository.
