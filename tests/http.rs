//! The validation rule and the template filter, through real requests.

#[cfg(feature = "minijinja")]
use std::path::{Path, PathBuf};
#[cfg(feature = "minijinja")]
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::config::Env;
use laravel::http::Json;
use laravel::routing::Router;
use laravel::testing::MakesHttpRequests;
use laravel::validation::{Valid, Validate};
#[cfg(feature = "minijinja")]
use laravel::view::{data, view};
#[cfg(feature = "minijinja")]
use laravel_money::MoneyExt;
use laravel_money::{Currency, Money, MoneyRule};
use serde::Deserialize;
use serde_json::json;

// ---------------------------------------------------------------------------- validation

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct NewInvoice {
    #[validate(required, MoneyRule::new().currencies(["USD", "EUR"]).positive().currency_precision())]
    total: Money,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct NewCharge {
    #[validate(required, MoneyRule::new().min("1").max("5000").non_negative())]
    amount: Money,
    #[validate(MoneyRule::new().max_decimals(0))]
    #[allow(dead_code)]
    tip: Option<Money>,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct NewPrice {
    #[validate(required, MoneyRule::new().currency_precision())]
    price: Money,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct Stored {
    #[validate(required, MoneyRule::new().fits_storage())]
    value: Money,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct Limits {
    #[validate(MoneyRule::new().max("0.005"))]
    #[allow(dead_code)]
    small: Option<Money>,
    #[validate(MoneyRule::new().min("0.005"))]
    #[allow(dead_code)]
    big: Option<Money>,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct TypedCurrencies {
    #[validate(MoneyRule::new().currencies([Currency::USD, Currency::EUR]))]
    #[allow(dead_code)]
    typed: Option<Money>,
    #[validate(MoneyRule::new().currencies(vec![String::from("JPY")]))]
    #[allow(dead_code)]
    owned: Option<Money>,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct BrokenCurrency {
    #[validate(MoneyRule::new().currencies(["USD", "ZZZ"]))]
    #[allow(dead_code)]
    total: Option<Money>,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct BrokenLimit {
    #[validate(MoneyRule::new().min("abc"))]
    #[allow(dead_code)]
    total: Option<Money>,
}

fn api() -> Application {
    Application::configure()
        .replace_env(Env::default())
        .with_routing(|routing, _| {
            routing.routes(|route: &mut Router| {
                route.post("/invoices", |Valid(input): Valid<NewInvoice>| async move { Json(input.total) });
                route.post("/charges", |Valid(input): Valid<NewCharge>| async move { Json(input.amount) });
                route.post("/prices", |Valid(input): Valid<NewPrice>| async move { Json(input.price) });
                route.post("/stored", |Valid(input): Valid<Stored>| async move { Json(input.value) });
                route.post("/limits", |Valid(_): Valid<Limits>| async { "ok" });
                route.post("/typed", |Valid(_): Valid<TypedCurrencies>| async { "ok" });
                route.post("/broken-currency", |Valid(_): Valid<BrokenCurrency>| async { "ok" });
                route.post("/broken-limit", |Valid(_): Valid<BrokenLimit>| async { "ok" });
                // No rule at all: just decoding.
                route.post("/echo", |Json(money): Json<Money>| async move { Json(money) });
            });
        })
        .create()
}

async fn post(app: &Application, uri: &str, body: serde_json::Value) -> laravel::testing::TestResponse {
    app.post(uri).header("accept", "application/json").json(body).await
}

/// The messages for a field of a 422 response.
fn errors(response: &laravel::testing::TestResponse, field: &str) -> serde_json::Value {
    response.json()["errors"][field].clone()
}

#[tokio::test]
async fn accepts_money_as_an_object_with_a_string_or_a_number_amount() {
    let app = api();

    for body in [
        json!({"total": {"amount": "19.99", "currency": "USD"}}),
        json!({"total": {"amount": 19.99, "currency": "usd"}}),
        json!({"total": "19.99 USD"}),
        json!({"total": "USD 19.99"}),
    ] {
        let response = post(&app, "/invoices", body.clone()).await;
        response.assert_ok();
        assert_eq!(response.json(), json!({"amount": "19.99", "currency": "USD"}), "{body}");
    }
}

/// A float would turn this into `0.3`. Decoding must keep all seventeen digits.
#[tokio::test]
async fn a_json_number_amount_never_passes_through_a_float() {
    let app = api();
    let digits = "0.30000000000000004";

    let direct = app
        .post("/echo")
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .body(format!(r#"{{"amount":{digits},"currency":"USD"}}"#))
        .await;
    direct.assert_ok();
    assert_eq!(direct.json()["amount"], digits, "decoded as a request body");

    // Through validation, the same number is refused for its precision, rather than rounded.
    let validated = app
        .post("/invoices")
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .body(format!(r#"{{"total":{{"amount":{digits},"currency":"USD"}}}}"#))
        .await;
    validated.assert_status(422);
    assert_eq!(errors(&validated, "total"), json!(["The total field must have at most 2 decimal places."]));
}

#[tokio::test]
async fn rejects_input_that_is_not_money_with_one_clear_message() {
    let app = api();
    // The framework hides messages from a type's own deserializer, so a field that is not money reads as invalid.
    let invalid = json!(["The total field is invalid."]);

    for body in [
        json!({"total": "twenty dollars"}),
        json!({"total": {"amount": "abc", "currency": "USD"}}),
        json!({"total": 19.99}),
        json!({"total": [1, 2]}),
        json!({"total": true}),
        json!({"total": {"amount": true, "currency": "USD"}}),
    ] {
        let response = post(&app, "/invoices", body.clone()).await;
        response.assert_status(422);
        assert_eq!(errors(&response, "total"), invalid, "{body}");
    }
}

/// Typed decoding adds a message about the broken part, next to the rule's own.
#[tokio::test]
async fn names_the_broken_part_of_an_object() {
    let app = api();

    let currency = post(&app, "/invoices", json!({"total": {"amount": "19.99", "currency": "ZZZ"}})).await;
    currency.assert_status(422);
    assert_eq!(errors(&currency, "total"), json!(["The total field must be a valid amount of money."]));
    assert!(errors(&currency, "total.currency")[0].as_str().unwrap().contains("total.currency"));

    let missing = post(&app, "/invoices", json!({"total": {"amount": "19.99"}})).await;
    missing.assert_status(422);
    assert_eq!(errors(&missing, "total.currency"), json!(["The total.currency field is required."]));

    let extra = post(&app, "/invoices", json!({"total": {"amount": "19.99", "currency": "USD", "note": "x"}})).await;
    extra.assert_status(422);
    assert_eq!(errors(&extra, "total.note"), json!(["The total.note field is prohibited."]));
}

#[tokio::test]
async fn a_missing_field_fails_required() {
    let response = post(&api(), "/invoices", json!({})).await;

    response.assert_status(422);
    assert_eq!(errors(&response, "total"), json!(["The total field is required."]));
}

#[tokio::test]
async fn restricts_the_currency() {
    let response = post(&api(), "/invoices", json!({"total": "19.99 GBP"})).await;

    response.assert_status(422);
    assert_eq!(errors(&response, "total"), json!(["The total field must be in one of these currencies: USD, EUR."]));
}

#[tokio::test]
async fn enforces_sign_and_range() {
    let app = api();
    let message =
        |response: &laravel::testing::TestResponse, field| errors(response, field)[0].as_str().unwrap().to_owned();

    for body in ["0.00 USD", "-5 USD"] {
        let response = post(&app, "/invoices", json!({"total": body})).await;
        response.assert_status(422);
        assert_eq!(message(&response, "total"), "The total field must be greater than zero.", "{body}");
    }

    let low = post(&app, "/charges", json!({"amount": "0.99 USD"})).await;
    low.assert_status(422);
    assert_eq!(message(&low, "amount"), "The amount field must be at least $1.00.");

    let high = post(&app, "/charges", json!({"amount": "5000.01 USD"})).await;
    high.assert_status(422);
    assert_eq!(message(&high, "amount"), "The amount field must not be greater than $5,000.00.");

    let negative = post(&app, "/charges", json!({"amount": "-1 USD"})).await;
    negative.assert_status(422);
    assert_eq!(message(&negative, "amount"), "The amount field must not be negative.");

    // The limits themselves are allowed, in any currency.
    post(&app, "/charges", json!({"amount": "1.00 USD"})).await.assert_ok();
    post(&app, "/charges", json!({"amount": "5000 EUR"})).await.assert_ok();
}

#[tokio::test]
async fn enforces_precision() {
    let app = api();

    let half_cent = post(&app, "/invoices", json!({"total": "19.999 USD"})).await;
    half_cent.assert_status(422);
    assert_eq!(errors(&half_cent, "total"), json!(["The total field must have at most 2 decimal places."]));

    // Trailing zeros are not extra precision.
    post(&app, "/invoices", json!({"total": "19.990 USD"})).await.assert_ok();

    // Each currency has its own: yen have none, dinars have three.
    let error = |response: &laravel::testing::TestResponse| errors(response, "price")[0].as_str().unwrap().to_owned();
    let fractional_yen = post(&app, "/prices", json!({"price": "5.5 JPY"})).await;
    fractional_yen.assert_status(422);
    assert_eq!(error(&fractional_yen), "The price field must have at most 0 decimal places.");
    post(&app, "/prices", json!({"price": "5 JPY"})).await.assert_ok();
    post(&app, "/prices", json!({"price": "5.123 KWD"})).await.assert_ok();
    let four = post(&app, "/prices", json!({"price": "5.1234 KWD"})).await;
    four.assert_status(422);
    assert_eq!(error(&four), "The price field must have at most 3 decimal places.");
}

#[tokio::test]
async fn fits_storage_keeps_amounts_inside_the_default_column() {
    let app = api();
    let message = |response: &laravel::testing::TestResponse| errors(response, "value")[0].as_str().unwrap().to_owned();

    // decimal(24, 8): sixteen whole digits and eight places is the most it holds.
    post(&app, "/stored", json!({"value": "1234567890123456.12345678 USD"})).await.assert_ok();
    post(&app, "/stored", json!({"value": "0.00000001 USD"})).await.assert_ok();

    let nine = post(&app, "/stored", json!({"value": "1.123456789 USD"})).await;
    nine.assert_status(422);
    assert_eq!(message(&nine), "The value field must have at most 8 decimal places.");

    let large = post(&app, "/stored", json!({"value": "12345678901234567 USD"})).await;
    large.assert_status(422);
    assert_eq!(message(&large), "The value field is too large.");

    // Trailing zeros are not digits that need room.
    post(&app, "/stored", json!({"value": "1.123456780000 USD"})).await.assert_ok();
}

#[tokio::test]
async fn a_limit_is_shown_with_every_place_it_has() {
    let app = api();

    let high = post(&app, "/limits", json!({"small": "0.01 USD"})).await;
    high.assert_status(422);
    assert_eq!(
        errors(&high, "small"),
        json!(["The small field must not be greater than $0.005."]),
        "the limit must not be rounded up to $0.01"
    );

    let low = post(&app, "/limits", json!({"big": "0.001 USD"})).await;
    low.assert_status(422);
    assert_eq!(errors(&low, "big"), json!(["The big field must be at least $0.005."]));
}

#[tokio::test]
async fn currencies_take_typed_values_and_owned_strings() {
    let app = api();

    post(&app, "/typed", json!({"typed": "5 EUR", "owned": "500 JPY"})).await.assert_ok();

    let wrong = post(&app, "/typed", json!({"typed": "5 GBP"})).await;
    wrong.assert_status(422);
    assert_eq!(errors(&wrong, "typed"), json!(["The typed field must be in one of these currencies: USD, EUR."]));
    post(&app, "/typed", json!({"owned": "5 USD"})).await.assert_status(422);
}

/// A mistake in the rule is a bug in the application, so it is a server error, never a panic and
/// never a confusing validation message for the person who submitted the form.
#[tokio::test]
async fn a_misconfigured_rule_is_a_server_error() {
    let app = api();

    post(&app, "/broken-currency", json!({"total": "5 USD"})).await.assert_status(500);
    post(&app, "/broken-limit", json!({"total": "5 USD"})).await.assert_status(500);
    // It reports the mistake whether or not the field has a value.
    post(&app, "/broken-limit", json!({})).await.assert_status(500);
}

#[tokio::test]
async fn an_optional_field_may_be_left_out_or_null() {
    let app = api();

    post(&app, "/charges", json!({"amount": "10 USD"})).await.assert_ok();
    post(&app, "/charges", json!({"amount": "10 USD", "tip": null})).await.assert_ok();
    post(&app, "/charges", json!({"amount": "10 USD", "tip": "2 USD"})).await.assert_ok();

    let fractional = post(&app, "/charges", json!({"amount": "10 USD", "tip": "2.50 USD"})).await;
    fractional.assert_status(422);
    assert_eq!(errors(&fractional, "tip"), json!(["The tip field must have at most 0 decimal places."]));
}

// ---------------------------------------------------------------------------- views

#[cfg(feature = "minijinja")]
static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A project folder with the given views, removed when dropped.
#[cfg(feature = "minijinja")]
struct Root(PathBuf);

#[cfg(feature = "minijinja")]
impl Root {
    fn new(views: &[(&str, &str)]) -> Self {
        let path = std::env::temp_dir().join(format!(
            "laravel-money-views-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        for (name, contents) in views {
            let file = path.join("resources/views").join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, contents).unwrap();
        }

        Self(path)
    }
}

#[cfg(feature = "minijinja")]
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "minijinja")]
fn pages(root: &Path) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([("APP_BASE_PATH", root.to_str().unwrap()), ("APP_DEBUG", "false")]))
        .with_money()
        .with_routing(|routing, _| {
            routing.routes(|route: &mut Router| {
                route.get("/invoice", || async {
                    view(
                        "invoice",
                        data! {
                            total => Money::of("1234.5", Currency::USD).unwrap(),
                            cost => Money::of("0.00185175", Currency::USD).unwrap(),
                            yen => Money::of("1500", Currency::JPY).unwrap(),
                            text => "19.99 EUR",
                            plain => "19.99",
                            whole => 20,
                        },
                    )
                });
            });
        })
        .create()
}

#[cfg(feature = "minijinja")]
async fn rendered(template: &str) -> String {
    let root = Root::new(&[("invoice.html", template)]);
    let response = pages(&root.0).get("/invoice").await;
    response.assert_ok();

    response.text()
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn the_money_filter_formats_a_money_value() {
    assert_eq!(rendered("{{ total|money }}").await, "$1,234.50");
    assert_eq!(rendered("{{ yen|money }}").await, "¥1,500");
    assert_eq!(rendered("{{ total|money(code=true) }}").await, "USD\u{a0}1,234.50");
    assert_eq!(rendered("{{ total|money(symbol=false) }}").await, "1,234.50");
    assert_eq!(rendered("{{ total|money(decimals=0) }}").await, "$1,235");
    assert_eq!(rendered("{{ total|money(after=true) }}").await, "1,234.50\u{a0}$");
    assert_eq!(rendered(r#"{{ total|money(decimal_separator=",", group_separator=".") }}"#).await, "$1.234,50");
    assert_eq!(rendered(r#"{{ total|money(group_separator="") }}"#).await, "$1234.50");
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn the_money_filter_shows_tiny_costs_when_asked() {
    assert_eq!(rendered("{{ cost|money }}").await, "$0.00");
    assert_eq!(rendered("{{ cost|money(max_decimals=8) }}").await, "$0.00185175");
    assert_eq!(rendered("{{ total|money(min_decimals=2, max_decimals=8) }}").await, "$1,234.50");
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn the_money_filter_reads_text_and_whole_numbers() {
    assert_eq!(rendered("{{ text|money }}").await, "€19.99");
    assert_eq!(rendered(r#"{{ plain|money(currency="USD") }}"#).await, "$19.99");
    assert_eq!(rendered(r#"{{ whole|money(currency="USD") }}"#).await, "$20.00");
    assert_eq!(rendered(r#"{{ money("19.99", "EUR") }}"#).await, "€19.99");
    assert_eq!(rendered(r#"{{ money("19.99", "EUR", code=true) }}"#).await, "EUR\u{a0}19.99");
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn the_money_filter_refuses_floats_and_bad_input() {
    for template in [
        r#"{{ 19.99|money(currency="USD") }}"#,
        "{{ 19.99|money }}",
        r#"{{ "abc"|money }}"#,
        r#"{{ "19.99"|money(currency="ZZZ") }}"#,
        "{{ total|money(unknown=1) }}",
        r#"{{ total|money(decimal_separator="ab") }}"#,
        "{{ none|money }}",
    ] {
        let root = Root::new(&[("invoice.html", template)]);
        let response = pages(&root.0).get("/invoice").await;
        assert!(!response.status().is_success(), "{template} rendered: {}", response.text());
    }
}
