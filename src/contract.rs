//! The package's API as a contract, so a test can swap in [`PurchasesFake`](crate::PurchasesFake).

use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::Recorded;
use crate::error::Result;
use crate::events::SubscriptionStarted;
use crate::manager::stripe::StripeBilling;
use crate::owner::OwnerPurchases;
use crate::providers::{Provider, ProviderRequest};
use crate::result::ProviderResult;

/// Everything the package offers an application (the PHP `Purchases` facade). The webhook route,
/// the commands and [`HasPurchases`](crate::HasPurchases) all go through it, so a fake sees
/// every call.
#[async_trait]
pub trait PurchasesApi: Send + Sync {
    /// The provider registered under `id`.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::UnknownProvider`](crate::PurchasesError::UnknownProvider) when none is.
    async fn provider(&self, id: &str) -> Result<Arc<dyn Provider>>;

    /// Whether a provider is registered under `id`.
    async fn has(&self, id: &str) -> bool;

    /// The registered providers, in order.
    async fn providers(&self) -> Vec<Arc<dyn Provider>>;

    /// The registered provider ids, in order.
    async fn ids(&self) -> Vec<String>;

    /// Verifies a store notification and maps it into a result, without recording it.
    ///
    /// # Errors
    ///
    /// An unknown provider, or the notification failed verification.
    async fn result(&self, id: &str, request: &ProviderRequest) -> Result<ProviderResult>;

    /// Verifies and records a store notification (what the webhook route runs).
    ///
    /// # Errors
    ///
    /// As [`result`](Self::result) and
    /// [`HandleProviderResult`](crate::actions::HandleProviderResult::execute).
    async fn handle(&self, id: &str, request: &ProviderRequest) -> Result<Recorded>;

    /// Records a result the host fetched from the store itself.
    ///
    /// # Errors
    ///
    /// As [`SyncProviderResult`](crate::actions::SyncProviderResult::execute).
    async fn sync(&self, result: ProviderResult) -> Result<Option<Recorded>>;

    /// As [`sync`](Self::sync), linking a purchase or subscription that has no owner yet to
    /// `owner` (PHP: `Purchases::sync($result, $owner)`). Apple and Google results never name an
    /// owner, so this is how a receipt verified for a signed-in user gets one. An owner already
    /// linked is never replaced.
    ///
    /// # Errors
    ///
    /// As [`SyncProviderResult`](crate::actions::SyncProviderResult::execute_with_owner).
    async fn sync_with_owner(&self, result: ProviderResult, owner: ModelRef) -> Result<Option<Recorded>>;

    /// Re-runs an audited notification through the recording pipeline.
    ///
    /// # Errors
    ///
    /// As [`ReplayProviderNotification`](crate::actions::ReplayProviderNotification::execute).
    async fn replay(&self, notification_id: i64) -> Result<Option<Recorded>>;

    /// The owner's purchases and subscriptions (`Purchases::for($owner)`).
    fn for_owner(&self, owner: ModelRef) -> OwnerPurchases {
        OwnerPurchases::new(owner)
    }

    /// Whether the provider under `id` bills outbound (only Stripe does).
    async fn can_bill(&self, id: &str) -> bool;

    /// Outbound Stripe billing.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::UnsupportedCapability`](crate::PurchasesError::UnsupportedCapability)
    /// when no billing Stripe provider is registered.
    async fn stripe(&self) -> Result<StripeBilling>;

    /// Sees a `SubscriptionStarted` that fired (the fake records it; the manager ignores it).
    #[doc(hidden)]
    fn observe_started(&self, event: &SubscriptionStarted) {
        let _ = event;
    }
}
