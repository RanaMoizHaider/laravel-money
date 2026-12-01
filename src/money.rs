use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use bigdecimal::num_bigint::{BigInt, Sign};
use bigdecimal::{BigDecimal, One, Signed, ToPrimitive, Zero};
use laravel::numeric::Decimal;

use crate::currency::Currency;
use crate::error::{MoneyError, Result};
use crate::format::MoneyFormat;
use crate::rounding::Rounding;

/// An exact amount of money in one currency.
///
/// `Money` is a **value type** whose operations never modify it in place, **exact** (it is built on an arbitrary-precision decimal, so no float
/// ever touches it), and **currency-safe**:
///
/// - Amounts in different currencies can't be added, subtracted, or compared. The operations that
///   would need an exchange rate return [`MoneyError::CurrencyMismatch`] instead.
/// - There is deliberately no `Add`, `Sub`, `PartialOrd`, or `From<f64>`. An operator can't return
///   a `Result`, and a panic in billing code is worse than a compile error. Use
///   [`checked_add`](Self::checked_add), [`checked_sub`](Self::checked_sub), and
///   [`checked_cmp`](Self::checked_cmp).
/// - Minor units come from a constructor that says so: [`of_minor`](Self::of_minor). So `930` is
///   never silently "nine dollars" or "nine hundred and thirty dollars".
/// - It never rounds on its own. Anything that could need rounding takes a [`Rounding`].
///
/// ```
/// use laravel_money::{Currency, Money, Rounding};
///
/// let price = Money::of("19.99", Currency::USD)?;
/// let tax = price.multiplied_by(&"0.0825".parse()?).rounded_to_currency(Rounding::HalfEven);
/// let total = price.checked_add(&tax)?;
///
/// assert_eq!(total.to_string(), "21.64 USD");
/// assert_eq!(total.to_minor_exact()?, 2164);
///
/// // Mixing currencies is an error you handle, not a bug you ship.
/// assert!(total.checked_add(&Money::of(1, Currency::EUR)?).is_err());
/// # Ok::<_, Box<dyn std::error::Error>>(())
/// ```
///
/// # In a model
///
/// `Money` is a [`db::Embed`](laravel::db::Embed) struct, stored in two columns,
/// `<field>_amount` and `<field>_currency`:
///
/// ```ignore
/// #[model]
/// pub struct Invoice {
///     pub id: i64,
///     #[embed]
///     pub total: Money,
/// }
/// ```
///
/// See the [crate documentation](crate) for the migration helper and the database notes.
#[derive(Clone, PartialEq, Eq, laravel::db::Embed)]
pub struct Money {
    /// The amount in major units (dollars, not cents), exactly as held.
    ///
    /// The fields are public because the model derive builds typed columns from them, such as
    /// `Invoice::total.amount.gt(..)`. Nothing here can be invalid: the amount is any exact
    /// decimal and the currency is always a real ISO 4217 code.
    pub amount: Decimal,
    /// The currency.
    pub currency: Currency,
}

impl Money {
    /// The number of decimal places that [`rounded_to_storage`](Self::rounded_to_storage) rounds
    /// to, and that the migration helper's default `decimal(24, 8)` column holds.
    ///
    /// Eight places keeps amounts as small as a hundred-millionth of a dollar, which is enough for
    /// per-token AI costs.
    pub const STORAGE_SCALE: u8 = 8;

    /// The most digits an amount may have when it comes from text, JSON, or a `Decimal` given to
    /// [`of`](Self::of). A hundred digits is far beyond any real amount, and keeps arithmetic cheap.
    pub const MAX_DIGITS: u64 = 100;

    /// The largest exponent an amount may have when it comes from text, JSON, or a `Decimal` given
    /// to [`of`](Self::of): at most this many decimal places, or this many trailing zeros.
    ///
    /// This is what stops `1e999999999` from becoming an amount that would later need a billion
    /// digits to print, add, or round.
    pub const MAX_SCALE: i64 = 100;

    /// The most parts [`split`](Self::split) will make.
    pub const MAX_SPLIT_PARTS: u32 = 100_000;

    /// Creates money from an amount and a currency, keeping the amount exactly as given.
    ///
    /// This is the infallible constructor for when you already hold a [`Decimal`]. To build from
    /// text or an integer, use [`of`](Self::of), which also checks the amount against
    /// [`MAX_DIGITS`](Self::MAX_DIGITS) and [`MAX_SCALE`](Self::MAX_SCALE).
    ///
    /// `new` does not check them, because it can't fail. An amount beyond those bounds, such as
    /// `1e999999999`, can only come from a `Decimal` that your own code built from untrusted
    /// input. Money's operations return [`MoneyError::OutOfRange`] for such an amount, and
    /// formatting prints it as it is, rather than allocating a billion digits.
    #[must_use]
    pub const fn new(amount: Decimal, currency: Currency) -> Self {
        Self { amount, currency }
    }

    /// Creates money from text, a [`Decimal`], or an integer amount of **major units** (dollars,
    /// not cents).
    ///
    /// Floats are not accepted: `0.1_f64` is not a tenth, and money must never learn that. Parse
    /// text instead.
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// assert_eq!(Money::of("19.99", Currency::USD)?.to_string(), "19.99 USD");
    /// assert_eq!(Money::of(20, Currency::USD)?.to_string(), "20.00 USD");
    /// assert!(Money::of("19,99", Currency::EUR).is_err());
    /// assert!(Money::of("1e3", Currency::USD).is_err());
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`MoneyError::InvalidAmount`] when text isn't a plain decimal number such as `19.99`, `-5`,
    /// `5.`, or `.5`. Surrounding whitespace is ignored; anything inside is not.
    /// [`MoneyError::OutOfRange`] when the amount has more than [`MAX_DIGITS`](Self::MAX_DIGITS)
    /// digits or an exponent beyond [`MAX_SCALE`](Self::MAX_SCALE).
    pub fn of(amount: impl IntoAmount, currency: Currency) -> Result<Self> {
        Ok(Self::new(amount.into_amount()?, currency))
    }

    /// Creates money from an integer count of **minor units** (cents, pence, yen, …).
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// assert_eq!(Money::of_minor(930, Currency::USD).to_string(), "9.30 USD");
    /// assert_eq!(Money::of_minor(930, Currency::JPY).to_string(), "930 JPY"); // yen has no minor unit
    /// assert_eq!(Money::of_minor(930, Currency::KWD).to_string(), "0.930 KWD"); // three places
    /// ```
    #[must_use]
    pub fn of_minor(minor: impl Into<i64>, currency: Currency) -> Self {
        let amount = BigDecimal::new(BigInt::from(minor.into()), i64::from(currency.exponent()));
        Self::new(wrap(amount), currency)
    }

    /// Zero in a currency.
    #[must_use]
    pub fn zero(currency: Currency) -> Self {
        Self::of_minor(0, currency)
    }

    /// Builds money from two nullable database columns, such as `discount_amount` and
    /// `discount_currency`: `None` when both are empty.
    ///
    /// The framework's `#[embed]` doesn't support `Option<Money>`, so an optional amount is stored
    /// in two optional columns (see `nullable_money` in the migration helper) and joined here.
    ///
    /// # Errors
    ///
    /// [`MoneyError::IncompleteColumns`] when only one of the two has a value.
    pub fn from_columns(amount: Option<Decimal>, currency: Option<Currency>) -> Result<Option<Self>> {
        match (amount, currency) {
            (Some(amount), Some(currency)) => Ok(Some(Self::new(amount, currency))),
            (None, None) => Ok(None),
            _ => Err(MoneyError::IncompleteColumns),
        }
    }

    /// The amount, in major units, exactly as held. The same as the `amount` field.
    #[must_use]
    pub const fn amount(&self) -> &Decimal {
        &self.amount
    }

    /// The currency. The same as the `currency` field.
    #[must_use]
    pub const fn currency(&self) -> Currency {
        self.currency
    }

    /// Splits the money into its amount and currency.
    #[must_use]
    pub fn into_parts(self) -> (Decimal, Currency) {
        (self.amount, self.currency)
    }

    /// Whether the amount is zero.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.amount.is_zero()
    }

    /// Whether the amount is greater than zero.
    #[must_use]
    pub fn is_positive(&self) -> bool {
        self.amount > Decimal::default()
    }

    /// Whether the amount is less than zero.
    #[must_use]
    pub fn is_negative(&self) -> bool {
        self.amount < Decimal::default()
    }

    /// Whether `other` is in the same currency.
    #[must_use]
    pub fn is_same_currency(&self, other: &Self) -> bool {
        self.currency == other.currency
    }

    /// Whether the amount has no more decimal places than the currency's minor unit, so it could be
    /// paid in whole cents (or yen, or fils).
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// assert!(Money::of("19.99", Currency::USD)?.has_currency_precision());
    /// assert!(!Money::of("19.999", Currency::USD)?.has_currency_precision());
    /// assert!(!Money::of("0.5", Currency::JPY)?.has_currency_precision());
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    #[must_use]
    pub fn has_currency_precision(&self) -> bool {
        self.amount.normalized().fractional_digit_count() <= i64::from(self.currency.exponent())
    }

    // ---------------------------------------------------------------- minor units

    /// The amount in whole minor units, rounded with `rounding`.
    ///
    /// ```
    /// use laravel_money::{Currency, Money, Rounding};
    ///
    /// let amount = Money::of("19.995", Currency::USD)?;
    /// assert_eq!(amount.to_minor(Rounding::HalfUp)?, 2000);
    /// assert_eq!(amount.to_minor(Rounding::Down)?, 1999);
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`MoneyError::Overflow`] when the result doesn't fit in an `i64`, and
    /// [`MoneyError::OutOfRange`] for an amount beyond [`MAX_DIGITS`](Self::MAX_DIGITS) or
    /// [`MAX_SCALE`](Self::MAX_SCALE).
    pub fn to_minor(&self, rounding: Rounding) -> Result<i64> {
        check_amount(&self.amount)?;
        let rounded = big(&self.amount).with_scale_round(i64::from(self.currency.exponent()), rounding.mode());
        let (units, _) = rounded.into_bigint_and_scale();

        units.to_i64().ok_or(MoneyError::Overflow)
    }

    /// The amount in whole minor units, refusing to round.
    ///
    /// # Errors
    ///
    /// [`MoneyError::InexactMinorUnits`] when the amount has more decimal places than the
    /// currency's minor unit, and [`MoneyError::Overflow`] when the result doesn't fit in an `i64`.
    pub fn to_minor_exact(&self) -> Result<i64> {
        check_amount(&self.amount)?;
        if !self.has_currency_precision() {
            return Err(MoneyError::InexactMinorUnits { amount: self.plain_amount(), currency: self.currency });
        }

        self.to_minor(Rounding::HalfEven)
    }

    // ---------------------------------------------------------------- rounding

    /// Rounds to `scale` decimal places. To round to tens or hundreds, use
    /// [`rounded_to_increment`](Self::rounded_to_increment).
    #[must_use]
    pub fn rounded(&self, scale: u8, rounding: Rounding) -> Self {
        if check_amount(&self.amount).is_err() {
            return self.clone();
        }

        Self::new(wrap(big(&self.amount).with_scale_round(i64::from(scale), rounding.mode())), self.currency)
    }

    /// Rounds to the currency's usual number of decimal places: two for `USD`, none for `JPY`.
    ///
    /// This is the explicit step between a calculation and an amount you can charge. It is never
    /// the storage format: money keeps its extra places until you round it.
    #[must_use]
    pub fn rounded_to_currency(&self, rounding: Rounding) -> Self {
        self.rounded(self.currency.exponent_scale(), rounding)
    }

    /// Rounds to [`STORAGE_SCALE`](Self::STORAGE_SCALE) decimal places, which is what the default
    /// `decimal(24, 8)` money columns hold.
    ///
    /// Round before you save. PostgreSQL and MySQL round extra places themselves, silently, while
    /// SQLite keeps them, so an unrounded value can differ between your development and
    /// production databases.
    #[must_use]
    pub fn rounded_to_storage(&self, rounding: Rounding) -> Self {
        self.rounded(Self::STORAGE_SCALE, rounding)
    }

    /// Whether the default `decimal(24, 8)` money column can hold this amount exactly: at most
    /// [`STORAGE_SCALE`](Self::STORAGE_SCALE) decimal places and 16 whole digits.
    ///
    /// [`Money::of`](Self::of) accepts up to [`MAX_DIGITS`](Self::MAX_DIGITS) digits, far more than
    /// the column holds, and a database that can't store a value reports an error (or, in a lenient
    /// MySQL mode, changes it). Check this before saving an amount that came from outside, or use
    /// [`MoneyRule::fits_storage`](crate::MoneyRule::fits_storage) when validating a request.
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// assert!(Money::of("9999999999999999.99999999", Currency::USD)?.fits_storage());
    /// assert!(!Money::of("10000000000000000", Currency::USD)?.fits_storage(), "17 whole digits");
    /// assert!(!Money::of("0.123456789", Currency::USD)?.fits_storage(), "9 decimal places");
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    #[must_use]
    pub fn fits_storage(&self) -> bool {
        if check_amount(&self.amount).is_err() {
            return false;
        }

        let normalized = big(&self.amount.normalized());
        let places = normalized.fractional_digit_count().max(0);
        let whole = i64::try_from(normalized.digits()).unwrap_or(i64::MAX) - normalized.fractional_digit_count();

        places <= i64::from(Self::STORAGE_SCALE) && whole <= 16
    }

    /// Rounds to the nearest multiple of `increment`, for cash rounding.
    ///
    /// ```
    /// use laravel_money::{Currency, Money, Rounding};
    ///
    /// // Swiss cash payments round to 5 rappen.
    /// let total = Money::of("19.97", Currency::CHF)?;
    /// let cash = total.rounded_to_increment(&"0.05".parse()?, Rounding::HalfUp)?;
    /// assert_eq!(cash.to_string(), "19.95 CHF");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`MoneyError::InvalidIncrement`] unless `increment` is greater than zero.
    pub fn rounded_to_increment(&self, increment: &Decimal, rounding: Rounding) -> Result<Self> {
        if *increment <= Decimal::default() {
            return Err(MoneyError::InvalidIncrement);
        }
        check_amount(&self.amount)?;
        check_amount(increment)?;

        let (amount, increment, scale) = same_scale(&big(&self.amount), &big(increment));
        let steps = divide_rounded(&amount, &increment, rounding);

        Ok(Self::new(wrap(BigDecimal::new(steps * increment, scale)), self.currency))
    }

    // ---------------------------------------------------------------- arithmetic

    /// Adds money in the same currency.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when the currencies differ.
    pub fn checked_add(&self, other: &Self) -> Result<Self> {
        self.require_same_currency(other)?;
        check_amount(&self.amount)?;
        check_amount(&other.amount)?;

        Ok(Self::new(&self.amount + &other.amount, self.currency))
    }

    /// Subtracts money in the same currency.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when the currencies differ.
    pub fn checked_sub(&self, other: &Self) -> Result<Self> {
        self.require_same_currency(other)?;
        check_amount(&self.amount)?;
        check_amount(&other.amount)?;

        Ok(Self::new(&self.amount - &other.amount, self.currency))
    }

    /// Adds up money, all of it in `currency`. An empty list adds up to zero.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when an item is in another currency.
    pub fn checked_sum<'a>(currency: Currency, items: impl IntoIterator<Item = &'a Self>) -> Result<Self> {
        items.into_iter().try_fold(Self::zero(currency), |total, item| total.checked_add(item))
    }

    /// The same amount with the opposite sign.
    #[must_use]
    pub fn negated(&self) -> Self {
        Self::new(-&self.amount, self.currency)
    }

    /// The amount without its sign.
    #[must_use]
    pub fn abs(&self) -> Self {
        Self::new(self.amount.abs(), self.currency)
    }

    /// Multiplies the amount by a plain number, such as a tax rate or a quantity. The result keeps
    /// every digit, so round it afterwards.
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// // 12,345 tokens at $0.00000015 per token.
    /// let price = Money::of("0.00000015", Currency::USD)?;
    /// assert_eq!(price.multiplied_by(&12_345.into()).to_string(), "0.00185175 USD");
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    #[must_use]
    pub fn multiplied_by(&self, factor: &Decimal) -> Self {
        Self::new(&self.amount * factor, self.currency)
    }

    /// Multiplies the amount by a whole number, such as a quantity.
    #[must_use]
    pub fn times(&self, quantity: i64) -> Self {
        Self::new(&self.amount * Decimal::from(quantity), self.currency)
    }

    /// Divides the amount by a plain number, rounding the result to `scale` decimal places with
    /// `rounding`. A division often has no exact answer, so the scale and the rounding are required.
    ///
    /// The result is computed with integer arithmetic, so it is exact, including ties.
    ///
    /// # Errors
    ///
    /// [`MoneyError::DivisionByZero`] when `divisor` is zero, and [`MoneyError::OutOfRange`] when
    /// either number is beyond [`MAX_DIGITS`](Self::MAX_DIGITS) or [`MAX_SCALE`](Self::MAX_SCALE).
    pub fn divided_by(&self, divisor: &Decimal, scale: u8, rounding: Rounding) -> Result<Self> {
        if divisor.is_zero() {
            return Err(MoneyError::DivisionByZero);
        }
        check_amount(&self.amount)?;
        check_amount(divisor)?;

        let scale = i64::from(scale);
        let amount = big(&self.amount);
        let divisor = big(divisor);
        let (amount, amount_scale) = amount.as_bigint_and_scale();
        let (divisor, divisor_scale) = divisor.as_bigint_and_scale();
        // amount / divisor = (A / B) * 10^(amount_scale_inverse): bring the target scale into the
        // numerator or the denominator so that both stay integers. Both scales are bounded by
        // `check_amount`, so this arithmetic can't overflow.
        let shift = divisor_scale + scale - amount_scale;
        let (numerator, denominator) = if shift >= 0 {
            (amount.into_owned() * pow10(shift), divisor.into_owned())
        } else {
            (amount.into_owned(), divisor.into_owned() * pow10(-shift))
        };
        let quotient = divide_rounded(&numerator, &denominator, rounding);

        Ok(Self::new(wrap(BigDecimal::new(quotient, scale)), self.currency))
    }

    /// Compares two amounts in the same currency.
    ///
    /// There is no `PartialOrd` for `Money`, because "is 5 USD more than 4 EUR?" has no answer
    /// without an exchange rate.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when the currencies differ.
    pub fn checked_cmp(&self, other: &Self) -> Result<Ordering> {
        self.require_same_currency(other)?;
        check_amount(&self.amount)?;
        check_amount(&other.amount)?;

        Ok(self.amount.cmp(&other.amount))
    }

    /// The smaller of two amounts in the same currency.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when the currencies differ.
    pub fn checked_min(&self, other: &Self) -> Result<Self> {
        Ok(if self.checked_cmp(other)? == Ordering::Greater { other.clone() } else { self.clone() })
    }

    /// The larger of two amounts in the same currency.
    ///
    /// # Errors
    ///
    /// [`MoneyError::CurrencyMismatch`] when the currencies differ.
    pub fn checked_max(&self, other: &Self) -> Result<Self> {
        Ok(if self.checked_cmp(other)? == Ordering::Less { other.clone() } else { self.clone() })
    }

    fn require_same_currency(&self, other: &Self) -> Result<()> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(MoneyError::CurrencyMismatch { left: self.currency, right: other.currency })
        }
    }

    // ---------------------------------------------------------------- splitting

    /// Splits the amount in proportion to `ratios` **without losing or inventing a cent**.
    ///
    /// The parts always add up to exactly the original amount. When the amount doesn't divide
    /// evenly, the leftover smallest units go one each to the first parts that have a non-zero
    /// ratio. The parts use the currency's minor unit, or the amount's own finer precision if it
    /// has one.
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// let bill = Money::of("100.00", Currency::USD)?;
    /// let shares = bill.allocate(&[1, 1, 1])?;
    /// let shares: Vec<_> = shares.iter().map(ToString::to_string).collect();
    /// assert_eq!(shares, ["33.34 USD", "33.33 USD", "33.33 USD"]);
    ///
    /// // 70% / 30%, with an extra part that gets nothing.
    /// let split = bill.allocate(&[70, 30, 0])?;
    /// assert_eq!(split[0].to_string(), "70.00 USD");
    /// assert_eq!(split[2].to_string(), "0.00 USD");
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`MoneyError::InvalidAllocation`] when `ratios` is empty or all zero.
    pub fn allocate(&self, ratios: &[u32]) -> Result<Vec<Self>> {
        if ratios.is_empty() {
            return Err(MoneyError::InvalidAllocation { reason: "at least one ratio is required" });
        }
        check_amount(&self.amount)?;
        let total: u64 = ratios.iter().map(|&ratio| u64::from(ratio)).sum();
        if total == 0 {
            return Err(MoneyError::InvalidAllocation { reason: "the ratios cannot all be zero" });
        }

        let scale = self.amount.normalized().fractional_digit_count().max(i64::from(self.currency.exponent()));
        let (units, _) = big(&self.amount).with_scale(scale).into_bigint_and_scale();
        let negative = units.sign() == Sign::Minus;
        let units = units.abs();

        let mut shares: Vec<BigInt> =
            ratios.iter().map(|&ratio| &units * BigInt::from(ratio) / BigInt::from(total)).collect();
        let allocated: BigInt = shares.iter().sum();
        let mut remainder = &units - allocated;

        for (share, &ratio) in shares.iter_mut().zip(ratios) {
            if remainder.is_zero() {
                break;
            }
            if ratio > 0 {
                *share += BigInt::one();
                remainder -= BigInt::one();
            }
        }

        Ok(shares
            .into_iter()
            .map(|share| {
                let share = if negative { -share } else { share };
                Self::new(wrap(BigDecimal::new(share, scale)), self.currency)
            })
            .collect())
    }

    /// Splits the amount into `parts` equal parts, without losing a cent. See
    /// [`allocate`](Self::allocate).
    ///
    /// # Errors
    ///
    /// [`MoneyError::InvalidAllocation`] when `parts` is zero.
    pub fn split(&self, parts: u32) -> Result<Vec<Self>> {
        if parts == 0 {
            return Err(MoneyError::InvalidAllocation { reason: "cannot split into zero parts" });
        }
        if parts > Self::MAX_SPLIT_PARTS {
            return Err(MoneyError::InvalidAllocation {
                reason: "too many parts; use `allocate` with your own ratios",
            });
        }

        self.allocate(&vec![1; parts as usize])
    }

    // ---------------------------------------------------------------- text

    /// Formats the money for people, such as `$1,234.50`.
    ///
    /// This is the English-style default. Use [`MoneyFormat`] for other separators, symbol
    /// placement, or extra decimal places. Formatting rounds for display only; it never changes the
    /// amount.
    ///
    /// ```
    /// use laravel_money::{Currency, Money};
    ///
    /// assert_eq!(Money::of("1234.5", Currency::USD)?.format(), "$1,234.50");
    /// assert_eq!(Money::of("-5", Currency::EUR)?.format(), "-€5.00");
    /// assert_eq!(Money::of("1500", Currency::JPY)?.format(), "¥1,500");
    /// # Ok::<_, laravel_money::MoneyError>(())
    /// ```
    #[must_use]
    pub fn format(&self) -> String {
        MoneyFormat::default().format(self)
    }

    /// Formats the money with the given [`MoneyFormat`].
    #[must_use]
    pub fn format_with(&self, format: &MoneyFormat) -> String {
        format.format(self)
    }

    /// The amount as plain text, with at least as many decimal places as the currency's minor unit
    /// and never in scientific notation: `19.90`, `1000`, `0.00000123`.
    #[must_use]
    pub fn plain_amount(&self) -> String {
        if check_amount(&self.amount).is_err() {
            // An amount beyond the bounds can only come from `Money::new`. Print it as it is,
            // rather than padding it out to a billion digits.
            return self.amount.to_string();
        }

        let normalized = self.amount.normalized();
        let scale = normalized.fractional_digit_count().max(i64::from(self.currency.exponent()));

        big(&normalized).with_scale(scale).to_plain_string()
    }
}

/// Machine-readable text, such as `19.99 USD`, which [`FromStr`] reads back.
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.plain_amount(), self.currency)
    }
}

impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Money({self})")
    }
}

/// Parses `19.99 USD` or `USD 19.99`.
impl FromStr for Money {
    type Err = MoneyError;

    fn from_str(input: &str) -> Result<Self> {
        let mut parts = input.split_whitespace();
        let (Some(first), Some(second), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(MoneyError::InvalidFormat { input: input.to_owned() });
        };

        let (amount, code) = if first.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            (second, first)
        } else {
            (first, second)
        };

        Ok(Self::new(parse_amount(amount)?, Currency::from_code(code)?))
    }
}

// ---------------------------------------------------------------------------- amounts

mod sealed {
    pub trait Sealed {}
}

/// A value that can become the amount of a [`Money`]: text, a [`Decimal`], or an integer.
///
/// Floats are intentionally not implemented. This trait is sealed.
pub trait IntoAmount: sealed::Sealed {
    /// Converts into an exact decimal amount.
    ///
    /// # Errors
    ///
    /// [`MoneyError::InvalidAmount`] when text isn't a plain decimal number.
    fn into_amount(self) -> Result<Decimal>;
}

impl sealed::Sealed for Decimal {}
impl sealed::Sealed for &Decimal {}
impl sealed::Sealed for &str {}
impl sealed::Sealed for String {}
impl sealed::Sealed for &String {}

impl IntoAmount for Decimal {
    fn into_amount(self) -> Result<Decimal> {
        check_amount(&self)?;

        Ok(self)
    }
}

impl IntoAmount for &Decimal {
    fn into_amount(self) -> Result<Decimal> {
        check_amount(self)?;

        Ok(self.clone())
    }
}

impl IntoAmount for &str {
    fn into_amount(self) -> Result<Decimal> {
        parse_amount(self)
    }
}

impl IntoAmount for String {
    fn into_amount(self) -> Result<Decimal> {
        parse_amount(&self)
    }
}

impl IntoAmount for &String {
    fn into_amount(self) -> Result<Decimal> {
        parse_amount(self)
    }
}

macro_rules! integer_amounts {
    ($($integer:ty),* $(,)?) => {
        $(
            impl sealed::Sealed for $integer {}

            impl IntoAmount for $integer {
                fn into_amount(self) -> Result<Decimal> {
                    Ok(Decimal::from(self))
                }
            }
        )*
    };
}

integer_amounts!(i8, i16, i32, i64, u8, u16, u32, u64);

/// Parses a plain decimal number: an optional sign, digits, and an optional fraction. Surrounding
/// whitespace is trimmed. Spaces inside, thousands separators, underscores, exponents, and `NaN`
/// are all rejected, because money input should be unambiguous.
pub(crate) fn parse_amount(text: &str) -> Result<Decimal> {
    let invalid = || MoneyError::InvalidAmount { input: text.to_owned() };

    let trimmed = text.trim();
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    let mut dots = 0;
    let mut digits = 0;
    for character in unsigned.chars() {
        match character {
            '0'..='9' => digits += 1,
            '.' => dots += 1,
            _ => return Err(invalid()),
        }
    }
    if digits == 0 || dots > 1 {
        return Err(invalid());
    }

    let amount = trimmed.strip_prefix('+').unwrap_or(trimmed).parse::<Decimal>().map_err(|_| invalid())?;
    check_amount(&amount)?;

    Ok(amount)
}

/// Rejects an amount with more digits, or a bigger exponent, than money can sensibly hold.
///
/// Every operation that has to line two numbers up, or pad one out, costs time and memory in
/// proportion to the exponent, so an amount like `1e999999999` must never get that far.
pub(crate) fn check_amount(amount: &Decimal) -> Result<()> {
    let digits = big(amount).digits();
    let scale = amount.fractional_digit_count();

    if digits > Money::MAX_DIGITS || !(-Money::MAX_SCALE..=Money::MAX_SCALE).contains(&scale) {
        return Err(MoneyError::OutOfRange { description: format!("{digits} digits, exponent {}", -scale) });
    }

    Ok(())
}

// ---------------------------------------------------------------------------- integer maths

/// The amount as a `BigDecimal`, which has the rounding and integer access that money needs.
///
/// `laravel-rust` 0.1.1 wraps its decimal and doesn't expose the inner type, so the conversion goes
/// through text, which keeps every digit and the scale.
///
/// # Panics
///
/// Never in practice: every `Decimal` prints as text that `BigDecimal` reads back. If that ever
/// stopped being true, a panic is better than quietly turning an amount into zero.
pub(crate) fn big(amount: &Decimal) -> BigDecimal {
    amount.to_string().parse().expect("a Decimal always prints as text that a BigDecimal can read")
}

/// A `BigDecimal` back as a [`Decimal`]. Only used for results that `check_amount` has already
/// bounded, which are far inside the framework's limits.
///
/// # Panics
///
/// Never in practice, because the results are bounded. As with [`big`], a panic is better than a
/// silent zero.
fn wrap(amount: BigDecimal) -> Decimal {
    amount.to_string().parse().expect("a bounded amount is inside the framework's decimal limits")
}

fn pow10(exponent: i64) -> BigInt {
    BigInt::from(10).pow(u32::try_from(exponent).expect("a power of ten with a sane exponent"))
}

/// Both numbers as integers at the larger of their scales, with that scale.
fn same_scale(a: &BigDecimal, b: &BigDecimal) -> (BigInt, BigInt, i64) {
    let scale = a.fractional_digit_count().max(b.fractional_digit_count()).max(0);
    let (a, _) = a.with_scale(scale).into_bigint_and_scale();
    let (b, _) = b.with_scale(scale).into_bigint_and_scale();

    (a, b, scale)
}

/// `numerator / denominator`, rounded to a whole number with `rounding`. Exact, ties included.
fn divide_rounded(numerator: &BigInt, denominator: &BigInt, rounding: Rounding) -> BigInt {
    use std::ops::Neg;

    // Work with a positive denominator, moving its sign to the numerator.
    let (numerator, denominator) = if denominator.is_negative() {
        (numerator.clone().neg(), denominator.clone().neg())
    } else {
        (numerator.clone(), denominator.clone())
    };

    let quotient = &numerator / &denominator; // truncates toward zero
    let remainder = &numerator - &quotient * &denominator;
    if remainder.is_zero() {
        return quotient;
    }

    let positive = numerator.is_positive();
    let away = if positive { &quotient + 1 } else { &quotient - 1 };
    let twice: BigInt = remainder.abs() * BigInt::from(2);
    let half = twice.cmp(&denominator);

    match rounding {
        Rounding::Down => quotient,
        Rounding::Up => away,
        Rounding::Ceiling => {
            if positive {
                away
            } else {
                quotient
            }
        }
        Rounding::Floor => {
            if positive {
                quotient
            } else {
                away
            }
        }
        Rounding::HalfUp => {
            if half == Ordering::Less {
                quotient
            } else {
                away
            }
        }
        Rounding::HalfDown => {
            if half == Ordering::Greater {
                away
            } else {
                quotient
            }
        }
        Rounding::HalfEven => match half {
            Ordering::Less => quotient,
            Ordering::Greater => away,
            Ordering::Equal => {
                if (&quotient % BigInt::from(2)).is_zero() {
                    quotient
                } else {
                    away
                }
            }
        },
    }
}

#[cfg(test)]
mod tests;
