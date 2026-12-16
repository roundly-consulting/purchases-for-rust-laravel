//! Records a result the host fetched itself (the PHP `SyncProviderResultAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::record_provider_notification::processed;
use super::{RecordProviderNotification, RecordProviderResult};
use crate::data::Recorded;
use crate::enums::NotificationOrigin;
use crate::error::Result;
use crate::result::ProviderResult;

/// Audits the result as the host's (not signature-verified), records it and marks it
/// processed. `None` for a result that records nothing (a notification).
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncProviderResult;

impl SyncProviderResult {
    /// Syncs `result`.
    ///
    /// # Errors
    ///
    /// The recording failed.
    pub async fn execute(&self, result: ProviderResult) -> Result<Option<Recorded>> {
        self.execute_with_owner(result, None).await
    }

    /// Syncs `result`, linking a purchase or subscription that has no owner yet to `owner` (the
    /// user an Apple or Google receipt came from; the stores never name one). An owner already
    /// linked is never replaced, and the audit row does not keep it: a replay links only through
    /// a billing customer.
    ///
    /// # Errors
    ///
    /// The recording failed.
    pub async fn execute_with_owner(
        &self,
        result: ProviderResult,
        owner: Option<ModelRef>,
    ) -> Result<Option<Recorded>> {
        let notification = RecordProviderNotification
            .execute(&result, NotificationOrigin::Host)
            .await?;
        let recorded = RecordProviderResult.execute(&result, owner, true).await?;
        if let Some(mut notification) = notification {
            processed(&mut notification).await?;
        }
        Ok(recorded)
    }
}
