//! The service provider: config, the API, the providers, the webhook route, the commands, the
//! jobs and the migrations.

use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::reference;

use crate::billing::BillingCustomers;
use crate::config::PurchasesConfig;
use crate::contract::PurchasesApi;
use crate::manager::PurchasesManager;
use crate::providers::{Provider, Providers};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package: the [`PurchasesApi`], the built-in providers `PURCHASES_PROVIDERS`
/// lists plus your own, the webhook route (`PURCHASES_ROUTES_ENABLED`), the `purchases:*`
/// commands, the queued jobs and the eleven migrations (seven tables). Register money's `MoneyServiceProvider`
/// too: the money columns follow its settings. The settings are checked at boot, so a typo
/// stops the boot.
#[derive(Debug, Clone, Default)]
pub struct PurchasesServiceProvider {
    providers: Vec<Arc<dyn Provider>>,
    customers: Option<Arc<dyn BillingCustomers>>,
}

impl std::fmt::Debug for dyn BillingCustomers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BillingCustomers")
    }
}

impl PurchasesServiceProvider {
    /// The provider with the built-ins only.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a store of your own (it replaces a built-in with the same id).
    #[must_use]
    pub fn provider(mut self, provider: Arc<dyn Provider>) -> Self {
        self.providers.push(provider);
        self
    }

    /// Keeps the owners' provider customer ids in your own store instead of `billing_customers`.
    #[must_use]
    pub fn billing_customers(mut self, customers: Arc<dyn BillingCustomers>) -> Self {
        self.customers = Some(customers);
        self
    }
}

impl ServiceProvider for PurchasesServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        reference::register_default(app);
        app.instance(Providers::new(self.providers.clone()));
        app.instance_as(Arc::new(PurchasesManager) as Arc<dyn PurchasesApi>);
        if let Some(customers) = &self.customers {
            app.instance_as(Arc::clone(customers));
        }
        app.discover(env!("CARGO_CRATE_NAME"));
        let config = app.config().section::<PurchasesConfig>().clone();
        if config.run_migrations {
            app.migrations().add(migrations());
        }
        if config.routes_enabled {
            let prefix = config.routes_prefix.trim_matches('/').to_owned();
            let path = if prefix.is_empty() {
                "/webhooks/{provider}".to_owned()
            } else {
                format!("/{prefix}/webhooks/{{provider}}")
            };
            app.routing().routes(move |route| {
                route.post(&path, crate::http::webhook);
            });
        }
    }

    // The trait's method is async; checking the settings needs no await.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config().section::<PurchasesConfig>().validate()?;
        Ok(())
    }
}
