//! Schedules a cancellation (the PHP `ScheduleStripeCancellationAction`).

use serde_json::{Value, json};

use super::RecordStripeSubscription;
use crate::billing::{SubscriptionRef, idempotency_key};
use crate::data::CancelTime;
use crate::error::{PurchasesError, Result};
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::enums::ProrationBehavior;

/// Sets `cancel_at` to a future moment or a named one, optionally prorating, and records
/// Stripe's answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScheduleStripeCancellation;

impl ScheduleStripeCancellation {
    /// Cancels `subscription` at `at`.
    ///
    /// # Errors
    ///
    /// A moment that isn't in the future, a subscription that isn't Stripe's, or Stripe refused.
    pub async fn execute(
        &self,
        subscription: impl Into<SubscriptionRef>,
        at: impl Into<CancelTime>,
        proration: Option<ProrationBehavior>,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let at = at.into();
        if let CancelTime::At(moment) = at
            && moment <= crate::time::now()
        {
            return Err(PurchasesError::billing("A cancellation date must be in the future."));
        }
        let key = self::idempotency_key(idempotency_key)?;
        let path = BillingApi::path(&["subscriptions", &subscription.into().stripe_id()?])?;
        let cancel_at = match at {
            CancelTime::At(moment) => json!(moment.as_second()),
            CancelTime::Named(named) => Value::String(named.as_str().to_owned()),
        };
        let body = json!({"cancel_at": cancel_at, "proration_behavior": proration.map(ProrationBehavior::as_str)});
        let response = BillingApi::post(&path, body, Some(&key)).await?;
        RecordStripeSubscription.execute(&response, None, None).await
    }
}
