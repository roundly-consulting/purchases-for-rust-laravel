//! The manager: the [`PurchasesApi`] the provider binds, one action per method.

pub(crate) mod stripe;

use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use self::stripe::StripeBilling;
use crate::actions::{HandleProviderResult, ReplayProviderNotification, SyncProviderResult};
use crate::contract::PurchasesApi;
use crate::data::Recorded;
use crate::error::{PurchasesError, Result};
use crate::providers::{Provider, ProviderRequest, Providers};
use crate::result::ProviderResult;

/// The registered providers: the bound registry, else the built-ins alone.
pub(crate) async fn registry() -> Providers {
    if laravel::context::Context::current().is_some()
        && let Ok(providers) = laravel::resolve::<Providers>().await
    {
        return (*providers).clone();
    }
    Providers::default()
}

pub(crate) fn unknown(id: &str) -> PurchasesError {
    PurchasesError::UnknownProvider(id.to_owned())
}

/// The default [`PurchasesApi`] (the PHP `PurchasesManager`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PurchasesManager;

#[async_trait]
impl PurchasesApi for PurchasesManager {
    async fn provider(&self, id: &str) -> Result<Arc<dyn Provider>> {
        registry().await.resolve(id).ok_or_else(|| unknown(id))
    }

    async fn has(&self, id: &str) -> bool {
        registry().await.resolve(id).is_some()
    }

    async fn providers(&self) -> Vec<Arc<dyn Provider>> {
        registry().await.all()
    }

    async fn ids(&self) -> Vec<String> {
        registry().await.ids()
    }

    async fn result(&self, id: &str, request: &ProviderRequest) -> Result<ProviderResult> {
        self.provider(id).await?.result(request).await
    }

    async fn handle(&self, id: &str, request: &ProviderRequest) -> Result<Recorded> {
        let result = self.result(id, request).await?;
        HandleProviderResult.execute(result).await
    }

    async fn sync(&self, result: ProviderResult) -> Result<Option<Recorded>> {
        SyncProviderResult.execute(result).await
    }

    async fn sync_with_owner(&self, result: ProviderResult, owner: ModelRef) -> Result<Option<Recorded>> {
        SyncProviderResult.execute_with_owner(result, Some(owner)).await
    }

    async fn replay(&self, notification_id: i64) -> Result<Option<Recorded>> {
        ReplayProviderNotification.execute(notification_id).await
    }

    async fn can_bill(&self, id: &str) -> bool {
        registry()
            .await
            .resolve(id)
            .is_some_and(|provider| provider.supports_billing())
    }

    async fn stripe(&self) -> Result<StripeBilling> {
        if !self.can_bill("stripe").await {
            return Err(PurchasesError::UnsupportedCapability("stripe".to_owned()));
        }
        Ok(StripeBilling::new(None))
    }
}
