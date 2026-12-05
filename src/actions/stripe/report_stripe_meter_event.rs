//! Reports a usage event (the PHP `ReportStripeMeterEventAction`).

use super::params;
use crate::data::MeterEventData;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::MeterEvent;

/// `POST /billing/meter_events`, its identifier doubling as the idempotency key.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReportStripeMeterEvent;

impl ReportStripeMeterEvent {
    /// Reports `event`.
    ///
    /// # Errors
    ///
    /// Stripe refused.
    pub async fn execute(&self, event: &MeterEventData) -> Result<MeterEvent> {
        let response = BillingApi::post(
            "/billing/meter_events",
            params(event.to_params()),
            Some(&event.identifier),
        )
        .await?;
        Ok(MeterEvent::from_raw(response.body))
    }
}
