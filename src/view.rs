//! The `money` filter and function for MiniJinja views.

use laravel::view::minijinja::value::{Kwargs, Value, ValueKind};
use laravel::view::minijinja::{Environment, Error, ErrorKind};

use crate::currency::Currency;
use crate::format::MoneyFormat;
use crate::money::Money;
use crate::serde::SERDE_JSON_NUMBER_TOKEN;

/// Adds `money` as a filter and as a function.
pub(crate) fn register(environment: &mut Environment<'static>) {
    environment.add_filter("money", filter);
    environment.add_function("money", function);
}

fn failure(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, message.into())
}

/// `{{ invoice.total|money }}`, with optional settings:
///
/// - `code=true`: `USD 19.99` instead of `$19.99`
/// - `symbol=false`: just the number
/// - `after=true`: the symbol or code after the number
/// - `decimals=0`: exactly that many decimal places
/// - `min_decimals=2, max_decimals=8`: a range of decimal places
/// - `decimal_separator=","` and `group_separator="."` (use `""` for no grouping)
/// - `currency="USD"`: the currency, when the value is only an amount. When the value already has
///   a currency, the two must agree, or it is an error.
fn filter(value: Value, kwargs: Kwargs) -> Result<String, Error> {
    let currency: Option<String> = kwargs.get("currency")?;
    let money = to_money(&value, currency.as_deref())?;

    render(&money, &kwargs)
}

/// `{{ money("19.99", "USD") }}`, with the same optional settings as the filter.
fn function(amount: Value, currency: String, kwargs: Kwargs) -> Result<String, Error> {
    let money = to_money(&amount, Some(&currency))?;

    render(&money, &kwargs)
}

fn render(money: &Money, kwargs: &Kwargs) -> Result<String, Error> {
    let mut format = MoneyFormat::new();

    if kwargs.get::<Option<bool>>("code")?.unwrap_or(false) {
        format = format.code();
    }
    if !kwargs.get::<Option<bool>>("symbol")?.unwrap_or(true) {
        format = format.no_symbol();
    }
    if kwargs.get::<Option<bool>>("after")?.unwrap_or(false) {
        format = format.symbol_after();
    }
    let decimals = kwargs.get::<Option<u8>>("decimals")?;
    let min = kwargs.get::<Option<u8>>("min_decimals")?;
    let max = kwargs.get::<Option<u8>>("max_decimals")?;
    if decimals.is_some() && (min.is_some() || max.is_some()) {
        return Err(failure("use either `decimals`, or `min_decimals` and `max_decimals`, not both"));
    }
    if let Some(decimals) = decimals {
        format = format.fraction_digits(decimals);
    }
    if min.is_some() || max.is_some() {
        let exponent = money.currency().exponent_scale();
        let max = max.unwrap_or(exponent.max(min.unwrap_or(0)));
        format = format.fraction_range(min.unwrap_or(exponent.min(max)), max);
    }
    if let Some(separator) = kwargs.get::<Option<String>>("decimal_separator")? {
        format = format.decimal_separator(single(&separator, "decimal_separator")?);
    }
    if let Some(separator) = kwargs.get::<Option<String>>("group_separator")? {
        format = if separator.is_empty() {
            format.no_grouping()
        } else {
            format.group_separator(single(&separator, "group_separator")?)
        };
    }
    kwargs.assert_all_used()?;

    Ok(format.format(money))
}

fn single(text: &str, name: &str) -> Result<char, Error> {
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => Ok(character),
        _ => Err(failure(format!("`{name}` must be a single character"))),
    }
}

/// With serde_json's exact numbers on, a number reaches MiniJinja as this one-key map. Its value
/// is the number's text, so money can still read it without passing through a float.
fn exact_number_text(value: &Value) -> Option<String> {
    if value.kind() != ValueKind::Map || value.len() != Some(1) {
        return None;
    }

    let number = value.get_item(&Value::from(SERDE_JSON_NUMBER_TOKEN)).ok()?;
    if number.is_undefined() { None } else { number.as_str().map(ToOwned::to_owned) }
}

/// Reads money from a serialized `Money` (an object), from text such as `19.99 USD`, or from an
/// amount plus the `currency` setting. A float is refused, even a whole one such as `20.0`:
/// amounts must come as text or integers, so a template never launders a rounding error into money.
fn to_money(value: &Value, currency: Option<&str>) -> Result<Money, Error> {
    let requested = currency.map(Currency::from_code).transpose().map_err(|error| failure(error.to_string()))?;

    let money = match value.kind() {
        ValueKind::Map if exact_number_text(value).is_some() => match requested {
            Some(code) => amount_with(value, code)?,
            None => return Err(failure("a number needs a currency, such as `|money(currency=\"USD\")`")),
        },
        ValueKind::Map => {
            let amount = value.get_attr("amount")?;
            let code = value.get_attr("currency")?;
            let code = code.as_str().ok_or_else(|| failure("the money's currency must be text"))?;
            let code = Currency::from_code(code).map_err(|error| failure(error.to_string()))?;

            amount_with(&amount, code)?
        }
        ValueKind::String => {
            let text = value.as_str().unwrap_or_default();
            match (text.parse::<Money>(), requested) {
                (Ok(money), _) => money,
                (Err(_), Some(code)) => amount_with(value, code)?,
                (Err(error), None) => return Err(failure(error.to_string())),
            }
        }
        ValueKind::Number => match requested {
            Some(code) => amount_with(value, code)?,
            None => return Err(failure("a number needs a currency, such as `|money(currency=\"USD\")`")),
        },
        _ => return Err(failure("`money` expects money, such as an invoice total")),
    };

    if let Some(requested) = requested
        && requested != money.currency()
    {
        return Err(failure(format!("the value is in {} but `currency=\"{requested}\"` was given", money.currency())));
    }

    Ok(money)
}

fn amount_with(amount: &Value, currency: Currency) -> Result<Money, Error> {
    if let Some(text) = exact_number_text(amount) {
        return Money::of(text, currency).map_err(|error| failure(error.to_string()));
    }

    match amount.kind() {
        ValueKind::String => Money::of(amount.as_str().unwrap_or_default(), currency),
        ValueKind::Number if amount.is_integer() => match i64::try_from(amount.clone()) {
            Ok(integer) => Money::of(integer, currency),
            Err(_) => return Err(failure("a whole-number amount must fit in 64 bits")),
        },
        ValueKind::Number => {
            return Err(failure("pass fractional amounts as text, such as \"19.99\", never as a float"));
        }
        _ => return Err(failure("the money's amount must be text or a whole number")),
    }
    .map_err(|error| failure(error.to_string()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value as Json, json};

    use super::*;

    fn render(template: &str, context: Json) -> Result<String, Error> {
        let mut environment = Environment::new();
        register(&mut environment);

        environment.render_str(template, Value::from_serialize(&context))
    }

    fn money(amount: &str, currency: Currency) -> Json {
        serde_json::to_value(Money::of(amount, currency).unwrap()).unwrap()
    }

    fn refusal(template: &str, context: Json) -> String {
        render(template, context).expect_err(template).to_string()
    }

    #[test]
    fn formats_money_values_and_text() {
        let context = json!({ "total": money("1234.5", Currency::USD), "text": "19.99 EUR" });

        assert_eq!(render("{{ total|money }}", context.clone()).unwrap(), "$1,234.50");
        assert_eq!(render("{{ text|money }}", context.clone()).unwrap(), "€19.99");
        assert_eq!(render(r#"{{ money("5", "GBP") }}"#, context).unwrap(), "£5.00");
    }

    #[test]
    fn every_float_is_refused_even_a_whole_one() {
        // 20.0 may be exactly twenty, but a template can't tell that from `0.1 * 200`, and a
        // rounding error must never become money. An integer is fine.
        assert_eq!(render(r#"{{ 20|money(currency="USD") }}"#, json!({})).unwrap(), "$20.00");
        assert!(refusal(r#"{{ 20.0|money(currency="USD") }}"#, json!({})).contains("never as a float"));
        assert!(refusal(r#"{{ (0.1 + 0.2)|money(currency="USD") }}"#, json!({})).contains("never as a float"));
        assert!(refusal(r#"{{ 19.99|money(currency="USD") }}"#, json!({})).contains("never as a float"));
    }

    #[test]
    fn explains_why_it_refused() {
        let context = json!({ "total": money("1", Currency::USD) });

        assert!(refusal("{{ 19|money }}", json!({})).contains("needs a currency"));
        assert!(refusal(r#"{{ "abc"|money }}"#, json!({})).contains("not money"));
        assert!(refusal(r#"{{ "19.99"|money(currency="ZZZ") }}"#, json!({})).contains("ISO 4217"));
        assert!(refusal(r#"{{ total|money(decimal_separator="ab") }}"#, context.clone()).contains("single character"));
        assert!(refusal(r#"{{ total|money(group_separator="ab") }}"#, context.clone()).contains("single character"));
        assert!(refusal("{{ none|money }}", json!({})).contains("expects money"));
        assert!(refusal("{{ [1]|money }}", json!({})).contains("expects money"));
        assert!(render("{{ total|money(unknown=1) }}", context).is_err());
    }

    #[test]
    fn a_json_number_is_exact_where_possible_and_never_a_float() {
        // A float written in the template itself is always a float.
        let native = refusal(r#"{{ {"amount": 19.99, "currency": "USD"}|money }}"#, json!({}));
        assert!(native.contains("never as a float"), "{native}");

        // Without serde_json's exact numbers, a JSON number reaches the template as a float and is
        // refused. With them, its digits survive through MiniJinja's one-key number representation.
        let object = serde_json::from_str::<Json>(r#"{"amount":0.30000000000000004,"currency":"USD"}"#).unwrap();
        match render("{{ total|money(max_decimals=17) }}", json!({ "total": object })) {
            Ok(rendered) => assert_eq!(rendered, "$0.30000000000000004"),
            Err(error) => {
                let error = error.to_string();
                assert!(
                    error.contains("never as a float") || error.contains("must be text or a whole number"),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn a_currency_that_disagrees_with_the_value_is_an_error() {
        let context = json!({ "total": money("5", Currency::USD), "text": "5 USD" });

        assert_eq!(render(r#"{{ total|money(currency="USD") }}"#, context.clone()).unwrap(), "$5.00");
        assert_eq!(render(r#"{{ text|money(currency="usd") }}"#, context.clone()).unwrap(), "$5.00");
        for template in [r#"{{ total|money(currency="EUR") }}"#, r#"{{ text|money(currency="EUR") }}"#] {
            let message = refusal(template, context.clone());
            assert!(message.contains("USD") && message.contains("EUR"), "{message}");
        }
        assert!(refusal(r#"{{ money("5 USD", "EUR") }}"#, json!({})).contains("was given"));
    }

    #[test]
    fn contradictory_decimal_settings_are_an_error() {
        let context = json!({ "total": money("1.5", Currency::USD) });

        assert!(refusal("{{ total|money(decimals=2, max_decimals=8) }}", context.clone()).contains("not both"));
        assert!(render("{{ total|money(decimals=300) }}", context).is_err(), "more than 255 places");
    }

    #[test]
    fn range_settings_default_sensibly() {
        let context = json!({ "total": money("1.5", Currency::USD), "tiny": money("0.00185175", Currency::USD) });

        assert_eq!(render("{{ tiny|money(max_decimals=8) }}", context.clone()).unwrap(), "$0.00185175");
        assert_eq!(render("{{ total|money(max_decimals=8) }}", context.clone()).unwrap(), "$1.50");
        assert_eq!(render("{{ total|money(min_decimals=4) }}", context.clone()).unwrap(), "$1.5000");
        assert_eq!(render("{{ total|money(min_decimals=0, max_decimals=2) }}", context).unwrap(), "$1.5");
    }
}
