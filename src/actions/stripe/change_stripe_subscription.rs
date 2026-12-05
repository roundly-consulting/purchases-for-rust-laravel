//! Changes a Stripe subscription's items (the PHP `ChangeStripeSubscriptionAction`).

use super::{RecordStripeSubscription, params};
use crate::billing::{SubscriptionRef, idempotency_key, subscription_for_item};
use crate::data::SubscriptionChange;
use crate::error::{PurchasesError, Result};
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;

/// Sends the change and records Stripe's answer. Without a subscription, the one the first
/// named item belongs to is used.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeStripeSubscription;

impl ChangeStripeSubscription {
    /// Applies `change`.
    ///
    /// # Errors
    ///
    /// An invalid change, no subscription to change, or Stripe refused.
    pub async fn execute(
        &self,
        subscription: Option<SubscriptionRef>,
        change: &SubscriptionChange,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        change.validate()?;
        let key = self::idempotency_key(idempotency_key)?;
        let id = if let Some(subscription) = subscription {
            subscription.stripe_id()?
        } else {
            let item = change
                .items
                .iter()
                .find_map(|item| item.item.clone())
                .ok_or_else(|| PurchasesError::billing("Name the subscription to add an item to."))?;
            subscription_for_item(&item).await?
        };
        let response = BillingApi::post(
            &BillingApi::path(&["subscriptions", &id])?,
            params(change.to_params()),
            Some(&key),
        )
        .await?;
        RecordStripeSubscription.execute(&response, None, None).await
    }
}
