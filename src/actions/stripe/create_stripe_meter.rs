//! Creates a billing meter (the PHP `CreateStripeMeterAction`).

use super::params;
use crate::billing::idempotency_key;
use crate::data::MeterData;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::Meter;

/// `POST /billing/meters`.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateStripeMeter;

impl CreateStripeMeter {
    /// Creates the meter.
    ///
    /// # Errors
    ///
    /// Invalid data, a bad idempotency key, or Stripe refused.
    pub async fn execute(&self, data: &MeterData, idempotency_key: Option<&str>) -> Result<Meter> {
        let body = params(data.to_params()?);
        let key = self::idempotency_key(idempotency_key)?;
        Ok(Meter::from_raw(
            BillingApi::post("/billing/meters", body, Some(&key)).await?.body,
        ))
    }
}
