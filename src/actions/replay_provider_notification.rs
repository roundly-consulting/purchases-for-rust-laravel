//! Re-runs an audited notification through the recording pipeline (the PHP
//! `ReplayProviderNotificationAction`).

use super::RecordProviderResult;
use super::record_provider_notification::processed;
use crate::data::Recorded;
use crate::enums::NotificationOrigin;
use crate::error::{PurchasesError, Result};
use crate::models::PurchaseNotification;
use crate::result::ProviderResult;

/// Rebuilds the stored result and records it again. Only a stored, signature-verified (or
/// host-synced) notification replays; the one-time signals fire only when it was never
/// processed.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReplayProviderNotification;

impl ReplayProviderNotification {
    /// Replays the notification with key `id`.
    ///
    /// # Errors
    ///
    /// No such notification, one that can't be replayed, or the recording failed.
    pub async fn execute(&self, id: i64) -> Result<Option<Recorded>> {
        let label = format!("Notification #{id}");
        let notification = PurchaseNotification::query()
            .filter(PurchaseNotification::id.eq(id))
            .first()
            .await?;
        let Some(mut notification) = notification.filter(|notification| !notification.is_trashed()) else {
            return Err(PurchasesError::InvalidNotification(format!(
                "{label} is not stored; only an audited notification can be replayed."
            )));
        };
        if !notification.signature_verified && notification.origin() != NotificationOrigin::Host {
            return Err(PurchasesError::InvalidNotification(format!(
                "{label} was never signature-verified; refusing to replay it."
            )));
        }
        let Some(result) = ProviderResult::from_snapshot(&notification.payload, &notification.provider) else {
            return Err(PurchasesError::InvalidNotification(format!(
                "{label} could not be rebuilt into a result."
            )));
        };
        let recorded = RecordProviderResult
            .execute(&result, None, notification.processed_at.is_none())
            .await?;
        processed(&mut notification).await?;
        Ok(recorded)
    }
}
