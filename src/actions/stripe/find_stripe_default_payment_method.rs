//! Reads a customer's default payment method (the PHP `FindStripeDefaultPaymentMethodAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::billing::customers;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::PaymentMethod;

/// The method in the customer's `invoice_settings.default_payment_method`: `None` for an owner
/// without a Stripe customer, a deleted customer, or no default.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindStripeDefaultPaymentMethod;

impl FindStripeDefaultPaymentMethod {
    /// The owner's default payment method.
    ///
    /// # Errors
    ///
    /// Stripe refused.
    pub async fn execute(&self, owner: &ModelRef) -> Result<Option<PaymentMethod>> {
        let Some(customer) = customers().await.customer_id(owner, "stripe").await? else {
            return Ok(None);
        };
        let body = BillingApi::get(
            &BillingApi::path(&["customers", &customer])?,
            json!({"expand": ["invoice_settings.default_payment_method"]}),
        )
        .await?
        .body;
        if body.get("deleted") == Some(&Value::Bool(true)) {
            return Ok(None);
        }
        let mut method = body
            .get("invoice_settings")
            .and_then(|settings| settings.get("default_payment_method"))
            .cloned();
        if let Some(Value::String(id)) = &method
            && !id.is_empty()
        {
            method = Some(Value::Object(
                BillingApi::get(&BillingApi::path(&["payment_methods", id])?, Value::Null)
                    .await?
                    .body,
            ));
        }
        Ok(match method {
            Some(Value::Object(method)) if matches!(method.get("id"), Some(Value::String(id)) if !id.is_empty()) => {
                Some(PaymentMethod::from_raw(method))
            }
            _ => None,
        })
    }
}
