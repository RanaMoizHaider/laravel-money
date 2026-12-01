use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};

/// Registers the money package's integrations with the application.
///
/// Today that is the `money` filter and function for MiniJinja views, behind the `minijinja`
/// feature. Money works without this provider: the `Money` type, its database columns, and its
/// validation rule need no registration.
///
/// ```ignore
/// use laravel_money::MoneyExt;
///
/// Application::configure().with_money().run()
/// ```
pub struct MoneyServiceProvider;

impl ServiceProvider for MoneyServiceProvider {
    #[cfg_attr(not(feature = "minijinja"), allow(unused_variables))]
    fn register(&self, app: &mut Registrar) {
        #[cfg(feature = "minijinja")]
        app.views().minijinja(crate::view::register);
    }
}

/// Adds the money package to an application in one call.
pub trait MoneyExt: Sized {
    /// Registers [`MoneyServiceProvider`].
    #[must_use]
    fn with_money(self) -> Self;
}

impl MoneyExt for ApplicationBuilder {
    fn with_money(self) -> Self {
        self.with_providers(|providers| {
            providers.add(MoneyServiceProvider);
        })
    }
}
