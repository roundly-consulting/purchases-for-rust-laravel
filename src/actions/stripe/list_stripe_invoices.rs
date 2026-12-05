//! Lists an owner's invoices (the PHP `ListStripeInvoicesAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::billing::stripe_customer;
use crate::data::blank;
use crate::error::{PurchasesError, Result};
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::InvoiceList;

/// One page of the customer's invoices, newest first.
#[derive(Debug, Clone, Copy, Default)]
pub struct ListStripeInvoices;

impl ListStripeInvoices {
    /// The most invoices a page holds.
    pub const MAX_LIMIT: i64 = 100;

    /// A page of `limit` invoices, after `starting_after`.
    ///
    /// # Errors
    ///
    /// A limit out of range, a blank cursor, no Stripe customer, or Stripe refused.
    pub async fn execute(&self, owner: &ModelRef, limit: i64, starting_after: Option<&str>) -> Result<InvoiceList> {
        if !(1..=Self::MAX_LIMIT).contains(&limit) {
            return Err(PurchasesError::billing(format!(
                "An invoice page holds 1 to {} invoices.",
                Self::MAX_LIMIT
            )));
        }
        if starting_after.is_some_and(blank) {
            return Err(PurchasesError::billing("The invoice to start after has no Stripe id."));
        }
        let customer = stripe_customer(owner).await?;
        let body = BillingApi::get(
            "/invoices",
            json!({"customer": customer, "limit": limit, "starting_after": starting_after}),
        )
        .await?
        .body;
        Ok(InvoiceList::from_raw(&body))
    }
}
