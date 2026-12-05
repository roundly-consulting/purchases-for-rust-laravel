//! Opens a setup Checkout (the PHP `CreateStripeSetupSessionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::billing::{default_currency, idempotency_key, is_currency, stripe_customer};
use crate::error::{PurchasesError, Result};
use crate::providers::stripe::SETUP_DEFAULT_PAYMENT_METHOD;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::CheckoutSession;

/// A `mode=setup` Checkout that collects a payment method; when it completes, the webhook makes
/// that method the customer's default and fires `DefaultPaymentMethodUpdated`.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateStripeSetupSession;

impl CreateStripeSetupSession {
    /// Opens the setup Checkout in `currency` (else the configured one).
    ///
    /// # Errors
    ///
    /// No Stripe customer, no or a malformed currency, or Stripe refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        success_url: &str,
        cancel_url: &str,
        currency: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutSession> {
        let customer = stripe_customer(owner).await?;
        if let Some(currency) = currency
            && !is_currency(currency)
        {
            return Err(PurchasesError::billing("A currency is a three-letter ISO code."));
        }
        let currency = match currency {
            Some(currency) => currency.to_owned(),
            None => default_currency()?.ok_or_else(|| {
                PurchasesError::billing(
                    "A setup Checkout needs a currency: pass one, or set [purchases.settings.stripe.currency].",
                )
            })?,
        };
        let key = self::idempotency_key(idempotency_key)?;
        let body = json!({
            "mode": "setup",
            "customer": customer,
            "currency": currency.to_ascii_lowercase(),
            "success_url": success_url,
            "cancel_url": cancel_url,
            "metadata": {SETUP_DEFAULT_PAYMENT_METHOD: "true"},
        });
        Ok(CheckoutSession::from_raw(
            BillingApi::post("/checkout/sessions", body, Some(&key)).await?.body,
        ))
    }
}
