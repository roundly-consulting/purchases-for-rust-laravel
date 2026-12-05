//! Withdraws a scheduled cancellation (the PHP `ResumeStripeSubscriptionAction`).

use serde_json::{Value, json};

use super::RecordStripeSubscription;
use crate::billing::{SubscriptionRef, idempotency_key};
use crate::error::Result;
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;

/// Clears a dated cancellation (`cancel_at=''`), else a period-end one
/// (`cancel_at_period_end=false`), and records Stripe's answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResumeStripeSubscription;

impl ResumeStripeSubscription {
    /// Resumes `subscription`.
    ///
    /// # Errors
    ///
    /// A subscription that isn't Stripe's, a bad idempotency key, or Stripe refused.
    pub async fn execute(
        &self,
        subscription: impl Into<SubscriptionRef>,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let key = self::idempotency_key(idempotency_key)?;
        let path = BillingApi::path(&["subscriptions", &subscription.into().stripe_id()?])?;
        let current = BillingApi::get(&path, Value::Null).await?.body;
        let dated = current.get("cancel_at_period_end") != Some(&Value::Bool(true))
            && current.get("cancel_at").is_some_and(|at| at.is_i64() || at.is_u64());
        let body = if dated {
            json!({"cancel_at": ""})
        } else {
            json!({"cancel_at_period_end": false})
        };
        let response = BillingApi::post(&path, body, Some(&key)).await?;
        RecordStripeSubscription.execute(&response, None, None).await
    }
}
