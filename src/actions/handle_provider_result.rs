//! Records a verified provider result end to end (the PHP `HandleProviderResultAction`).

use super::claim_provider_event::release;
use super::record_provider_notification::processed;
use super::{ClaimProviderEvent, RecordProviderNotification, RecordProviderResult};
use crate::config::{PurchasesConfig, dedup_without_audit};
use crate::data::Recorded;
use crate::enums::NotificationOrigin;
use crate::error::Result;
use crate::jobs;
use crate::result::ProviderResult;

/// Audits the result, then records it (or queues the recording). With deduplication on and an
/// event id, a redelivered event is recorded once: a repeat returns the audit row, and a
/// concurrent delivery of an event still processing is refused with `EventInProgress` (the
/// webhook answers 409 so the store retries).
#[derive(Debug, Clone, Copy, Default)]
pub struct HandleProviderResult;

impl HandleProviderResult {
    /// Handles `result`: the recorded row, else the audit row, else the unsaved result.
    ///
    /// # Errors
    ///
    /// The recording failed, or the event is still being processed by another delivery.
    pub async fn execute(&self, result: ProviderResult) -> Result<Recorded> {
        let config = PurchasesConfig::current();
        if let Some(event_id) = result.event_id.clone()
            && config.audit_deduplicate
        {
            return Self::once(result, &event_id, &config).await;
        }
        let mut notification = RecordProviderNotification
            .execute(&result, NotificationOrigin::Provider)
            .await?;
        if config.queue_enabled {
            jobs::dispatch_processing(&result, notification.as_ref().map(|row| row.id)).await?;
            return Ok(notification.map_or(Recorded::Transient(result), Recorded::Notification));
        }
        let recorded = RecordProviderResult.execute(&result, None, true).await?;
        if let Some(row) = notification.as_mut() {
            processed(row).await?;
        }
        Ok(recorded
            .or_else(|| notification.map(Recorded::Notification))
            .unwrap_or(Recorded::Transient(result)))
    }

    async fn once(result: ProviderResult, event_id: &str, config: &PurchasesConfig) -> Result<Recorded> {
        if !config.audit_enabled {
            return Err(dedup_without_audit());
        }
        let claim = ClaimProviderEvent.execute(&result, event_id).await?;
        let mut notification = claim.notification;
        if claim.repeat {
            return Ok(Recorded::Notification(notification));
        }
        if config.queue_enabled {
            jobs::dispatch_processing(&result, Some(notification.id)).await?;
            return Ok(Recorded::Notification(notification));
        }
        let recorded = match RecordProviderResult.execute(&result, None, true).await {
            Ok(recorded) => recorded,
            Err(error) => {
                release(&notification).await?;
                return Err(error);
            }
        };
        processed(&mut notification).await?;
        Ok(recorded.unwrap_or(Recorded::Notification(notification)))
    }
}
