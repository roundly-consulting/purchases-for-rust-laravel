//! Claims a provider event for one delivery (the PHP `ClaimProviderEventAction`).

use super::create_or_first;
use crate::config::PurchasesConfig;
use crate::enums::NotificationOrigin;
use crate::error::{PurchasesError, Result};
use crate::models::PurchaseNotification;
use crate::result::ProviderResult;

/// What claiming found: the audit row that holds the event, and whether it was already
/// processed (a repeat to skip).
#[derive(Debug, Clone)]
pub(crate) struct EventClaim {
    pub notification: PurchaseNotification,
    pub repeat: bool,
}

/// The unique `(provider, event_id)` row decides which delivery processes an event: a new row
/// is this delivery's; a processed (or trashed) one is a repeat; an unprocessed one is taken
/// over only when its claim is older than the claim timeout, else the delivery is told to retry.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ClaimProviderEvent;

fn keys(result: &ProviderResult, event_id: &str) -> laravel::db::Condition {
    PurchaseNotification::provider.eq(result.provider.clone())
        & PurchaseNotification::event_id.eq(Some(event_id.to_owned()))
}

impl ClaimProviderEvent {
    pub(crate) async fn execute(&self, result: &ProviderResult, event_id: &str) -> Result<EventClaim> {
        let now = crate::time::now();
        let insert = async || {
            PurchaseNotification::create()
                .provider(result.provider.clone())
                .event_id(Some(event_id.to_owned()))
                .kind(Some(result.kind.as_str().to_owned()))
                .signature_verified(true)
                .payload(result.snapshot(NotificationOrigin::Provider))
                .claimed_at(Some(now))
                .await
        };
        let (notification, created) = create_or_first(insert, || {
            PurchaseNotification::query().filter(keys(result, event_id)).first()
        })
        .await?;
        if created {
            return Ok(EventClaim {
                notification,
                repeat: false,
            });
        }
        if notification.is_trashed() || notification.processed_at.is_some() {
            return Ok(EventClaim {
                notification,
                repeat: true,
            });
        }
        let timeout = PurchasesConfig::current().audit_claim_timeout.get();
        // A timeout reaching back before 1970 never goes stale.
        let claimable = match crate::time::minus_seconds(now, timeout) {
            Some(stale) => {
                PurchaseNotification::claimed_at.is_null() | PurchaseNotification::claimed_at.le(Some(stale))
            }
            None => PurchaseNotification::claimed_at.is_null(),
        };
        let taken = PurchaseNotification::query()
            .filter(PurchaseNotification::id.eq(notification.id))
            .filter(PurchaseNotification::processed_at.is_null())
            .filter(claimable)
            .update()
            .claimed_at(Some(now))
            .await?;
        let notification = PurchaseNotification::query()
            .filter(PurchaseNotification::id.eq(notification.id))
            .first()
            .await?
            .unwrap_or(notification);
        if taken == 1 {
            return Ok(EventClaim {
                notification,
                repeat: false,
            });
        }
        if notification.processed_at.is_some() {
            return Ok(EventClaim {
                notification,
                repeat: true,
            });
        }
        Err(PurchasesError::EventInProgress {
            provider: result.provider.clone(),
            event_id: event_id.to_owned(),
        })
    }
}

/// Gives a claimed event back after a failed recording, so the store's retry can take it.
pub(crate) async fn release(notification: &PurchaseNotification) -> Result<()> {
    PurchaseNotification::query()
        .filter(PurchaseNotification::id.eq(notification.id))
        .filter(PurchaseNotification::processed_at.is_null())
        .update()
        .claimed_at(None::<laravel::time::Timestamp>)
        .await?;
    Ok(())
}
