//! Starts a subscription with its payment details (the PHP `StartStripeSubscriptionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use super::{RecordStripeSubscription, filled, params};
use crate::billing::{
    assert_api_version, assert_supports, billing_mode, guard, idempotency_key, stripe_customer, trial_end_behavior,
};
use crate::data::{CreateSubscription, StartedSubscription};
use crate::error::Result;
use crate::providers::stripe::api::{BillingApi, BillingResponse};

/// Creates the subscription with its first invoice's confirmation secret expanded, records it,
/// and, while it is `incomplete`, hands back how to pay that invoice (the Payment Element's
/// client secret, the hosted invoice page).
#[derive(Debug, Clone, Copy, Default)]
pub struct StartStripeSubscription;

impl StartStripeSubscription {
    /// The Stripe API version the confirmation secret needs.
    pub const MINIMUM_API_VERSION: &str = "2025-03-31.basil";

    /// Starts it.
    ///
    /// # Errors
    ///
    /// No Stripe customer, an older API version, invalid data, one subscription per owner
    /// already held, or Stripe refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        data: &CreateSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<StartedSubscription> {
        data.validate()?;
        let customer = stripe_customer(owner).await?;
        assert_api_version(
            Self::MINIMUM_API_VERSION,
            "Starting a subscription with its payment details",
        )?;
        let mode = data.billing_mode.or_else(billing_mode);
        assert_supports(mode)?;
        let mut body = data.to_params(&customer, mode, trial_end_behavior());
        body.insert("expand".to_owned(), json!(["latest_invoice.confirmation_secret"]));
        let body = params(body);
        let key = self::idempotency_key(idempotency_key)?;
        let name = data.name.clone();
        let linked = owner.clone();
        guard(owner, async move || {
            let response = BillingApi::post("/subscriptions", body, Some(&key)).await?;
            let invoice = response.body.get("latest_invoice").cloned();
            let mut recorded = response.body.clone();
            if let Some(Value::Object(invoice)) = &invoice {
                let id = match invoice.get("id") {
                    Some(Value::String(id)) => Value::String(id.clone()),
                    _ => Value::Null,
                };
                recorded.insert("latest_invoice".to_owned(), id);
            }
            let subscription = RecordStripeSubscription
                .execute(
                    &BillingResponse {
                        body: recorded,
                        date: response.date,
                    },
                    Some(linked),
                    name,
                )
                .await?;
            let incomplete = response.body.get("status").and_then(Value::as_str) == Some("incomplete");
            let Some(Value::Object(invoice)) = invoice.filter(|_| incomplete) else {
                return Ok(StartedSubscription {
                    subscription,
                    invoice_id: None,
                    hosted_invoice_url: None,
                    client_secret: None,
                });
            };
            Ok(StartedSubscription {
                subscription,
                invoice_id: filled(invoice.get("id")),
                hosted_invoice_url: filled(invoice.get("hosted_invoice_url")),
                client_secret: filled(
                    invoice
                        .get("confirmation_secret")
                        .and_then(|secret| secret.get("client_secret")),
                ),
            })
        })
        .await
    }
}
