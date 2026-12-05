//! A Stripe subscription object as a subscription result (the PHP `SubscriptionResults`): from a
//! `customer.subscription.*` webhook, a fetch, or a billing call's answer.

use laravel::time::Timestamp;
use serde_json::{Map, Value};

use super::amount::stripe_money;
use super::enums::SubscriptionStatus;
use super::objects::{SubscriptionObject, epoch, id_of};
use crate::config::PurchasesConfig;
use crate::data_set::DataSet;
use crate::enums::{ResultType, Signal, Status};
use crate::result::{ProviderResult, ResultItem};

/// What else a subscription result carries besides the object.
#[derive(Debug, Clone, Default)]
pub(crate) struct SubscriptionContext {
    pub name: Option<String>,
    pub fallback_id: Option<String>,
    pub event_id: Option<String>,
    pub signal: Option<Signal>,
}

/// `SubscriptionResults::fromObject()`. `past_due` is a grace period (access kept) unless
/// `PURCHASES_STRIPE_PAST_DUE=on_hold`; `unpaid` and `paused` are always on hold.
pub(crate) fn from_object(
    object: &Map<String, Value>,
    occurred_at: Option<Timestamp>,
    provider: &str,
    context: SubscriptionContext,
) -> ProviderResult {
    let subscription = SubscriptionObject::from_raw(object.clone());
    let mut data = DataSet::new(object.clone());
    let cancel_at_period_end = data.value("cancel_at_period_end");
    let cancel_at = data.value("cancel_at");
    let provider_id = subscription
        .id
        .clone()
        .unwrap_or_else(|| context.fallback_id.clone().unwrap_or_default());
    let mut result = ProviderResult::new(
        provider,
        ResultType::Subscription,
        provider_id,
        status(subscription.status),
    );
    result.transaction_id.clone_from(&subscription.id);
    // Stripe names no plan: the product names a subscription only when it is first recorded.
    result.name = context.name;
    result.product_id.clone_from(&subscription.product_id);
    result.active_from = subscription.current_period_start;
    result.trial_ends_at = subscription.trial_end;
    result.ends_at = subscription.current_period_end;
    result.items = items(&mut data);
    result.raw.clone_from(object);
    result.occurred_at = occurred_at;
    result.customer_id = id_of(data.value("customer"));
    result.cancel_at_period_end = cancel_at_period_end.as_ref().and_then(Value::as_bool);
    result.event_id = context.event_id;
    result.signal = context.signal;
    result.cancels_at = epoch(cancel_at);
    result
}

fn status(status: Option<SubscriptionStatus>) -> Status {
    match status {
        Some(SubscriptionStatus::PastDue) => {
            if PurchasesConfig::current().past_due_in_grace() {
                Status::InGrace
            } else {
                Status::OnHold
            }
        }
        Some(status) => status.status(),
        None => Status::Processing,
    }
}

fn items(data: &mut DataSet) -> Vec<ResultItem> {
    let list: Vec<Value> = match data.value("items.data") {
        Some(Value::Array(list)) => list,
        Some(Value::Object(map)) => map.into_iter().map(|(_, value)| value).collect(),
        _ => return Vec::new(),
    };
    let mut items = Vec::new();
    for raw in list {
        let Value::Object(raw) = raw else {
            continue;
        };
        let mut item = DataSet::new(raw);
        let id = id_of(item.value("id"));
        let price_id = id_of(item.value("price.id"));
        let quantity = item.value("quantity").as_ref().and_then(Value::as_i64);
        let name = ["price.nickname", "price.lookup_key", "price.product"]
            .into_iter()
            .find_map(|key| id_of(item.value(key)))
            .or_else(|| price_id.clone())
            .or_else(|| id.clone())
            .unwrap_or_else(|| "item".to_owned());
        let mut built = ResultItem::new(name);
        built.provider_id = id;
        built.price = stripe_money(&mut item, "price.unit_amount", "price.currency");
        built.quantity = quantity.unwrap_or(1);
        built.metered = item.value("price.recurring.usage_type") == Some(Value::String("metered".to_owned()));
        built.price_id = price_id;
        items.push(built);
    }
    items
}
