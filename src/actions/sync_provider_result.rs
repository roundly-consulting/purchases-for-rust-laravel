//! Records a result the host fetched itself (the PHP `SyncProviderResultAction`).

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
        let notification = RecordProviderNotification
            .execute(&result, NotificationOrigin::Host)
            .await?;
        let recorded = RecordProviderResult.execute(&result, None, true).await?;
        if let Some(mut notification) = notification {
            processed(&mut notification).await?;
        }
        Ok(recorded)
    }
}
