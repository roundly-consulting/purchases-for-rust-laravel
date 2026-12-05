//! Cancels a Stripe subscription (the PHP `CancelStripeSubscriptionAction`).

use serde_json::json;

use super::RecordStripeSubscription;
use crate::billing::{SubscriptionRef, idempotency_key};
use crate::error::Result;
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;

/// At the period's end (`cancel_at_period_end`), or now (`DELETE`, optionally invoicing the
/// pending usage and prorating), and records Stripe's answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct CancelStripeSubscription;

impl CancelStripeSubscription {
    /// Cancels `subscription`.
    ///
    /// # Errors
    ///
    /// A subscription that isn't Stripe's, a bad idempotency key, or Stripe refused.
    pub async fn execute(
        &self,
        subscription: impl Into<SubscriptionRef>,
        at_period_end: bool,
        invoice_now: bool,
        prorate: bool,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let key = self::idempotency_key(idempotency_key)?;
        let path = BillingApi::path(&["subscriptions", &subscription.into().stripe_id()?])?;
        let response = if at_period_end {
            BillingApi::post(&path, json!({"cancel_at_period_end": true}), Some(&key)).await?
        } else {
            BillingApi::delete(
                &path,
                json!({"invoice_now": invoice_now.then_some(true), "prorate": prorate.then_some(true)}),
                &key,
            )
            .await?
        };
        RecordStripeSubscription.execute(&response, None, None).await
    }
}
