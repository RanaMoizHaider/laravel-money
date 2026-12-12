//! `Money` as JSON: `{"amount": "19.99", "currency": "USD"}`.
//!
//! The amount is always a **string**, so a JavaScript client never turns it into a float. When
//! reading, the amount may be a string or a JSON number, and money may also arrive as the text
//! `"19.99 USD"`, which is convenient for query strings and form fields.
//!
//! Reading is as strict as [`Money::of`](crate::Money::of): the amount must be a plain decimal,
//! within [`Money::MAX_DIGITS`](crate::Money::MAX_DIGITS) and
//! [`Money::MAX_SCALE`](crate::Money::MAX_SCALE). In a request, the framework hands a JSON number
//! over as its text, so it never passes through a float. A float that does reach the deserializer,
//! from `serde_json` without its `arbitrary_precision` feature or a format such as MessagePack, is
//! refused.
//!
//! Reading needs a self-describing format such as JSON. A compact binary format that carries no
//! field names, such as bincode or postcard, can write a `Money` but can't read one back, so keep
//! money in JSON when it goes into a cache or a queue payload.

use std::fmt;

use laravel::numeric::Decimal;
use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::currency::Currency;
use crate::money::{Money, parse_amount};

pub(crate) const SERDE_JSON_NUMBER_TOKEN: &str = "$serde_json::private::Number";

impl Serialize for Money {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("Money", 2)?;
        // Plain text, never `1.23E-6`, and never fewer places than the currency's minor unit.
        state.serialize_field("amount", &self.plain_amount())?;
        state.serialize_field("currency", &self.currency())?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(MoneyVisitor)
    }
}

/// An amount, read strictly.
struct Amount(Decimal);

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(AmountVisitor).map(Self)
    }
}

struct AmountVisitor;

impl<'de> Visitor<'de> for AmountVisitor {
    type Value = Decimal;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an amount, as text such as \"19.99\" or a JSON number")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Decimal, E> {
        parse_amount(text).map_err(E::custom)
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<Decimal, E> {
        Ok(Decimal::from(number))
    }

    fn visit_u64<E: de::Error>(self, number: u64) -> Result<Decimal, E> {
        Ok(Decimal::from(number))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Decimal, E> {
        Err(E::custom("an amount must be text or an exact number, never a float"))
    }

    // With exact numbers on, serde_json hands a fractional JSON number to a visitor as a one-key
    // map. Its value is the number's text, which `Decimal` reads without passing through a float.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Decimal, A::Error> {
        match map.next_key::<&str>()? {
            Some(SERDE_JSON_NUMBER_TOKEN) => {
                let text = map.next_value::<String>()?;
                parse_amount(&text).map_err(de::Error::custom)
            }
            _ => Err(de::Error::invalid_type(de::Unexpected::Map, &self)),
        }
    }
}

struct MoneyVisitor;

impl<'de> Visitor<'de> for MoneyVisitor {
    type Value = Money;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("money, as `{\"amount\": \"19.99\", \"currency\": \"USD\"}` or the text `19.99 USD`")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Money, E> {
        text.parse().map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Money, A::Error> {
        const FIELDS: &[&str] = &["amount", "currency"];

        let mut amount: Option<Decimal> = None;
        let mut currency: Option<Currency> = None;

        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "amount" => {
                    if amount.is_some() {
                        return Err(de::Error::duplicate_field("amount"));
                    }
                    amount = Some(
                        map.next_value::<Amount>()
                            .map_err(|error| de::Error::custom(format_args!("the amount is not valid: {error}")))?
                            .0,
                    );
                }
                "currency" => {
                    if currency.is_some() {
                        return Err(de::Error::duplicate_field("currency"));
                    }
                    currency = Some(map.next_value()?);
                }
                // With exact numbers on, serde_json hands a bare number to us as a one-key map.
                key if key.starts_with("$serde_json::private") => {
                    return Err(de::Error::invalid_type(de::Unexpected::Other("number"), &self));
                }
                other => return Err(de::Error::unknown_field(other, FIELDS)),
            }
        }

        Ok(Money::new(
            amount.ok_or_else(|| de::Error::missing_field("amount"))?,
            currency.ok_or_else(|| de::Error::missing_field("currency"))?,
        ))
    }
}
