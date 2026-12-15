# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-14

### Changed

- Requires `laravel-rust` 0.3, which replaced `sqlx` with its own database drivers. `Currency`
  decodes from the framework's new `Row` type, and `Money` implements the new signature of the
  framework's `Project` trait. The `sqlite`, `postgres`, and `mysql` features are unchanged.
- The framework no longer turns on `serde_json`'s `arbitrary_precision` feature, so `serde_json` on
  its own reads a fractional amount as a float, which is refused. Send amounts as text, or turn the
  feature on in your application.
- An amount beyond `Money`'s bounds, which only `Money::new` can hold, prints as the framework's
  `Decimal` does: in full up to 1,024 digits, and with an exponent beyond that.

### Fixed

- Fractional JSON numbers decode exactly when an application turns on `serde_json`'s
  `arbitrary_precision` feature, instead of failing as an unexpected map. Numbers in view data reach
  the `money` filter with every digit intact too, instead of failing as a map.

## [0.1.1] - 2026-12-01

### Added

- `Money::fits_storage()`, which says whether the default `decimal(24, 8)` column can hold an amount
  exactly, for amounts that don't pass through `MoneyRule::fits_storage`.

### Changed

- Requires `laravel-rust` 0.1.1, whose `Decimal` no longer exposes `BigDecimal`. `Money` now converts
  internally, and implements the framework's `Project` trait so it can be a field of a validated struct.
- The conversion fails loudly instead of ever turning an amount into zero.
- Text the framework can't read as money, such as `"twenty dollars"`, is reported with the framework's
  own `The total field is invalid.`, because it hides the messages of a type's own deserializer.

## [0.1.0] - 2026-12-01

First release.

### Added

- `Money`: an exact amount in one currency, built on the framework's arbitrary-precision `Decimal`.
  Immutable in use, with no `Add`, `Sub`, `PartialOrd`, or `From<f64>`.
- `Money::of` (text, `Decimal`, or integer major units), `Money::of_minor` (integer minor units),
  `Money::zero`, `Money::from_columns`, and `FromStr` for `19.99 USD` and `USD 19.99`.
- `checked_add`, `checked_sub`, `checked_cmp`, `checked_min`, `checked_max`, and
  `Money::checked_sum`, all returning `MoneyError::CurrencyMismatch` across currencies.
- `multiplied_by`, `times`, and `divided_by`, with division computed in exact integer arithmetic.
- `Rounding` with seven modes and no default. `rounded`, `rounded_to_currency`,
  `rounded_to_storage`, and `rounded_to_increment` for cash rounding.
- `to_minor` and `to_minor_exact` for converting to whole minor units.
- `allocate` and `split`, which divide an amount without losing or inventing a cent.
- `Currency`: every ISO 4217 currency, with codes, numeric codes, names, minor units, and English
  symbols. Decoding an unlisted code from the database is an error.
- `MoneyFormat` and `Money::format` for display, including fraction ranges for tiny amounts.
- `Money` as a `db::Embed` model field stored in `<field>_amount` and `<field>_currency`, with typed
  columns for queries and updates.
- `BlueprintMoney`: `money`, `nullable_money`, `money_with`, and `nullable_money_with` migration
  helpers that create `decimal(24, 8)` amount columns.
- JSON as `{"amount": "19.99", "currency": "USD"}`, reading objects or `19.99 USD` text, with JSON
  numbers read without passing through a float.
- `MoneyRule`, a validation rule for currencies, range, sign, and precision.
- The `money` filter and function for MiniJinja views, behind the default `minijinja` feature.
- `MoneyServiceProvider` and `MoneyExt::with_money`.
- `sqlite` (default), `postgres`, and `mysql` features that forward to the framework's drivers.
- Bounds on every amount that comes from untrusted input: at most `Money::MAX_DIGITS` digits and an
  exponent of at most `Money::MAX_SCALE`, so an amount such as `1e999999999` is rejected with
  `MoneyError::OutOfRange` instead of exhausting memory. `split` is capped at
  `Money::MAX_SPLIT_PARTS` parts, and rounding and division take a `u8` scale.
- `MoneyRule::fits_storage` for the default `decimal(24, 8)` column, and `IntoCurrency`, so
  `currencies` takes `Currency` values or codes. A misconfigured rule is a server error, never a
  panic.
- Strict JSON amounts: a float that reaches the deserializer is refused, and an object amount is as
  strict as `Money::of`.
