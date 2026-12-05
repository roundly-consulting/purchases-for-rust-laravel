//! Reads a customer's latest unresolved payment failure (the PHP
//! `FindStripeLastPaymentFailureAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::billing::customers;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::PaymentFailure;

/// The newest of the customer's last [`LOOKBACK`](Self::LOOKBACK) payment intents that failed
/// and is still open (not succeeded or canceled since).
#[derive(Debug, Clone, Copy, Default)]
pub struct FindStripeLastPaymentFailure;

impl FindStripeLastPaymentFailure {
    /// How many recent payment intents are looked at.
    pub const LOOKBACK: i64 = 10;

    /// The owner's last payment failure.
    ///
    /// # Errors
    ///
    /// Stripe refused.
    pub async fn execute(&self, owner: &ModelRef) -> Result<Option<PaymentFailure>> {
        let Some(customer) = customers().await.customer_id(owner, "stripe").await? else {
            return Ok(None);
        };
        let body = BillingApi::get(
            "/payment_intents",
            json!({"customer": customer, "limit": Self::LOOKBACK, "expand": ["data.latest_charge"]}),
        )
        .await?
        .body;
        let Some(Value::Array(intents)) = body.get("data") else {
            return Ok(None);
        };
        for intent in intents {
            let Value::Object(intent) = intent else { continue };
            if !matches!(intent.get("last_payment_error"), Some(Value::Object(_))) {
                continue;
            }
            if matches!(
                intent.get("status").and_then(Value::as_str),
                Some("succeeded" | "canceled")
            ) {
                continue;
            }
            return Ok(Some(PaymentFailure::from_raw(intent.clone())));
        }
        Ok(None)
    }
}
