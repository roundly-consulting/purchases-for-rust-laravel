//! Opens a subscription Checkout (the PHP `CreateStripeCheckoutSessionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::params;
use crate::billing::{assert_supports, billing_mode, guard, idempotency_key, stripe_customer, trial_end_behavior};
use crate::data::CheckoutSubscription;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::CheckoutSession;

/// Creates a `mode=subscription` Checkout Session for the owner's customer; the subscription it
/// starts arrives by webhook.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateStripeCheckoutSession;

impl CreateStripeCheckoutSession {
    /// Opens the Checkout.
    ///
    /// # Errors
    ///
    /// No Stripe customer, invalid data, one subscription per owner already held, or Stripe
    /// refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        data: &CheckoutSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutSession> {
        data.validate()?;
        let customer = stripe_customer(owner).await?;
        let mode = data.billing_mode.or_else(billing_mode);
        assert_supports(mode)?;
        let body = params(data.to_params(&customer, mode, trial_end_behavior()));
        let key = self::idempotency_key(idempotency_key)?;
        guard(owner, async move || {
            Ok(CheckoutSession::from_raw(
                BillingApi::post("/checkout/sessions", body, Some(&key)).await?.body,
            ))
        })
        .await
    }
}
