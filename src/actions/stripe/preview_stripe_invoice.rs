//! Previews a subscription's next invoice (the PHP `PreviewStripeInvoiceAction`).

use serde_json::{Map, Value};

use crate::billing::SubscriptionRef;
use crate::data::SubscriptionChange;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::InvoicePreview;

/// `POST /invoices/create_preview`, optionally with a change applied (its prorations).
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewStripeInvoice;

impl PreviewStripeInvoice {
    /// The next invoice, with `change` applied when given.
    ///
    /// # Errors
    ///
    /// A subscription that isn't Stripe's, an invalid change, or Stripe refused.
    pub async fn execute(
        &self,
        subscription: impl Into<SubscriptionRef>,
        change: Option<&SubscriptionChange>,
    ) -> Result<InvoicePreview> {
        let mut params = Map::new();
        params.insert(
            "subscription".to_owned(),
            Value::String(subscription.into().stripe_id()?),
        );
        if let Some(change) = change {
            change.validate()?;
            params.insert("subscription_details".to_owned(), change.to_preview_params());
        }
        Ok(InvoicePreview::from_raw(
            BillingApi::post("/invoices/create_preview", Value::Object(params), None)
                .await?
                .body,
        ))
    }
}
