use std::fmt;

use crate::Currency;

/// What can go wrong when working with [`Money`](crate::Money).
///
/// Every fallible operation returns this error, so bad input from a user, a request, or a database
/// row is something you handle rather than a panic. Amounts are bounded
/// ([`Money::MAX_DIGITS`](crate::Money::MAX_DIGITS) and
/// [`Money::MAX_SCALE`](crate::Money::MAX_SCALE)), and the operations that could otherwise be asked
/// to build an enormous number return [`OutOfRange`](Self::OutOfRange) instead. The enum is
/// `#[non_exhaustive]`: match it with a wildcard arm.
///
/// It implements [`std::error::Error`], so `?` converts it into `laravel::Error` in a handler.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MoneyError {
    /// Two amounts in different currencies were added, subtracted, or compared. Convert one of
    /// them with an exchange rate first.
    CurrencyMismatch {
        /// The currency of the left-hand amount.
        left: Currency,
        /// The currency of the right-hand amount.
        right: Currency,
    },
    /// The text isn't a plain decimal number, such as `19.99`.
    InvalidAmount {
        /// The text that was given.
        input: String,
    },
    /// The text isn't an [ISO 4217](https://en.wikipedia.org/wiki/ISO_4217) currency code.
    UnknownCurrency {
        /// The code that was given.
        code: String,
    },
    /// The text isn't money, such as `19.99 USD` or `USD 19.99`.
    InvalidFormat {
        /// The text that was given.
        input: String,
    },
    /// The amount has more digits, or a larger exponent, than money can sensibly hold: more than
    /// [`Money::MAX_DIGITS`](crate::Money::MAX_DIGITS) digits, or an exponent beyond
    /// [`Money::MAX_SCALE`](crate::Money::MAX_SCALE). Something like `1e999999999` is rejected here
    /// instead of being allowed to exhaust memory later.
    OutOfRange {
        /// A short description of the amount that was too large or too precise.
        description: String,
    },
    /// A division by zero.
    DivisionByZero,
    /// An amount in minor units doesn't fit in an `i64`.
    Overflow,
    /// The amount has more decimal places than the currency's minor unit, so converting it to
    /// whole minor units would lose value. Round it first, or use [`Money::to_minor`](crate::Money::to_minor)
    /// with an explicit [`Rounding`](crate::Rounding).
    InexactMinorUnits {
        /// The amount, as plain text.
        amount: String,
        /// Its currency.
        currency: Currency,
    },
    /// A rounding increment that isn't greater than zero.
    InvalidIncrement,
    /// An allocation that can't be made, such as no ratios, or ratios that are all zero.
    InvalidAllocation {
        /// Why.
        reason: &'static str,
    },
    /// Only one of the amount and currency columns had a value.
    IncompleteColumns,
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CurrencyMismatch { left, right } => {
                write!(f, "cannot combine {left} and {right} amounts without an exchange rate")
            }
            Self::InvalidAmount { input } => write!(f, "`{input}` is not a valid amount"),
            Self::UnknownCurrency { code } => write!(f, "`{code}` is not a valid ISO 4217 currency code"),
            Self::InvalidFormat { input } => {
                write!(f, "`{input}` is not money; expected an amount and a currency, such as `19.99 USD`")
            }
            Self::OutOfRange { description } => {
                write!(f, "the amount is too large or too precise to be money ({description})")
            }
            Self::DivisionByZero => f.write_str("cannot divide money by zero"),
            Self::Overflow => f.write_str("the amount in minor units does not fit in an i64"),
            Self::InexactMinorUnits { amount, currency } => {
                write!(f, "{amount} {currency} has more decimal places than {currency}'s minor unit; round it first")
            }
            Self::InvalidIncrement => f.write_str("a rounding increment must be greater than zero"),
            Self::InvalidAllocation { reason } => write!(f, "cannot allocate: {reason}"),
            Self::IncompleteColumns => f.write_str("the amount and currency must both have a value, or both be empty"),
        }
    }
}

impl std::error::Error for MoneyError {}

/// A `Result` whose error is [`MoneyError`].
pub type Result<T, E = MoneyError> = std::result::Result<T, E>;
