//! Audits a provider result (the PHP `RecordProviderNotificationAction`).

use crate::config::PurchasesConfig;
use crate::enums::NotificationOrigin;
use crate::error::Result;
use crate::models::PurchaseNotification;
use crate::result::ProviderResult;

/// Writes the audit row of a result: `None` when the audit log is off. A host's `sync()` is
/// stored as not signature-verified.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordProviderNotification;

impl RecordProviderNotification {
    pub(crate) async fn execute(
        &self,
        result: &ProviderResult,
        origin: NotificationOrigin,
    ) -> Result<Option<PurchaseNotification>> {
        if !PurchasesConfig::current().audit_enabled {
            return Ok(None);
        }
        Ok(Some(
            PurchaseNotification::create()
                .provider(result.provider.clone())
                .kind(Some(result.kind.as_str().to_owned()))
                .signature_verified(origin == NotificationOrigin::Provider)
                .payload(result.snapshot(origin))
                .await?,
        ))
    }
}

/// Marks an audit row processed now.
pub(crate) async fn processed(notification: &mut PurchaseNotification) -> Result<()> {
    notification.update().processed_at(Some(crate::time::now())).await?;
    Ok(())
}
