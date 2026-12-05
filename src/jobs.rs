//! The queued work: recording a verified notification, and reporting a usage event.

use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::actions::RecordProviderResult;
use crate::actions::stripe::ReportStripeMeterEvent;
use crate::config::PurchasesConfig;
use crate::data::MeterEventData;
use crate::error::{PurchasesError, Result};
use crate::models::PurchaseNotification;
use crate::result::ProviderResult;

/// Records a verified result on a worker (`PURCHASES_QUEUE_ENABLED`), then marks its audit row
/// processed.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct ProcessProviderNotification {
    /// The result to record.
    pub result: ProviderResult,
    /// Its audit row.
    pub notification_id: Option<i64>,
}

#[job(name = "purchases.process-provider-notification")]
impl ProcessProviderNotification {
    async fn handle(self) -> laravel::Result<()> {
        RecordProviderResult
            .execute(&self.result, None, true)
            .await
            .map_err(crate::error::framework)?;
        if let Some(id) = self.notification_id {
            PurchaseNotification::query()
                .filter(PurchaseNotification::id.eq(id))
                .update()
                .processed_at(Some(crate::time::now()))
                .await?;
        }
        Ok(())
    }
}

/// Reports one usage event to Stripe on a worker (`meters().queue()`).
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct ReportStripeMeterEventJob {
    /// The event.
    pub event: MeterEventData,
}

#[job(name = "purchases.report-stripe-meter-event")]
impl ReportStripeMeterEventJob {
    async fn handle(self) -> laravel::Result<()> {
        ReportStripeMeterEvent
            .execute(&self.event)
            .await
            .map_err(crate::error::framework)?;
        Ok(())
    }
}

/// Queues the recording of `result` on the configured connection and queue.
pub(crate) async fn dispatch_processing(result: &ProviderResult, notification_id: Option<i64>) -> Result<()> {
    let config = PurchasesConfig::current();
    let pending = ProcessProviderNotification {
        result: result.clone(),
        notification_id,
    }
    .dispatch();
    let pending = match config.queue_connection.as_deref() {
        Some(connection) => pending.on_connection(connection),
        None => pending,
    };
    let pending = match config.queue_name.as_deref() {
        Some(queue) => pending.on_queue(queue),
        None => pending,
    };
    pending.await.map_err(PurchasesError::lift)?;
    Ok(())
}

/// Queues a usage report on the configured connection and queue.
pub(crate) async fn dispatch_meter_event(event: MeterEventData) -> Result<()> {
    let config = PurchasesConfig::current();
    let pending = ReportStripeMeterEventJob { event }.dispatch();
    let pending = match config.queue_connection.as_deref() {
        Some(connection) => pending.on_connection(connection),
        None => pending,
    };
    let pending = match config.queue_name.as_deref() {
        Some(queue) => pending.on_queue(queue),
        None => pending,
    };
    pending.await.map_err(PurchasesError::lift)?;
    Ok(())
}
