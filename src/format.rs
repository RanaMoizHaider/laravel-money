use bigdecimal::Signed;

use crate::money::{Money, check_amount};
use crate::rounding::Rounding;

/// A non-breaking space, so a symbol or code never wraps away from its number.
const NBSP: char = '\u{a0}';

/// What goes next to the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Symbol,
    Code,
    Nothing,
}

/// How to write [`Money`] for people.
///
/// The default reads like English: `$1,234.50`, with the currency's usual number of decimals.
/// Every setting is an explicit choice, and formatting only ever affects the text. It never
/// changes the amount.
///
/// ```
/// use laravel_money::{Currency, Money, MoneyFormat};
///
/// let price = Money::of("1234.5", Currency::EUR)?;
///
/// assert_eq!(price.format(), "€1,234.50");
///
/// // A European style: separators swapped, symbol after the number.
/// let european = MoneyFormat::new()
///     .decimal_separator(',')
///     .group_separator('.')
///     .symbol_after();
/// assert_eq!(price.format_with(&european), "1.234,50\u{a0}€");
///
/// // The code instead of the symbol, and no grouping.
/// let plain = MoneyFormat::new().code().no_grouping();
/// assert_eq!(price.format_with(&plain), "EUR\u{a0}1234.50");
///
/// // Show up to eight places, but never fewer than the currency's two: for tiny AI costs.
/// let cost = Money::of("0.00185175", Currency::USD)?;
/// let precise = MoneyFormat::new().fraction_range(2, 8);
/// assert_eq!(cost.format_with(&precise), "$0.00185175");
/// assert_eq!(Money::of("1.5", Currency::USD)?.format_with(&precise), "$1.50");
/// # Ok::<_, laravel_money::MoneyError>(())
/// ```
///
/// This type is the simple option: it knows English-style conventions and whatever you set, not any
/// particular language's. To write the digits and separators of a specific language, format the
/// number with the `laravel-localization` package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoneyFormat {
    marker: Marker,
    decimal_separator: char,
    group_separator: Option<char>,
    marker_after: bool,
    min_fraction: Option<u8>,
    max_fraction: Option<u8>,
    rounding: Rounding,
}

impl Default for MoneyFormat {
    fn default() -> Self {
        Self::new()
    }
}

impl MoneyFormat {
    /// The default format: the currency's symbol before the number, `,` between thousands, `.`
    /// before the decimals, the currency's usual number of decimals, and [`Rounding::HalfUp`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            marker: Marker::Symbol,
            decimal_separator: '.',
            group_separator: Some(','),
            marker_after: false,
            min_fraction: None,
            max_fraction: None,
            rounding: Rounding::HalfUp,
        }
    }

    /// Show the currency's symbol, such as `$`. This is the default.
    #[must_use]
    pub const fn symbol(mut self) -> Self {
        self.marker = Marker::Symbol;
        self
    }

    /// Show the currency's code, such as `USD`, instead of its symbol.
    #[must_use]
    pub const fn code(mut self) -> Self {
        self.marker = Marker::Code;
        self
    }

    /// Show only the number.
    #[must_use]
    pub const fn no_symbol(mut self) -> Self {
        self.marker = Marker::Nothing;
        self
    }

    /// The character between the whole part and the decimals. Defaults to `.`.
    #[must_use]
    pub const fn decimal_separator(mut self, separator: char) -> Self {
        self.decimal_separator = separator;
        self
    }

    /// The character between groups of three digits. Defaults to `,`.
    #[must_use]
    pub const fn group_separator(mut self, separator: char) -> Self {
        self.group_separator = Some(separator);
        self
    }

    /// Don't group digits: `1234.50`.
    #[must_use]
    pub const fn no_grouping(mut self) -> Self {
        self.group_separator = None;
        self
    }

    /// Put the symbol or code after the number, with a non-breaking space: `1.234,50 €`.
    #[must_use]
    pub const fn symbol_after(mut self) -> Self {
        self.marker_after = true;
        self
    }

    /// Put the symbol or code before the number. This is the default.
    #[must_use]
    pub const fn symbol_before(mut self) -> Self {
        self.marker_after = false;
        self
    }

    /// Show exactly `digits` decimal places, instead of the currency's usual number.
    #[must_use]
    pub const fn fraction_digits(mut self, digits: u8) -> Self {
        self.min_fraction = Some(digits);
        self.max_fraction = Some(digits);
        self
    }

    /// Show between `min` and `max` decimal places: the amount is rounded to `max`, then trailing
    /// zeros are dropped, but never below `min`.
    #[must_use]
    pub const fn fraction_range(mut self, min: u8, max: u8) -> Self {
        self.min_fraction = Some(if min > max { max } else { min });
        self.max_fraction = Some(max);
        self
    }

    /// How to round when the amount has more places than will be shown. Defaults to
    /// [`Rounding::HalfUp`], which is what most people expect to see.
    #[must_use]
    pub const fn rounding(mut self, rounding: Rounding) -> Self {
        self.rounding = rounding;
        self
    }

    /// Formats `money`.
    #[must_use]
    pub fn format(&self, money: &Money) -> String {
        if check_amount(money.amount()).is_err() {
            // Beyond the bounds, an amount can only come from `Money::new`. Show it as it is.
            return money.to_string();
        }

        let exponent = money.currency().exponent_scale();
        let max = self.max_fraction.unwrap_or(exponent);
        let min = self.min_fraction.unwrap_or(exponent).min(max);

        let rounded = crate::money::big(money.amount()).with_scale_round(i64::from(max), self.rounding.mode());
        // `-0.001` shown to two places is `0.00`, not `-0.00`.
        let negative = rounded.is_negative();
        let plain = rounded.abs().to_plain_string();
        let (whole, fraction) = plain.split_once('.').unwrap_or((&plain, ""));

        let mut fraction = fraction.to_owned();
        while fraction.len() > usize::from(min) && fraction.ends_with('0') {
            fraction.pop();
        }

        let mut number = self.group(whole);
        if !fraction.is_empty() {
            number.push(self.decimal_separator);
            number.push_str(&fraction);
        }

        let marker = match self.marker {
            Marker::Symbol => Some(money.currency().symbol()),
            Marker::Code => Some(money.currency().code().to_owned()),
            Marker::Nothing => None,
        };

        let mut output = String::new();
        if negative {
            output.push('-');
        }
        match marker {
            None => output.push_str(&number),
            Some(marker) if self.marker_after => {
                output.push_str(&number);
                output.push(NBSP);
                output.push_str(&marker);
            }
            Some(marker) => {
                // A word-like marker, such as `USD` or `CHF`, needs a space; `$` doesn't.
                let spaced = marker.chars().last().is_some_and(char::is_alphabetic);
                output.push_str(&marker);
                if spaced {
                    output.push(NBSP);
                }
                output.push_str(&number);
            }
        }

        output
    }

    fn group(&self, whole: &str) -> String {
        let Some(separator) = self.group_separator else {
            return whole.to_owned();
        };

        let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                grouped.push(separator);
            }
            grouped.push(digit);
        }

        grouped
    }
}
