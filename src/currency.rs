use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use iso_currency::IntoEnumIterator;
use laravel::db::{AnyRow, Decode, Nullable, Value};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::MoneyError;

/// An [ISO 4217](https://en.wikipedia.org/wiki/ISO_4217) currency, such as `USD` or `JPY`.
///
/// A `Currency` is a small `Copy` value, so it is cheap to pass around and compare. It can only
/// hold a code the standard lists, so an invalid code never gets as far as a [`Money`](crate::Money).
///
/// ```
/// use laravel_money::Currency;
///
/// let usd: Currency = "USD".parse()?;
/// assert_eq!(usd, Currency::USD);
/// assert_eq!(usd.code(), "USD");
/// assert_eq!(usd.exponent(), 2); // cents
/// assert_eq!(Currency::JPY.exponent(), 0); // the yen has no minor unit
/// assert!("DOLLARS".parse::<Currency>().is_err());
/// # Ok::<_, laravel_money::MoneyError>(())
/// ```
///
/// It is also a database column type: it binds as its three-letter code, and **decoding a code
/// the standard doesn't list is an error**, not a panic and not a silently accepted value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Currency(iso_currency::Currency);

macro_rules! currencies {
    ($($code:ident),* $(,)?) => {
        $(
            #[doc = concat!("The `", stringify!($code), "` currency.")]
            pub const $code: Self = Self(iso_currency::Currency::$code);
        )*
    };
}

impl Currency {
    currencies!(
        USD, EUR, GBP, JPY, CHF, CAD, AUD, NZD, CNY, INR, BRL, MXN, SEK, NOK, DKK, PLN, CZK, HUF, AED, SAR, ZAR, KRW,
        SGD, HKD, TRY, ILS, KWD, BHD,
    );

    /// Looks a currency up by its three-letter code. The code is case-insensitive, so `usd` works.
    ///
    /// # Errors
    ///
    /// [`MoneyError::UnknownCurrency`] when the standard doesn't list the code.
    pub fn from_code(code: &str) -> Result<Self, MoneyError> {
        let trimmed = code.trim();
        iso_currency::Currency::from_code(&trimmed.to_ascii_uppercase())
            .map(Self)
            .ok_or_else(|| MoneyError::UnknownCurrency { code: code.to_owned() })
    }

    /// Looks a currency up by its ISO 4217 numeric code, such as `840` for `USD`.
    #[must_use]
    pub fn from_numeric(code: u16) -> Option<Self> {
        iso_currency::Currency::from_numeric(code).map(Self)
    }

    /// Every currency in the standard, including funds and special codes. Use
    /// [`is_special`](Self::is_special), [`is_fund`](Self::is_fund), and
    /// [`is_superseded`](Self::is_superseded) to leave those out.
    pub fn all() -> impl Iterator<Item = Self> {
        iso_currency::Currency::iter().map(Self)
    }

    /// The three-letter code, such as `"USD"`.
    #[must_use]
    pub fn code(self) -> &'static str {
        self.0.code()
    }

    /// The ISO 4217 numeric code, such as `840` for `USD`.
    #[must_use]
    pub fn numeric(self) -> u16 {
        self.0.numeric()
    }

    /// The currency's English name, such as `"United States dollar"`.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.name()
    }

    /// The number of decimal places in the currency's minor unit: `2` for `USD` (cents), `0` for
    /// `JPY`, `3` for `KWD`.
    ///
    /// The standard lists no minor unit for a few special codes, such as gold (`XAU`). For those
    /// this returns `2`.
    #[must_use]
    pub fn exponent(self) -> u32 {
        u32::from(self.0.exponent().unwrap_or(2))
    }

    /// The minor unit as a decimal-place count that fits the rounding functions.
    pub(crate) fn exponent_scale(self) -> u8 {
        u8::try_from(self.exponent()).unwrap_or(u8::MAX)
    }

    /// The currency's symbol as English text writes it: `$`, `€`, `£`, `¥`, `₹`, and a prefixed
    /// form where a bare `$` or `¥` would be ambiguous (`CA$`, `A$`, `CN¥`). A currency without an
    /// established English symbol returns its code, so the result is never misleading.
    ///
    /// ```
    /// use laravel_money::Currency;
    ///
    /// assert_eq!(Currency::USD.symbol(), "$");
    /// assert_eq!(Currency::CAD.symbol(), "CA$");
    /// assert_eq!(Currency::CHF.symbol(), "CHF");
    /// ```
    ///
    /// Each language has its own symbols and placement; for those use the `laravel-localization`
    /// package. The symbol the ISO data lists for the country that uses the currency is
    /// [`native_symbol`](Self::native_symbol).
    #[must_use]
    pub fn symbol(self) -> String {
        use iso_currency::Currency as Iso;

        let symbol = match self.0 {
            Iso::USD => "$",
            Iso::EUR => "€",
            Iso::GBP => "£",
            Iso::JPY => "¥",
            Iso::INR => "₹",
            Iso::KRW => "₩",
            Iso::ILS => "₪",
            Iso::VND => "₫",
            Iso::PHP => "₱",
            Iso::BRL => "R$",
            Iso::CAD => "CA$",
            Iso::AUD => "A$",
            Iso::NZD => "NZ$",
            Iso::HKD => "HK$",
            Iso::MXN => "MX$",
            Iso::TWD => "NT$",
            Iso::XCD => "EC$",
            Iso::CNY => "CN¥",
            _ => return self.code().to_owned(),
        };

        symbol.to_owned()
    }

    /// The symbol that the ISO data lists for the currency in the country that uses it, such as
    /// `₣` for the Swiss franc or `د.ك` for the Kuwaiti dinar. It is often not what English text
    /// uses and may be empty; prefer [`symbol`](Self::symbol).
    #[must_use]
    pub fn native_symbol(self) -> String {
        self.0.symbol().symbol
    }

    /// Whether the currency is a fund, such as `CHE`.
    #[must_use]
    pub fn is_fund(self) -> bool {
        self.0.is_fund()
    }

    /// Whether the currency is a special code, such as `XXX` (no currency) or `XTS` (testing).
    #[must_use]
    pub fn is_special(self) -> bool {
        self.0.is_special()
    }

    /// The currency that replaced this one, if it has been superseded, such as `HRK` by `EUR`.
    #[must_use]
    pub fn is_superseded(self) -> Option<Self> {
        self.0.is_superseded().map(Self)
    }

    /// The underlying `iso_currency` value, for interoperating with other crates.
    #[must_use]
    pub const fn into_iso(self) -> iso_currency::Currency {
        self.0
    }
}

mod sealed {
    pub trait Sealed {}
}

/// A value that names a [`Currency`]: a `Currency` itself, or its code as text.
///
/// This is what lets [`MoneyRule::currencies`](crate::MoneyRule::currencies) take either
/// `["USD", "EUR"]` or `[Currency::USD, Currency::EUR]`. It is sealed.
pub trait IntoCurrency: sealed::Sealed {
    /// Converts into a currency.
    ///
    /// # Errors
    ///
    /// [`MoneyError::UnknownCurrency`] when text isn't an ISO 4217 code.
    fn into_currency(self) -> Result<Currency, MoneyError>;
}

macro_rules! currency_names {
    ($($type:ty => |$value:ident| $convert:expr),* $(,)?) => {
        $(
            impl sealed::Sealed for $type {}

            impl IntoCurrency for $type {
                fn into_currency(self) -> Result<Currency, MoneyError> {
                    let $value = self;
                    $convert
                }
            }
        )*
    };
}

currency_names!(
    Currency => |value| Ok(value),
    &Currency => |value| Ok(*value),
    &str => |value| Currency::from_code(value),
    String => |value| Currency::from_code(&value),
    &String => |value| Currency::from_code(value),
);

impl From<iso_currency::Currency> for Currency {
    fn from(currency: iso_currency::Currency) -> Self {
        Self(currency)
    }
}

impl From<Currency> for iso_currency::Currency {
    fn from(currency: Currency) -> Self {
        currency.0
    }
}

impl FromStr for Currency {
    type Err = MoneyError;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        Self::from_code(code)
    }
}

impl TryFrom<&str> for Currency {
    type Error = MoneyError;

    fn try_from(code: &str) -> Result<Self, Self::Error> {
        Self::from_code(code)
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Displays the code, such as `USD`.
impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl Serialize for Currency {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for Currency {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = Cow::<str>::deserialize(deserializer)?;
        Self::from_code(&code).map_err(serde::de::Error::custom)
    }
}

impl Decode for Currency {
    fn decode(row: &AnyRow, index: usize) -> laravel::Result<Self> {
        Ok(Self::from_code(&String::decode(row, index)?)?)
    }
}

impl From<Currency> for Value<'static> {
    fn from(currency: Currency) -> Self {
        Value::Text(Some(Cow::Borrowed(currency.code())))
    }
}

/// Lets a model hold an `Option<Currency>`, for the nullable pair of columns that
/// `nullable_money` creates.
impl Nullable for Currency {
    fn null() -> Value<'static> {
        Value::Text(None)
    }
}

// The model derive binds a column by reference, which must keep the borrow's lifetime.
impl<'a> From<&'a Currency> for Value<'a> {
    fn from(currency: &'a Currency) -> Self {
        Value::Text(Some(Cow::Borrowed(currency.code())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codes_case_insensitively_and_trims() {
        assert_eq!(Currency::from_code("usd").unwrap(), Currency::USD);
        assert_eq!(Currency::from_code(" Eur ").unwrap(), Currency::EUR);
    }

    #[test]
    fn rejects_unknown_and_malformed_codes() {
        for bad in ["", "US", "USDX", "ZZZ", "12", "U$D", "dollars"] {
            assert_eq!(Currency::from_code(bad), Err(MoneyError::UnknownCurrency { code: bad.to_owned() }), "{bad:?}");
        }
    }

    #[test]
    fn knows_each_currencys_minor_unit() {
        assert_eq!(Currency::USD.exponent(), 2);
        assert_eq!(Currency::EUR.exponent(), 2);
        assert_eq!(Currency::JPY.exponent(), 0);
        assert_eq!(Currency::KRW.exponent(), 0);
        assert_eq!(Currency::KWD.exponent(), 3);
        assert_eq!(Currency::BHD.exponent(), 3);
    }

    #[test]
    fn exposes_codes_numbers_and_symbols() {
        assert_eq!(Currency::USD.numeric(), 840);
        assert_eq!(Currency::from_numeric(978), Some(Currency::EUR));
        assert_eq!(Currency::EUR.symbol(), "€");
        assert_eq!(Currency::USD.symbol(), "$");
        assert_eq!(Currency::CAD.symbol(), "CA$");
        assert_eq!(Currency::AUD.symbol(), "A$");
        assert_eq!(Currency::CHF.symbol(), "CHF", "no established English symbol: the code");
        assert_eq!(Currency::KWD.symbol(), "KWD");
        assert_eq!(Currency::CHF.native_symbol(), "₣");
        assert_eq!(Currency::USD.to_string(), "USD");
        assert_eq!(format!("{:?}", Currency::GBP), "GBP");
    }

    #[test]
    fn lists_every_currency_once() {
        let all: Vec<_> = Currency::all().collect();
        assert!(all.len() > 150);
        assert!(all.contains(&Currency::USD));
        let mut sorted = all.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len());
    }

    #[test]
    fn serializes_as_its_code_and_validates_on_the_way_in() {
        assert_eq!(serde_json::to_string(&Currency::USD).unwrap(), "\"USD\"");
        assert_eq!(serde_json::from_str::<Currency>("\"eur\"").unwrap(), Currency::EUR);
        assert!(serde_json::from_str::<Currency>("\"ZZZ\"").is_err());
        assert!(serde_json::from_str::<Currency>("840").is_err());
    }
}
