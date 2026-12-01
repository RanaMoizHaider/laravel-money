//! `Money` as a model field on every database.
//!
//! SQLite always runs, in memory. PostgreSQL and MySQL run when their URLs are set, and are
//! skipped otherwise, so `cargo test` works anywhere:
//!
//! ```sh
//! MONEY_TEST_POSTGRES_URL=postgres://postgres@127.0.0.1:5432/money_test_pg \
//! MONEY_TEST_MYSQL_URL=mysql://root@127.0.0.1:3306/money_test_my \
//!     cargo test --test database
//! ```
//!
//! Point those at throwaway databases: each test drops and recreates the `invoices` table.

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, col};
use laravel::model::{create, model, update};
use laravel::numeric::Decimal;
use laravel_money::{BlueprintMoney, Currency, Money, MoneyError, Rounding};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Backend {
    Sqlite,
    Postgres,
    Mysql,
}

#[model]
pub struct Invoice {
    pub id: i64,
    pub number: String,
    #[embed]
    pub total: Money,
    pub discount_amount: Option<Decimal>,
    pub discount_currency: Option<Currency>,
}

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn money(text: &str, currency: Currency) -> Money {
    Money::of(text, currency).unwrap()
}

fn usd(text: &str) -> Money {
    money(text, Currency::USD)
}

fn app(connection: ConnectionConfig) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", connection);
        })
        .create()
}

async fn create_table() -> laravel::Result<()> {
    db::default_connection()?.schema().drop_if_exists("invoices").await?;
    db::default_connection()?
        .schema()
        .create("invoices", |table| {
            table.id();
            table.string("number").unique();
            table.money("total");
            table.nullable_money("discount");
        })
        .await?;

    Ok(())
}

/// The amounts a query finds, in ascending order, as plain text.
macro_rules! amounts {
    ($query:expr) => {{
        let found = $query.order_by(Invoice::total.amount).pluck(Invoice::total.amount).await?;
        found
            .iter()
            .map(|amount: &Decimal| {
                amount.to_string().parse::<bigdecimal::BigDecimal>().unwrap().normalized().to_plain_string()
            })
            .collect::<Vec<String>>()
    }};
}

// ---------------------------------------------------------------------------- scenarios

async fn amounts_round_trip_exactly(app: Application, backend: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;

        let mut cases = vec![
            ("A-1", usd("19.99")),
            ("A-2", money("0.00000123", Currency::EUR)),
            ("A-3", money("1234567.12345678", Currency::JPY)),
            ("A-4", usd("-5.5")),
            ("A-5", usd("0")),
        ];
        if backend != Backend::Sqlite {
            // SQLite keeps about 15 significant digits; the others keep all 24.
            cases.push(("A-6", usd("9999999999999999.99999999")));
        }

        for (number, total) in &cases {
            create!(Invoice { number: *number, total: total.clone() }).await?;
        }
        for (number, total) in &cases {
            let read = Invoice::first_where(Invoice::number.eq(*number)).await?.expect("the invoice exists");
            assert_eq!(&read.total, total, "{number} on {backend:?}");
        }

        Ok(())
    })
    .await
}

async fn can_be_queried_by_amount_and_currency(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;
        for (number, amount, currency) in [
            ("n1", "9.50", Currency::USD),
            ("n2", "10.00", Currency::USD),
            ("n3", "100.00", Currency::EUR),
            ("n4", "-5.00", Currency::USD),
            ("n5", "0.00000123", Currency::USD),
        ] {
            create!(Invoice { number: number, total: money(amount, currency) }).await?;
        }

        // Numeric, not textual, ordering: 9.5 < 10 < 100, and a negative first.
        assert_eq!(amounts!(Invoice::query()), ["-5", "0.00000123", "9.5", "10", "100"]);
        assert_eq!(amounts!(Invoice::query().filter(Invoice::total.amount.gt(d("9.99")))), ["10", "100"]);
        assert_eq!(amounts!(Invoice::query().filter(Invoice::total.amount.le(d("9.5")))), ["-5", "0.00000123", "9.5"]);
        // `10` finds a row stored as `10.00`.
        let ten = Invoice::query().filter(Invoice::total.amount.eq(d("10"))).pluck(Invoice::number).await?;
        assert_eq!(ten, ["n2"]);

        let euros = Invoice::query().filter(Invoice::total.currency.eq(Currency::EUR)).pluck(Invoice::number).await?;
        assert_eq!(euros, ["n3"]);
        let dollars = Invoice::query()
            .filter(Invoice::total.currency.eq(Currency::USD))
            .order_by(Invoice::number)
            .pluck(Invoice::number)
            .await?;
        assert_eq!(dollars, ["n1", "n2", "n4", "n5"]);

        // The whole value, amount and currency together.
        let exact = Invoice::query().filter(Invoice::total.eq(&usd("9.50"))).pluck(Invoice::number).await?;
        assert_eq!(exact, ["n1"]);
        let not_exact = Invoice::query().filter(Invoice::total.ne(&usd("9.50"))).pluck(Invoice::number).await?;
        assert_eq!(not_exact.len(), 4);

        // A sum stays exact.
        let sum = db::table("invoices")
            .filter(col("total_currency").eq("USD"))
            .value::<Decimal>(col("total_amount").sum())
            .await?
            .expect("a sum");
        assert_eq!(sum, d("14.50000123"));

        Ok(())
    })
    .await
}

async fn can_be_updated(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;
        create!(Invoice { number: "U-1", total: usd("19.99") }).await?;
        create!(Invoice { number: "U-2", total: usd("5.00") }).await?;

        let mut invoice = Invoice::first_where(Invoice::number.eq("U-1")).await?.unwrap();
        update!(invoice { total: usd("25.50") }).await?;
        assert_eq!(invoice.total, usd("25.50"), "the model in memory is updated");
        let read = Invoice::first_where(Invoice::number.eq("U-1")).await?.unwrap();
        assert_eq!(read.total, usd("25.50"), "and so is the row");

        // Changing only the currency writes only that column.
        let (amount, _) = read.total.clone().into_parts();
        update!(invoice { total: Money::new(amount, Currency::EUR) }).await?;
        let read = Invoice::first_where(Invoice::number.eq("U-1")).await?.unwrap();
        assert_eq!(read.total, money("25.50", Currency::EUR));

        // A bulk update, which leaves other rows alone.
        update!(Invoice::query().filter(Invoice::number.eq("U-1")) { total: usd("1.00") }).await?;
        let first = Invoice::first_where(Invoice::number.eq("U-1")).await?.unwrap();
        let second = Invoice::first_where(Invoice::number.eq("U-2")).await?.unwrap();
        assert_eq!((first.total, second.total), (usd("1.00"), usd("5.00")));

        Ok(())
    })
    .await
}

/// Round before saving, and every database stores the same value.
async fn the_rounding_step_makes_every_database_agree(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;

        let unrounded = usd("0.000000005"); // nine places: more than the column's eight
        let stored = unrounded.rounded_to_storage(Rounding::HalfEven);
        assert_eq!(stored.plain_amount(), "0.00", "a half-even tie goes to the even neighbour, zero");

        let stored = usd("0.000000015").rounded_to_storage(Rounding::HalfEven);
        assert_eq!(stored.plain_amount(), "0.00000002");
        create!(Invoice { number: "R-1", total: stored.clone() }).await?;

        let read = Invoice::first_where(Invoice::number.eq("R-1")).await?.unwrap();
        assert_eq!(read.total, stored, "the rounded value comes back unchanged on every backend");

        Ok(())
    })
    .await
}

async fn optional_money_uses_two_nullable_columns(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;

        create!(Invoice { number: "N-1", total: usd("10") }).await?;
        create!(Invoice {
            number: "N-2",
            total: usd("10"),
            discount_amount: Some(d("2.50")),
            discount_currency: Some(Currency::USD)
        })
        .await?;

        let none = Invoice::first_where(Invoice::number.eq("N-1")).await?.unwrap();
        assert_eq!(Money::from_columns(none.discount_amount, none.discount_currency), Ok(None));

        let some = Invoice::first_where(Invoice::number.eq("N-2")).await?.unwrap();
        assert_eq!(Money::from_columns(some.discount_amount, some.discount_currency), Ok(Some(usd("2.50"))));

        // A half-filled pair is reported, never guessed.
        db::query!(
            "INSERT INTO invoices (number, total_amount, total_currency, discount_amount) VALUES ('N-3', 1, 'USD', 5)"
        )
        .insert()
        .await?;
        let partial = Invoice::first_where(Invoice::number.eq("N-3")).await?.unwrap();
        assert_eq!(
            Money::from_columns(partial.discount_amount, partial.discount_currency),
            Err(MoneyError::IncompleteColumns)
        );

        Ok(())
    })
    .await
}

async fn an_invalid_stored_currency_is_an_error(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;
        create!(Invoice { number: "OK", total: usd("1") }).await?;
        db::query!("INSERT INTO invoices (number, total_amount, total_currency) VALUES ('BAD', 1, 'ZZZ')")
            .insert()
            .await?;

        let good = Invoice::first_where(Invoice::number.eq("OK")).await?;
        assert!(good.is_some(), "rows with a valid currency still load");

        let bad = Invoice::first_where(Invoice::number.eq("BAD")).await;
        let error = bad.expect_err("an unlisted currency must not decode").to_string();
        assert!(error.contains("total_currency") && error.contains("ISO 4217"), "{error}");

        Ok(())
    })
    .await
}

async fn serializes_as_nested_json(app: Application, _: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;
        let invoice = create!(Invoice { number: "J-1", total: usd("19.9") }).await?;

        let value = serde_json::to_value(&invoice).unwrap();
        assert_eq!(value["total"], json!({"amount": "19.90", "currency": "USD"}), "{value}");

        Ok(())
    })
    .await
}

/// The migration helper creates real exact-decimal columns on the databases that have them.
async fn the_migration_helper_creates_decimal_24_8(app: Application, backend: Backend) -> laravel::Result<()> {
    app.scope(async || {
        create_table().await?;

        if backend != Backend::Sqlite {
            let precision = |column: &'static str, field: &'static str| {
                db::table("information_schema.columns")
                    .filter(col("table_name").eq("invoices"))
                    .filter(col("column_name").eq(column))
                    .value::<i64>(field)
            };
            assert_eq!(precision("total_amount", "numeric_precision").await?, Some(24));
            assert_eq!(precision("total_amount", "numeric_scale").await?, Some(8));
        }

        Ok(())
    })
    .await
}

// ---------------------------------------------------------------------------- per database

macro_rules! on_each_database {
    ($($scenario:ident),* $(,)?) => {
        mod sqlite {
            $(
                #[tokio::test]
                async fn $scenario() -> laravel::Result<()> {
                    let mut connection = laravel::config::database::ConnectionConfig::new("sqlite::memory:");
                    connection.max_connections = 1;
                    super::$scenario(super::app(connection), super::Backend::Sqlite).await
                }
            )*
        }

        mod postgres {
            // One shared database, so one test at a time.
            static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

            $(
                #[tokio::test]
                async fn $scenario() -> laravel::Result<()> {
                    let Ok(url) = std::env::var("MONEY_TEST_POSTGRES_URL") else {
                        eprintln!("skipped: MONEY_TEST_POSTGRES_URL is not set");
                        return Ok(());
                    };
                    let _guard = LOCK.lock().await;
                    let connection = laravel::config::database::ConnectionConfig::new(url);
                    super::$scenario(super::app(connection), super::Backend::Postgres).await
                }
            )*
        }

        mod mysql {
            static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

            $(
                #[tokio::test]
                async fn $scenario() -> laravel::Result<()> {
                    let Ok(url) = std::env::var("MONEY_TEST_MYSQL_URL") else {
                        eprintln!("skipped: MONEY_TEST_MYSQL_URL is not set");
                        return Ok(());
                    };
                    let _guard = LOCK.lock().await;
                    let connection = laravel::config::database::ConnectionConfig::new(url);
                    super::$scenario(super::app(connection), super::Backend::Mysql).await
                }
            )*
        }
    };
}

on_each_database!(
    amounts_round_trip_exactly,
    can_be_queried_by_amount_and_currency,
    can_be_updated,
    the_rounding_step_makes_every_database_agree,
    optional_money_uses_two_nullable_columns,
    an_invalid_stored_currency_is_an_error,
    serializes_as_nested_json,
    the_migration_helper_creates_decimal_24_8,
);
