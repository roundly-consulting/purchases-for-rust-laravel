//! Re-reads a subscription from Stripe (the PHP `RefreshStripeSubscriptionAction`).

use super::RecordStripeSubscription;
use crate::billing::SubscriptionRef;
use crate::error::Result;
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;

/// Fetches the subscription and records it, as a webhook would.
#[derive(Debug, Clone, Copy, Default)]
pub struct RefreshStripeSubscription;

impl RefreshStripeSubscription {
    /// Refreshes `subscription`.
    ///
    /// # Errors
    ///
    /// A subscription that isn't Stripe's, or Stripe refused.
    pub async fn execute(&self, subscription: impl Into<SubscriptionRef>) -> Result<Subscription> {
        let path = BillingApi::path(&["subscriptions", &subscription.into().stripe_id()?])?;
        let response = BillingApi::get(&path, serde_json::Value::Null).await?;
        RecordStripeSubscription.execute(&response, None, None).await
    }
}
