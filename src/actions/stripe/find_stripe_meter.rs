//! Finds an active billing meter by event name (the PHP `FindStripeMeterAction`).

use serde_json::{Value, json};

use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::Meter;

/// Pages through the active meters, 100 at a time.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindStripeMeter;

impl FindStripeMeter {
    /// The meter reporting under `event_name`.
    ///
    /// # Errors
    ///
    /// Stripe refused.
    pub async fn execute(&self, event_name: &str) -> Result<Option<Meter>> {
        let mut after: Option<String> = None;
        loop {
            let page = BillingApi::get(
                "/billing/meters",
                json!({"status": "active", "limit": 100, "starting_after": after}),
            )
            .await?
            .body;
            let meters = match page.get("data") {
                Some(Value::Array(meters)) => meters.clone(),
                _ => Vec::new(),
            };
            for meter in &meters {
                let Value::Object(meter) = meter else { continue };
                if meter.get("event_name").and_then(Value::as_str) == Some(event_name) {
                    return Ok(Some(Meter::from_raw(meter.clone())));
                }
                if let Some(Value::String(id)) = meter.get("id") {
                    after = Some(id.clone());
                }
            }
            if page.get("has_more") != Some(&Value::Bool(true)) || meters.is_empty() {
                return Ok(None);
            }
        }
    }
}
