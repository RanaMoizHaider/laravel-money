# Laravel Money

Exact money for [Laravel Rust](https://laravel.com/rust/docs) applications.

A `Money` type that can't lose a cent, can't mix currencies, and can't be mistaken for a float, with everything around it that a Laravel application needs: model columns, request validation, JSON, and template formatting.

```rust
use laravel_money::{Currency, Money, Rounding};

let price = Money::of("19.99", Currency::USD).unwrap();
let tax = price.multiplied_by(&"0.0825".parse().unwrap()).rounded_to_currency(Rounding::HalfEven);
let total = price.checked_add(&tax).unwrap();

assert_eq!(total.to_string(), "21.64 USD");
assert_eq!(total.format(), "$21.64");
```

- **Exact.** Built on the framework's arbitrary-precision `Decimal`. A float never touches an amount, and there is no `From<f64>`.
- **Currency-safe.** Adding, subtracting, or comparing two currencies is an error you handle, not a bug you ship. `Add` and `PartialOrd` are deliberately not implemented, because an operator can't return a `Result` and a panic in billing code is worse than a compile error.
- **No surprise rounding.** Money never rounds on its own. Every operation that could round takes a [`Rounding`](https://docs.rs/laravel-money/latest/laravel_money/enum.Rounding.html).
- **Minor units say so.** `Money::of_minor(930, USD)` can't be confused with nine hundred and thirty dollars.
- **A model field.** `#[embed] total: Money` stores an exact decimal and a validated currency in two columns, with typed queries such as `Invoice::total.amount.gt(..)`.
- **Safe splitting.** `allocate` and `split` divide an amount without losing or inventing a cent.
- **Fractions of a cent.** The default `decimal(24, 8)` column keeps eight decimal places, enough for per-token AI costs.
- **Request validation and JSON** that never turn an amount into a float.
- **A `money` template filter** for MiniJinja views.

> **Status:** early. It is built against `laravel-rust 0.3`, which is itself new, so expect the API to move with the framework.

## Requirements

- Rust 1.99 or newer (the framework's own requirement)
- `laravel-rust ^0.3`

## Installation

```sh
cargo add laravel-money
```

The framework needs a database driver to compile, so this crate has driver features, with `sqlite` on by default. If your application already picks a driver, depend on this crate without the defaults and name yours:

```toml
[dependencies]
laravel-rust = { version = "0.3", features = ["database-postgres"] }
laravel-money = { version = "0.1", default-features = false, features = ["postgres", "minijinja"] }
```

| Feature | Default | What it does |
| --- | --- | --- |
| `sqlite` | yes | Enables the framework's SQLite driver. |
| `postgres` | no | Enables the framework's PostgreSQL driver. |
| `mysql` | no | Enables the framework's MySQL driver. |
| `minijinja` | yes | Adds the `money` filter and function to MiniJinja views. |

## Working with money

### Creating it

```rust
use laravel_money::{Currency, Money};

// From text. Floats are not accepted, on purpose.
let price = Money::of("19.99", Currency::USD).unwrap();

// From whole major units (dollars).
let ten = Money::of(10, Currency::USD).unwrap();

// From minor units (cents), in a constructor that says so.
let nine_thirty = Money::of_minor(930, Currency::USD);
assert_eq!(nine_thirty.to_string(), "9.30 USD");
assert_eq!(Money::of_minor(930, Currency::JPY).to_string(), "930 JPY"); // yen have no minor unit

// From text that includes the currency.
let parsed: Money = "19.99 USD".parse().unwrap();
assert_eq!(parsed, price);

// Bad input is an error, never a guess.
assert!(Money::of("19,99", Currency::EUR).is_err());
assert!(Money::of("1e3", Currency::USD).is_err());
assert!("19.99 ZZZ".parse::<Money>().is_err());
```

Text may have an optional sign, digits, and an optional fraction (`19.99`, `-5`, `5.`, `.5`), and surrounding whitespace is ignored. An amount may have at most `Money::MAX_DIGITS` (100) digits and an exponent of at most `Money::MAX_SCALE` (100), so something like `1e999999999` is rejected instead of being allowed to exhaust memory later.

`Currency` holds only [ISO 4217](https://en.wikipedia.org/wiki/ISO_4217) codes, and knows each currency's minor unit (`USD` 2, `JPY` 0, `KWD` 3).

### Arithmetic

```rust
use laravel_money::{Currency, Money, MoneyError};

let a = Money::of("0.10", Currency::USD).unwrap();
let b = Money::of("0.20", Currency::USD).unwrap();

// Exact: no 0.30000000000000004.
assert_eq!(a.checked_add(&b).unwrap(), Money::of("0.30", Currency::USD).unwrap());

// Mixing currencies is an error you handle.
let euros = Money::of("5", Currency::EUR).unwrap();
assert_eq!(
    a.checked_add(&euros),
    Err(MoneyError::CurrencyMismatch { left: Currency::USD, right: Currency::EUR })
);

// There is no `PartialOrd`: "is 5 USD more than 4 EUR?" needs an exchange rate.
assert_eq!(a.checked_cmp(&b).unwrap(), std::cmp::Ordering::Less);
```

`checked_add`, `checked_sub`, `checked_cmp`, `checked_min`, `checked_max`, and `Money::checked_sum` all refuse to mix currencies. Multiplying by a plain number (`multiplied_by`, `times`) and dividing (`divided_by`) can't mix currencies, so they don't need the check.

### Rounding is always a choice

```rust
use laravel_money::{Currency, Money, Rounding};

let amount = Money::of("19.995", Currency::USD).unwrap();

assert_eq!(amount.rounded_to_currency(Rounding::HalfUp).to_string(), "20.00 USD");
assert_eq!(amount.rounded_to_currency(Rounding::HalfEven).to_string(), "20.00 USD");
assert_eq!(amount.rounded_to_currency(Rounding::Down).to_string(), "19.99 USD");

// Cash rounding: Swiss cash payments round to 5 rappen.
let total = Money::of("19.97", Currency::CHF).unwrap();
let cash = total.rounded_to_increment(&"0.05".parse().unwrap(), Rounding::HalfUp).unwrap();
assert_eq!(cash.to_string(), "19.95 CHF");

// Converting to minor units either rounds as you say, or refuses to lose value.
assert_eq!(amount.to_minor(Rounding::HalfUp).unwrap(), 2000);
assert!(amount.to_minor_exact().is_err());
```

| Mode | 2.5 | 1.5 | −1.5 | −2.5 | |
| --- | --- | --- | --- | --- | --- |
| `Up` | 3 | 2 | −2 | −3 | away from zero |
| `Down` | 2 | 1 | −1 | −2 | toward zero |
| `Ceiling` | 3 | 2 | −1 | −2 | toward +∞ |
| `Floor` | 2 | 1 | −2 | −3 | toward −∞ |
| `HalfUp` | 3 | 2 | −2 | −3 | nearest, ties away from zero |
| `HalfDown` | 2 | 1 | −1 | −2 | nearest, ties toward zero |
| `HalfEven` | 2 | 2 | −2 | −2 | nearest, ties to even ("banker's") |

There is no default mode. For totals that are added up, `HalfEven` avoids a systematic upward drift; for amounts shown to a person, `HalfUp` is what most people expect. Division (`divided_by`) is computed with integer arithmetic, so every mode is exact, ties included.

A currency's usual precision (2 for dollars, 0 for yen) is an **explicit rounding step**, `rounded_to_currency`, never the storage format. Money keeps its extra places until you round it.

### Splitting without losing a cent

```rust
use laravel_money::{Currency, Money};

let bill = Money::of("100.00", Currency::USD).unwrap();

let shares = bill.split(3).unwrap();
let shares: Vec<_> = shares.iter().map(ToString::to_string).collect();
assert_eq!(shares, ["33.34 USD", "33.33 USD", "33.33 USD"]);

// Proportional: 70% / 30%.
let parts = bill.allocate(&[70, 30]).unwrap();
assert_eq!(parts[0].to_string(), "70.00 USD");
assert_eq!(parts[1].to_string(), "30.00 USD");
```

The parts always add up to exactly the original amount. Leftover smallest units go one each to the first parts that have a non-zero ratio. If the amount is finer than the currency's minor unit, it is split at its own precision.

### Formatting

```rust
use laravel_money::{Currency, Money, MoneyFormat};

let price = Money::of("1234.5", Currency::EUR).unwrap();

assert_eq!(price.format(), "€1,234.50");
assert_eq!(price.to_string(), "1234.50 EUR"); // machine-readable; `FromStr` reads it back

let european = MoneyFormat::new().decimal_separator(',').group_separator('.').symbol_after();
assert_eq!(price.format_with(&european), "1.234,50\u{a0}€");
```

`format()` is an English-style default. Formatting rounds for display only and never changes the amount. It doesn't know any particular language's conventions; to write the digits and separators of a specific language, format the number with the `laravel-localization` package.

### Fractions of a cent: AI costs

Amounts keep up to eight decimal places, so a per-token price is exact:

```rust
use laravel_money::{Currency, Money, MoneyFormat};

// $0.15 per million tokens is $0.00000015 per token.
let per_token = Money::of("0.00000015", Currency::USD).unwrap();
let call = per_token.times(12_345);
assert_eq!(call.plain_amount(), "0.00185175");

// Add up a day of calls, exactly.
let day = Money::checked_sum(Currency::USD, &[call.clone(), call.clone(), per_token.times(1_000)]).unwrap();
assert_eq!(day.plain_amount(), "0.0038535");

// Show up to eight places, but never fewer than the currency's two.
let precise = MoneyFormat::new().fraction_range(2, 8);
assert_eq!(call.format_with(&precise), "$0.00185175");
assert_eq!(Money::of("1.5", Currency::USD).unwrap().format_with(&precise), "$1.50");
```

## In a model

### The migration

```rust,ignore
use laravel::db;
use laravel_money::BlueprintMoney;

db::default_connection()?
    .schema()
    .create("invoices", |table| {
        table.id();
        table.string("number").unique();
        table.money("total");              // total_amount decimal(24, 8), total_currency varchar(3)
        table.nullable_money("discount");  // the same two columns, both nullable
    })
    .await?;
```

`money_with("total", precision, scale)` picks another size. The default `decimal(24, 8)` keeps sixteen digits before the point and eight after.

### The model

`Money` is a [`db::Embed`](https://docs.rs/laravel-rust/latest/laravel/db/derive.Embed.html) struct, so a model field marked `#[embed]` reads and writes both columns, named `<field>_amount` and `<field>_currency`:

```rust,ignore
use laravel::model::{create, model, update};
use laravel_money::{Currency, Money};

#[model]
pub struct Invoice {
    pub id: i64,
    pub number: String,
    #[embed]
    pub total: Money,
}

// Create, read, update.
let mut invoice = create!(Invoice { number: "A-1", total: Money::of("19.99", Currency::USD)? }).await?;
update!(invoice { total: Money::of("25.50", Currency::USD)? }).await?;

// Typed queries on each column, or on the whole value.
let large = Invoice::query().filter(Invoice::total.amount.gt("100".parse()?)).get().await?;
let euros = Invoice::query().filter(Invoice::total.currency.eq(Currency::EUR)).get().await?;
let exact = Invoice::query().filter(Invoice::total.eq(&Money::of("19.99", Currency::USD)?)).get().await?;
```

A model serializes as JSON with `"total": {"amount": "19.99", "currency": "USD"}`.

A currency code in the database that the standard doesn't list **fails to load with an error** that names the column. It never becomes a wrong value and never panics.

### Optional money

The framework's `#[embed]` doesn't support `Option<Money>`. Use `nullable_money` and two optional fields, and join them:

```rust,ignore
#[model]
pub struct Invoice {
    pub id: i64,
    pub discount_amount: Option<Decimal>,
    pub discount_currency: Option<Currency>,
}

let discount: Option<Money> = Money::from_columns(invoice.discount_amount, invoice.discount_currency)?;
```

`from_columns` returns `None` when both are empty, and an error if only one has a value.

### Database notes

| | PostgreSQL | MySQL | SQLite |
| --- | --- | --- | --- |
| Exact amounts | yes, 24 digits | yes, 24 digits | **about 15 significant digits** |
| Ordering, `>`, `=`, `SUM` | correct | correct | correct |
| Extra decimal places on write | silently rounded | silently rounded | **kept** |
| `19.99` reads back as | `19.9900` | `19.99000000` | `19.99` |

- **SQLite has no exact decimal type.** The framework creates the column as `numeric`, which SQLite converts to a floating-point number, so an amount keeps roughly fifteen significant digits. That is plenty for development and tests, but production money belongs on PostgreSQL or MySQL. Nothing in this crate stops you from storing larger amounts on SQLite; they simply lose their trailing digits. (Storing amounts as text avoids that, but then SQLite compares them as text, and `ORDER BY` and `>` give wrong answers, so this crate doesn't do it.)
- **Round before you save.** PostgreSQL and MySQL round extra decimal places themselves, silently, while SQLite keeps them, so an unrounded value can differ between your development and production databases. Call `rounded_to_storage(Rounding::HalfEven)` first and every database stores the same value.
- **Scale varies when reading back**, but equality is numeric, so `Money` values compare equal. To print, use `to_string()`, `plain_amount()`, or `format()`, which all normalize.

## In a request

`Money` deserializes from an object or from text, and the amount may be a string or a number. In a request, a JSON number is read **without passing through a float**. `serde_json` on its own reads a fractional number as a float, which is refused, unless its `arbitrary_precision` feature is on.

```json
{ "total": { "amount": "19.99", "currency": "USD" } }
{ "total": "19.99 USD" }
```

Validate it with `MoneyRule`:

```rust,ignore
use laravel_money::{Money, MoneyRule};

#[derive(serde::Deserialize, laravel::validation::Validate)]
#[validate(anyone)]
struct NewInvoice {
    #[validate(required, MoneyRule::new().currencies(["USD", "EUR"]).positive().currency_precision().fits_storage())]
    total: Money,
}
```

| Method | Rejects |
| --- | --- |
| `currencies([..])` | a currency outside the list |
| `min(..)`, `max(..)` | amounts below or above a limit |
| `positive()` | zero and negative amounts |
| `non_negative()` | negative amounts |
| `currency_precision()` | more decimal places than the currency's minor unit |
| `max_decimals(n)` | more than `n` decimal places |
| `fits_storage()` | an amount the default `decimal(24, 8)` column can't hold: more than 8 decimal places or 16 whole digits |

Three things to know:

- **`min` and `max` compare the amount only, not the currency.** `min("10")` means at least 10 in whatever currency was submitted, so pair it with `currencies([..])` when the limit is in one currency.
- **Add `fits_storage()`** when the amount will be saved in the default column. Without it, a huge amount passes validation and fails in the database, which is a server error instead of a validation message. Outside a request, `Money::fits_storage()` answers the same question for a value in hand.
- **A mistake in the rule itself**, such as an unknown currency code in `currencies([..])` or an unparsable limit, never panics. It is reported as a server error on every request that validates the struct, so it shows up in your logs and tests.

`currencies` takes `Currency` values or codes: `currencies([Currency::USD, Currency::EUR])` and `currencies(["USD", "EUR"])` both work.

A field that is missing or `null` passes the rule, so combine it with `required`. Rejections use these English messages, which are exported in `laravel_money::validation::messages` so a translation layer can recognise them:

```text
The total field must be a valid amount of money.
The total field must be in one of these currencies: USD, EUR.
The total field must be at least $1.00.
The total field must have at most 2 decimal places.
```

When a field is typed `Money` and the input can't be read as money at all, such as `"twenty dollars"` or an unknown currency in an object, the framework reports its own generic message first (`The total field is invalid.`), because it hides the text of a type's own deserializer errors. The message above is what a readable amount gets. For an object, the framework also reports which part was wrong, such as `total.currency`.

## In a view

Register the provider, then use the `money` filter:

```rust,ignore
use laravel_money::MoneyExt;

Application::configure().with_money().run()
```

```jinja
{{ invoice.total|money }}                        {# $1,234.50 #}
{{ invoice.total|money(code=true) }}             {# USD 1,234.50 #}
{{ invoice.total|money(symbol=false) }}          {# 1,234.50 #}
{{ invoice.total|money(decimals=0) }}            {# $1,235 #}
{{ invoice.cost|money(max_decimals=8) }}         {# $0.00185175 #}
{{ invoice.total|money(after=true) }}            {# 1,234.50 $ #}
{{ invoice.total|money(decimal_separator=",", group_separator=".") }}
{{ "19.99"|money(currency="EUR") }}              {# €19.99 #}
{{ money("19.99", "EUR") }}                      {# €19.99 #}
```

Floats are refused, even a whole one: `{{ 19.99|money(currency="USD") }}` and `{{ 20.0|money(currency="USD") }}` are errors, because a template can't tell an exact `20.0` from a rounding error. Pass amounts as text or integers. A `currency=` that disagrees with the value's own currency is an error too, and so is combining `decimals` with `min_decimals` or `max_decimals`.

## Errors

Every fallible operation returns a `MoneyError`, so bad input from a user, a request, or a database row is something you handle, not a panic. It implements `std::error::Error`, so `?` converts it into `laravel::Error` in a handler.

| Variant | When |
| --- | --- |
| `CurrencyMismatch` | adding, subtracting, or comparing different currencies |
| `InvalidAmount` | text that isn't a plain decimal, such as `19,99` or `1e3` |
| `UnknownCurrency` | a code that isn't in ISO 4217 |
| `InvalidFormat` | text that isn't `19.99 USD` or `USD 19.99` |
| `OutOfRange` | an amount beyond `Money::MAX_DIGITS` or `Money::MAX_SCALE`, which money's operations refuse instead of allocating a billion digits |
| `DivisionByZero` | dividing by zero |
| `Overflow` | an amount in minor units that doesn't fit in an `i64` |
| `InexactMinorUnits` | `to_minor_exact` on an amount finer than the minor unit |
| `InvalidIncrement` | a rounding increment that isn't greater than zero |
| `InvalidAllocation` | no ratios, all-zero ratios, zero parts, or more than `Money::MAX_SPLIT_PARTS` (100,000) parts |
| `IncompleteColumns` | only one of two nullable columns has a value |

## Design notes

- **`Money`'s fields are public** (`money.amount`, `money.currency`). The framework builds typed columns, such as `Invoice::total.amount`, from them. The currency is always a real code, and every constructor that takes untrusted input (`of`, `FromStr`, JSON) bounds the amount. `Money::new` can't fail, so it doesn't check: only a `Decimal` that your own code built from untrusted input can be out of bounds, and money's operations refuse such an amount rather than allocate for it. Operations return new values and never change one in place.
- **JSON needs a self-describing format.** `Money` reads from JSON as an object or `19.99 USD` text, and a float that reaches the deserializer from another format is refused. A compact binary format with no field names, such as bincode, can write a `Money` but can't read one back, so keep money in JSON in a cache or a queue payload.
- **No `Add`, `Sub`, `PartialOrd`, or `From<f64>`.** Each would either panic or hide a rounding, a currency mix, or a float. The `checked_*` methods return a `Result`.
- **No currency conversion.** An exchange rate is data your application owns, so convert with `multiplied_by` and an explicit rounding.

## Testing

```sh
cargo test
```

The database tests run on in-memory SQLite. To run them on PostgreSQL and MySQL as well, point these at throwaway databases, because each test drops and recreates an `invoices` table:

```sh
MONEY_TEST_POSTGRES_URL=postgres://postgres@127.0.0.1:5432/money_test_pg \
MONEY_TEST_MYSQL_URL=mysql://root@127.0.0.1:3306/money_test_my \
    cargo test --test database
```

## License

Released under the [MIT License](https://github.com/RanaMoizHaider/laravel-money/blob/main/LICENSE).
