//! Makes a completed setup Checkout's payment method the customer's default (the PHP
//! `SetStripeDefaultPaymentMethodAction`).

use serde_json::{Value, json};

use crate::billing::idempotency_key;
use crate::config::PurchasesConfig;
use crate::error::Result;
use crate::providers::stripe::api::BillingApi;
use crate::result::ProviderResult;

/// Reads the session's setup intent (expanded, else fetched) and sets its payment method as the
/// customer's `invoice_settings.default_payment_method`: the method's id, or `None` when there
/// is no customer, no secret key or no method.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SetStripeDefaultPaymentMethod;

fn filled(value: Option<&Value>) -> Option<String> {
    super::filled(value)
}

impl SetStripeDefaultPaymentMethod {
    pub(crate) async fn execute(&self, session: &ProviderResult) -> Result<Option<String>> {
        let Some(customer) = session.customer_id.clone() else {
            return Ok(None);
        };
        if PurchasesConfig::current().stripe_secret().is_none() {
            return Ok(None);
        }
        let payment_method = match session.raw.get("setup_intent") {
            Some(Value::Object(intent)) => intent.get("payment_method").cloned(),
            intent => match filled(intent) {
                Some(intent) => BillingApi::get(&BillingApi::path(&["setup_intents", &intent])?, Value::Null)
                    .await?
                    .body
                    .get("payment_method")
                    .cloned(),
                None => None,
            },
        };
        let payment_method = match payment_method {
            Some(Value::Object(method)) => method.get("id").cloned(),
            other => other,
        };
        let Some(payment_method) = filled(payment_method.as_ref()) else {
            return Ok(None);
        };
        BillingApi::post(
            &BillingApi::path(&["customers", &customer])?,
            json!({"invoice_settings": {"default_payment_method": payment_method}}),
            Some(&idempotency_key(None)?),
        )
        .await?;
        Ok(Some(payment_method))
    }
}
