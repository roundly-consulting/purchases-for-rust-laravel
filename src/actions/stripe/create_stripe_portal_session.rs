//! Opens the customer portal (the PHP `CreateStripePortalSessionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::billing::{idempotency_key, stripe_customer};
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::PortalSession;

/// A billing-portal session for the owner's customer.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateStripePortalSession;

impl CreateStripePortalSession {
    /// Opens the portal, returning to `return_url`, with an optional portal configuration.
    ///
    /// # Errors
    ///
    /// No Stripe customer, a bad idempotency key, or Stripe refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        return_url: Option<&str>,
        configuration: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<PortalSession> {
        let customer = stripe_customer(owner).await?;
        let key = self::idempotency_key(idempotency_key)?;
        let body = json!({"customer": customer, "return_url": return_url, "configuration": configuration});
        Ok(PortalSession::from_raw(
            BillingApi::post("/billing_portal/sessions", body, Some(&key))
                .await?
                .body,
        ))
    }
}
