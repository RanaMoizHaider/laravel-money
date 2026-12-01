//! A migration helper for the columns a [`Money`](crate::Money) field is stored in.

use laravel::db::schema::Blueprint;

/// The default total number of digits of an amount column, `decimal(24, 8)`: sixteen digits before
/// the decimal point and eight after.
pub const DEFAULT_PRECISION: u8 = 24;

/// The default number of decimal places of an amount column. Eight places keeps amounts as small
/// as a hundred-millionth of a dollar, which per-token AI costs need.
pub const DEFAULT_SCALE: u8 = 8;

/// Adds the two columns of a [`Money`](crate::Money) field to a table.
///
/// `money("total")` creates `total_amount` as `decimal(24, 8)` and `total_currency` as
/// `varchar(3)`, which is where a model field `#[embed] total: Money` reads and writes.
///
/// ```ignore
/// use laravel::db;
/// use laravel_money::BlueprintMoney;
///
/// db::default_connection()?
///     .schema()
///     .create("invoices", |table| {
///         table.id();
///         table.money("total");
///         table.money("tax");
///         table.nullable_money("discount");
///     })
///     .await?;
/// ```
///
/// # Optional money
///
/// The framework's `#[embed]` doesn't support `Option<Money>`. For an optional amount, use
/// [`nullable_money`](Self::nullable_money) and two optional model fields, then join them with
/// [`Money::from_columns`](crate::Money::from_columns):
///
/// ```ignore
/// #[model]
/// pub struct Invoice {
///     pub id: i64,
///     pub discount_amount: Option<Decimal>,
///     pub discount_currency: Option<Currency>,
/// }
///
/// let discount: Option<Money> = Money::from_columns(invoice.discount_amount, invoice.discount_currency)?;
/// ```
///
/// # Database notes
///
/// - **PostgreSQL and MySQL** store the amount exactly, to the column's scale.
/// - **SQLite** has no exact decimal type. The framework creates the column as `numeric`, which
///   SQLite converts to a float, so an amount keeps **about 15 significant digits**. That is plenty
///   for development and tests, but production money belongs on PostgreSQL or MySQL.
/// - PostgreSQL and MySQL silently round extra decimal places on write; SQLite keeps them. Call
///   [`Money::rounded_to_storage`](crate::Money::rounded_to_storage) before saving, so every
///   database stores the same value.
pub trait BlueprintMoney {
    /// Adds `<name>_amount decimal(24, 8)` and `<name>_currency varchar(3)`, both required.
    fn money(&mut self, name: &str);

    /// Adds the same two columns, both nullable. Join them with
    /// [`Money::from_columns`](crate::Money::from_columns).
    fn nullable_money(&mut self, name: &str);

    /// Adds the two columns with an amount of `precision` total digits and `scale` decimal places.
    ///
    /// Keep `scale` at least as large as the finest amount you store, and remember that
    /// [`Money::STORAGE_SCALE`](crate::Money::STORAGE_SCALE) rounds to eight places.
    fn money_with(&mut self, name: &str, precision: u8, scale: u8);

    /// Like [`money_with`](Self::money_with), with both columns nullable.
    fn nullable_money_with(&mut self, name: &str, precision: u8, scale: u8);
}

impl BlueprintMoney for Blueprint {
    fn money(&mut self, name: &str) {
        self.money_with(name, DEFAULT_PRECISION, DEFAULT_SCALE);
    }

    fn nullable_money(&mut self, name: &str) {
        self.nullable_money_with(name, DEFAULT_PRECISION, DEFAULT_SCALE);
    }

    fn money_with(&mut self, name: &str, precision: u8, scale: u8) {
        self.decimal(format!("{name}_amount"), precision, scale);
        self.string(format!("{name}_currency")).length(3);
    }

    fn nullable_money_with(&mut self, name: &str, precision: u8, scale: u8) {
        self.decimal(format!("{name}_amount"), precision, scale).nullable();
        self.string(format!("{name}_currency")).length(3).nullable();
    }
}
