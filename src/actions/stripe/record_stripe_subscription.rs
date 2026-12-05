//! Records the subscription Stripe answered a billing call with (the PHP
//! `RecordStripeSubscriptionAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::actions::RecordProviderResult;
use crate::data::Recorded;
use crate::error::{Result, StripeError};
use crate::models::Subscription;
use crate::providers::stripe::api::BillingResponse;
use crate::providers::stripe::results::{SubscriptionContext, from_object};

/// Maps the answer into a subscription result and records it, linking `owner` and naming it
/// `name` when given; an answer that isn't a subscription is unreadable.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordStripeSubscription;

impl RecordStripeSubscription {
    pub(crate) async fn execute(
        &self,
        response: &BillingResponse,
        owner: Option<ModelRef>,
        name: Option<String>,
    ) -> Result<Subscription> {
        let id = response.body.get("id");
        let object = response
            .body
            .get("object")
            .cloned()
            .unwrap_or_else(|| Value::String("subscription".to_owned()));
        let readable = matches!(id, Some(Value::String(id)) if !id.is_empty())
            && object == Value::String("subscription".to_owned());
        if !readable {
            return Err(StripeError::unreadable(200, None).into());
        }
        let result = from_object(
            &response.body,
            response.date,
            "stripe",
            SubscriptionContext {
                name,
                ..SubscriptionContext::default()
            },
        );
        match RecordProviderResult.execute(&result, owner, true).await? {
            Some(Recorded::Subscription(subscription)) => Ok(subscription),
            _ => Err(StripeError::unreadable(200, None).into()),
        }
    }
}
