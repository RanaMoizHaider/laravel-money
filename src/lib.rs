#![doc = include_str!("../README.md")]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(missing_docs)]

mod currency;
mod error;
mod format;
mod money;
mod provider;
mod rounding;
mod schema;
mod serde;
pub mod validation;
#[cfg(feature = "minijinja")]
mod view;

pub use currency::{Currency, IntoCurrency};
pub use error::{MoneyError, Result};
pub use format::MoneyFormat;
pub use money::{IntoAmount, Money};
pub use provider::{MoneyExt, MoneyServiceProvider};
pub use rounding::Rounding;
pub use schema::{BlueprintMoney, DEFAULT_PRECISION, DEFAULT_SCALE};
pub use validation::MoneyRule;

/// The framework's exact decimal type, which a [`Money`] amount is made of.
pub use laravel::numeric::Decimal;
