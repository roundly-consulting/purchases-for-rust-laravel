//! Creates a Stripe subscription (the PHP `CreateStripeSubscriptionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::{RecordStripeSubscription, params};
use crate::billing::{assert_supports, billing_mode, guard, idempotency_key, stripe_customer, trial_end_behavior};
use crate::data::CreateSubscription;
use crate::error::Result;
use crate::models::Subscription;
use crate::providers::stripe::api::BillingApi;

/// Creates the subscription for the owner's customer and records it, owned and named.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateStripeSubscription;

impl CreateStripeSubscription {
    /// Creates it.
    ///
    /// # Errors
    ///
    /// No Stripe customer, invalid data, one subscription per owner already held, or Stripe
    /// refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        data: &CreateSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        data.validate()?;
        let customer = stripe_customer(owner).await?;
        let mode = data.billing_mode.or_else(billing_mode);
        assert_supports(mode)?;
        let body = params(data.to_params(&customer, mode, trial_end_behavior()));
        let key = self::idempotency_key(idempotency_key)?;
        let name = data.name.clone();
        let linked = owner.clone();
        guard(owner, async move || {
            let response = BillingApi::post("/subscriptions", body, Some(&key)).await?;
            RecordStripeSubscription.execute(&response, Some(linked), name).await
        })
        .await
    }
}
