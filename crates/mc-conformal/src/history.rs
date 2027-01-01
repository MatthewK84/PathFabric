//! Daily price history: dates, CSV import and returns.

use core::fmt;

use crate::error::EngineError;

/// Longest gap, in calendar days, that still counts as one trading day.
///
/// Five days covers a weekend next to a two-day holiday.
pub const MAX_GAP: i64 = 5;

/// Calendar date. Dates order by year, then month, then day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Date {
    pub(crate) const fn new(year: u16, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Calendar year.
    #[must_use]
    pub fn year(self) -> u16 {
        self.year
    }

    /// Read a date written as `2008-01-02`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        let valid = (1..=12).contains(&month) && (1..=31).contains(&day) && parts.next().is_none();
        valid.then_some(Self { year, month, day })
    }

    /// Days since a fixed origin, by counting years from March so that the
    /// leap day comes last.
    fn number(self) -> i64 {
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(month <= 2);
        let from_march = (month + 9) % 12;
        365 * year + year / 4 - year / 100 + year / 400 + (153 * from_march + 2) / 5 + day
    }
}

/// Price on one date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DailyPrice {
    /// Trading date.
    pub date: Date,
    /// Closing or reference price.
    pub price: f64,
}

/// Simple return earned on one date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DailyReturn {
    /// Date of the later price.
    pub date: Date,
    /// Price change as a fraction of the earlier price.
    pub value: f64,
}

/// Read one `date,price` line. The price is `None` when it is blank.
fn parse_line(line: &str) -> Option<(Date, Option<f64>)> {
    let (date, price) = line.split_once(',')?;
    let date = Date::parse(date.trim())?;
    if price.trim().is_empty() {
        return Some((date, None));
    }
    let price: f64 = price.trim().parse().ok()?;
    (price.is_finite() && price > 0.0).then_some((date, Some(price)))
}

/// Read a two-column CSV of dates and prices with a header line. Rows without
/// a price, such as market holidays, are skipped.
///
/// # Errors
/// Returns [`EngineError::BadRow`] for a line that does not parse, a price
/// that is not positive, or dates out of order.
pub fn parse_prices(csv: &str) -> Result<Vec<DailyPrice>, EngineError> {
    let mut prices: Vec<DailyPrice> = Vec::new();
    for (index, line) in csv.lines().enumerate().skip(1) {
        let bad = EngineError::BadRow { line: index + 1 };
        let (date, price) = parse_line(line).ok_or_else(|| bad.clone())?;
        if prices.last().is_some_and(|last| last.date >= date) {
            return Err(bad);
        }
        if let Some(price) = price {
            prices.push(DailyPrice { date, price });
        }
    }
    Ok(prices)
}

/// Returns between consecutive prices. A return that spans more than
/// [`MAX_GAP`] days is dropped, because it is not a one-day move.
#[must_use]
pub fn daily_returns(prices: &[DailyPrice]) -> Vec<DailyReturn> {
    prices
        .windows(2)
        .filter(|pair| pair[1].date.number() - pair[0].date.number() <= MAX_GAP)
        .map(|pair| DailyReturn { date: pair[1].date, value: pair[1].price / pair[0].price - 1.0 })
        .collect()
}
