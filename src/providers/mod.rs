//! The store providers: Apple, Google and Stripe, and the contract a host's own provider
//! implements.

pub mod apple;
pub mod google;
mod request;
pub(crate) mod store;
pub mod stripe;

use std::fmt;
use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;

pub use request::ProviderRequest;

use crate::config::PurchasesConfig;
use crate::error::{PurchasesError, Result};
use crate::result::{ConnectivityResult, ProviderResult};

/// A store the package takes notifications from (the PHP `Provider` contract). Implement it for
/// a store of your own and register it with
/// [`PurchasesServiceProvider::provider`](crate::PurchasesServiceProvider::provider).
#[async_trait]
pub trait Provider: Send + Sync + fmt::Debug {
    /// The id the webhook route and the audit log name it by (`apple`, `google`, `stripe`).
    fn id(&self) -> String;

    /// Verifies a store notification and maps it into a result.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for a notification that fails its checks.
    async fn result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        let _ = request;
        Err(PurchasesError::verification("No provider result mapping defined."))
    }

    /// Checks the provider's credentials against the store, or `None` when it has no check
    /// (the PHP `VerifiesConnectivity`).
    async fn verify_connectivity(&self) -> Option<ConnectivityResult> {
        None
    }

    /// Whether it bills outbound (the PHP `SupportsBilling`): only Stripe does.
    fn supports_billing(&self) -> bool {
        false
    }

    /// Whether its credentials are configured (`purchases:providers`).
    fn is_configured(&self) -> bool {
        true
    }
}

/// The built-in provider ids, in the PHP twin's default order.
pub const BUILT_IN: [&str; 3] = ["apple", "google", "stripe"];

/// The registered providers: the built-ins `PURCHASES_PROVIDERS` lists (read on every call, as
/// the PHP twin's scoped resolver reads its config), then the host's own.
#[derive(Debug, Default, Clone)]
pub struct Providers {
    custom: Vec<Arc<dyn Provider>>,
}

impl Providers {
    /// The registry with the host's own providers.
    #[must_use]
    pub fn new(custom: Vec<Arc<dyn Provider>>) -> Self {
        Self { custom }
    }

    /// Every provider by id, in order; a later one with the same id replaces an earlier one.
    #[must_use]
    pub fn all(&self) -> Vec<Arc<dyn Provider>> {
        let mut all: Vec<Arc<dyn Provider>> = Vec::new();
        let built_in = PurchasesConfig::current().provider_ids();
        for id in built_in {
            if let Some(provider) = built_in_provider(&id) {
                all.push(provider);
            }
        }
        for provider in &self.custom {
            let id = provider.id();
            if let Some(index) = all.iter().position(|held| held.id() == id) {
                all[index] = Arc::clone(provider);
            } else {
                all.push(Arc::clone(provider));
            }
        }
        all
    }

    /// The provider registered under `id`.
    #[must_use]
    pub fn resolve(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.all().into_iter().find(|provider| provider.id() == id)
    }

    /// The registered ids, in order.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.all().iter().map(|provider| provider.id()).collect()
    }
}

fn built_in_provider(id: &str) -> Option<Arc<dyn Provider>> {
    match id {
        "apple" => Some(Arc::new(apple::Apple::new())),
        "google" => Some(Arc::new(google::Google::new())),
        "stripe" => Some(Arc::new(stripe::Stripe::new())),
        _ => None,
    }
}
