//! A validation rule for money in a request.

use laravel::numeric::Decimal;
use laravel::validation::{Field, InputValue, Message, RuleError, ValidationRule};

use crate::currency::{Currency, IntoCurrency};
use crate::error::MoneyError;
use crate::format::MoneyFormat;
use crate::money::{IntoAmount, Money};
use crate::schema::{DEFAULT_PRECISION, DEFAULT_SCALE};

/// The message templates that [`MoneyRule`] rejects with, so that a translation layer can
/// recognise and translate them. `:attribute` is the field's name; the other placeholders are
/// named in each constant.
pub mod messages {
    /// The input isn't money.
    pub const INVALID: &str = "The :attribute field must be a valid amount of money.";
    /// The currency isn't in the allowed list. Placeholder: `:currencies`.
    pub const CURRENCY: &str = "The :attribute field must be in one of these currencies: :currencies.";
    /// Below the minimum. Placeholder: `:min`.
    pub const MIN: &str = "The :attribute field must be at least :min.";
    /// Above the maximum. Placeholder: `:max`.
    pub const MAX: &str = "The :attribute field must not be greater than :max.";
    /// Not greater than zero.
    pub const POSITIVE: &str = "The :attribute field must be greater than zero.";
    /// Below zero.
    pub const NON_NEGATIVE: &str = "The :attribute field must not be negative.";
    /// Too many decimal places. Placeholder: `:decimals`.
    pub const DECIMALS: &str = "The :attribute field must have at most :decimals decimal places.";
    /// More whole digits than a money column holds.
    pub const TOO_LARGE: &str = "The :attribute field is too large.";
}

/// Validates that a submitted field is money, and optionally that it is in an allowed currency,
/// within a range, and no more precise than it should be.
///
/// The field may be an object, `{"amount": "19.99", "currency": "USD"}` (the amount may be a
/// string or a number), or the text `19.99 USD`. A field that is missing or `null` passes, so
/// combine it with `required` where it is mandatory.
///
/// ```ignore
/// use laravel_money::{Money, MoneyRule};
///
/// #[derive(serde::Deserialize, laravel::validation::Validate)]
/// struct NewInvoice {
///     #[validate(required, MoneyRule::new().currencies(["USD", "EUR"]).positive().currency_precision().fits_storage())]
///     total: Money,
/// }
/// ```
///
/// # Things to know
///
/// - **`min` and `max` compare the amount only, not the currency.** `min("10")` means at least 10
///   in whatever currency was submitted, so pair it with [`currencies`](Self::currencies) when the
///   limit is in one currency.
/// - **Add [`fits_storage`](Self::fits_storage)** when the amount will be saved in the default
///   `decimal(24, 8)` column. Without it, a huge amount passes validation and fails in the
///   database, which is a server error instead of a validation message.
/// - **A mistake in the rule itself** (an unknown currency code, an unparsable limit) never panics.
///   The rule returns the mistake as a server error when it first runs, so it shows up in your
///   logs and tests rather than as a confusing validation message.
///
/// Rejected fields use the English templates in [`messages`], which a localisation layer can
/// translate.
#[derive(Clone, Debug, Default)]
pub struct MoneyRule {
    currencies: Option<Vec<Currency>>,
    min: Option<Decimal>,
    max: Option<Decimal>,
    positive: bool,
    non_negative: bool,
    max_decimals: Option<u32>,
    currency_precision: bool,
    fits_storage: bool,
    mistake: Option<MoneyError>,
}

impl MoneyRule {
    /// A rule that only checks that the field is money.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Only accept these currencies, given as [`Currency`] values or as codes such as `"USD"`.
    ///
    /// A code that isn't an ISO 4217 currency is a mistake in the rule: it is reported as a server
    /// error when the rule first runs.
    #[must_use]
    pub fn currencies<I, C>(mut self, currencies: I) -> Self
    where
        I: IntoIterator<Item = C>,
        C: IntoCurrency,
    {
        let mut allowed = Vec::new();
        for currency in currencies {
            match currency.into_currency() {
                Ok(currency) => allowed.push(currency),
                Err(error) => self.mistake = self.mistake.or(Some(error)),
            }
        }
        self.currencies = Some(allowed);
        self
    }

    /// Reject amounts below `min`. The limit applies to the amount in any currency.
    ///
    /// A limit that isn't a valid amount is a mistake in the rule: it is reported as a server error
    /// when the rule first runs.
    #[must_use]
    pub fn min(mut self, min: impl IntoAmount) -> Self {
        match min.into_amount() {
            Ok(min) => self.min = Some(min),
            Err(error) => self.mistake = self.mistake.or(Some(error)),
        }
        self
    }

    /// Reject amounts above `max`. The limit applies to the amount in any currency.
    ///
    /// A limit that isn't a valid amount is a mistake in the rule: it is reported as a server error
    /// when the rule first runs.
    #[must_use]
    pub fn max(mut self, max: impl IntoAmount) -> Self {
        match max.into_amount() {
            Ok(max) => self.max = Some(max),
            Err(error) => self.mistake = self.mistake.or(Some(error)),
        }
        self
    }

    /// Reject zero and negative amounts.
    #[must_use]
    pub const fn positive(mut self) -> Self {
        self.positive = true;
        self
    }

    /// Reject negative amounts. Zero is allowed.
    #[must_use]
    pub const fn non_negative(mut self) -> Self {
        self.non_negative = true;
        self
    }

    /// Reject amounts with more than `decimals` decimal places.
    #[must_use]
    pub const fn max_decimals(mut self, decimals: u32) -> Self {
        self.max_decimals = Some(decimals);
        self
    }

    /// Reject amounts with more decimal places than the submitted currency's minor unit: no
    /// half-cents in dollars, no fractions of a yen.
    #[must_use]
    pub const fn currency_precision(mut self) -> Self {
        self.currency_precision = true;
        self
    }

    /// Reject amounts that the default `decimal(24, 8)` money column can't hold: more than eight
    /// decimal places, or more than sixteen whole digits.
    #[must_use]
    pub const fn fits_storage(mut self) -> Self {
        self.fits_storage = true;
        self
    }
}

impl ValidationRule for MoneyRule {
    /// A misconfigured rule runs even when the field is missing, so its mistake is reported on
    /// every request that validates the struct instead of waiting for someone to submit a value.
    /// A correct rule never does: it leaves missing fields to `required`.
    fn implicit(&self) -> bool {
        self.mistake.is_some()
    }

    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        if let Some(mistake) = &self.mistake {
            return Err(RuleError::from(std::io::Error::other(format!(
                "the MoneyRule for `{}` is misconfigured: {mistake}",
                field.name
            ))));
        }

        let Some(value) = field.value else { return Ok(()) };
        if value.is_null() {
            return Ok(());
        }

        let Some(money) = read_money(value) else {
            return Err(field.reject(messages::INVALID));
        };

        if let Some(allowed) = &self.currencies
            && !allowed.contains(&money.currency())
        {
            let list = allowed.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            return Err(field.reject(Message::new(messages::CURRENCY).with("currencies", list)));
        }

        if self.positive && !money.is_positive() {
            return Err(field.reject(messages::POSITIVE));
        }
        if self.non_negative && money.is_negative() {
            return Err(field.reject(messages::NON_NEGATIVE));
        }
        if let Some(min) = &self.min
            && money.amount() < min
        {
            return Err(field.reject(Message::new(messages::MIN).with("min", limit(min, &money))));
        }
        if let Some(max) = &self.max
            && money.amount() > max
        {
            return Err(field.reject(Message::new(messages::MAX).with("max", limit(max, &money))));
        }

        let normalized = money.amount().normalized();
        let places = normalized.fractional_digit_count().max(0);
        let allowed_places = [
            self.max_decimals,
            self.currency_precision.then(|| money.currency().exponent()),
            self.fits_storage.then_some(u32::from(DEFAULT_SCALE)),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(allowed) = allowed_places
            && places > i64::from(allowed)
        {
            return Err(field.reject(Message::new(messages::DECIMALS).with("decimals", allowed.to_string())));
        }

        if self.fits_storage {
            // Whole digits are the digits left of the decimal point.
            let whole = i64::try_from(crate::money::big(&normalized).digits()).unwrap_or(i64::MAX)
                - normalized.fractional_digit_count();
            if whole > i64::from(DEFAULT_PRECISION - DEFAULT_SCALE) {
                return Err(field.reject(messages::TOO_LARGE));
            }
        }

        Ok(())
    }
}

/// A limit as text for a message, with every decimal place it has, never rounded to the
/// currency's minor unit: a limit of `0.005` must not read as `$0.01`.
fn limit(amount: &Decimal, money: &Money) -> String {
    let exponent = money.currency().exponent_scale();
    let places = u8::try_from(amount.normalized().fractional_digit_count().clamp(0, 8)).unwrap_or(8);

    MoneyFormat::new()
        .fraction_range(exponent, places.max(exponent))
        .format(&Money::new(amount.clone(), money.currency()))
}

/// Reads money from `19.99 USD` text, or from an object with an `amount` and a `currency`.
fn read_money(value: &InputValue) -> Option<Money> {
    match value {
        InputValue::String(text) => text.parse().ok(),
        InputValue::Object(object) => {
            let amount = match object.get("amount")? {
                InputValue::String(text) => text.clone(),
                InputValue::Number(number) => number.to_string(),
                _ => return None,
            };
            let currency = object.get("currency")?.as_str()?;
            if object.len() != 2 {
                return None;
            }

            Money::of(amount, Currency::from_code(currency).ok()?).ok()
        }
        _ => None,
    }
}

/// Lets `Money` be a field of a validated struct (`laravel-rust` 0.1.1 and later), where the
/// framework hands rules the value as JSON: `{"amount": "19.99", "currency": "USD"}`.
impl laravel::validation::__private::Project for Money {
    fn project<'a>(
        &'a self,
        _raw: Option<&'a InputValue>,
        _path: &str,
        _context: &laravel::validation::__private::ProjectContext,
    ) -> laravel::validation::__private::Decoded<'a> {
        laravel::validation::__private::project_json(self)
    }
}
