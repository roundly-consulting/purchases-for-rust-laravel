//! What a provider maps its native payload into: one provider-agnostic result (the PHP
//! `GenericResult`), its line items, and the audit snapshot it is stored and replayed as.

use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::enums::{NotificationOrigin, ResultType, Signal, Status};
use crate::time;

/// A single line item of a result. `metered` marks a usage-based item (a Stripe metered price),
/// stored with a null quantity; `price_id` is the provider's price (a Stripe `price_…`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultItem {
    /// The item's name.
    pub name: String,
    /// The provider's id of the item (a Stripe `si_…`).
    pub provider_id: Option<String>,
    /// The item's price.
    pub price: Option<Money>,
    /// How many (1 when the provider gives none).
    pub quantity: i64,
    /// A usage-based item, without a quantity.
    pub metered: bool,
    /// The provider's price id.
    pub price_id: Option<String>,
}

impl ResultItem {
    /// An item of `name`, quantity 1.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            provider_id: None,
            price: None,
            quantity: 1,
            metered: false,
            price_id: None,
        }
    }

    /// With the provider's item id.
    #[must_use]
    pub fn provider_id(mut self, id: impl Into<String>) -> Self {
        self.provider_id = Some(id.into());
        self
    }

    /// With a price.
    #[must_use]
    pub fn price(mut self, price: Money) -> Self {
        self.price = Some(price);
        self
    }

    /// With a quantity.
    #[must_use]
    pub fn quantity(mut self, quantity: i64) -> Self {
        self.quantity = quantity;
        self
    }

    /// Metered (usage-based), or not.
    #[must_use]
    pub fn metered(mut self, metered: bool) -> Self {
        self.metered = metered;
        self
    }

    /// With the provider's price id.
    #[must_use]
    pub fn price_id(mut self, id: impl Into<String>) -> Self {
        self.price_id = Some(id.into());
        self
    }
}

/// A provider-agnostic result every provider maps its native payload into; the original payload
/// stays reachable through [`raw`](Self::raw). Build one with [`ProviderResult::new`] and the
/// builder methods; it serializes so a queued job can carry it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderResult {
    /// The provider's id (`apple`, `google`, `stripe`, or a host's own).
    pub provider: String,
    /// What it records.
    #[serde(rename = "type")]
    pub kind: ResultType,
    /// The provider's id of the purchase, subscription or refund.
    pub provider_id: String,
    /// The status it records.
    pub status: Status,
    /// The provider's transaction id.
    pub transaction_id: Option<String>,
    /// The plan name the provider gives (Stripe gives none).
    pub name: Option<String>,
    /// The provider's product id.
    pub product_id: Option<String>,
    /// The price.
    pub price: Option<Money>,
    /// When the paid period started.
    pub active_from: Option<Timestamp>,
    /// When a trial ends.
    pub trial_ends_at: Option<Timestamp>,
    /// When the paid period ends (a refund's revocation date).
    pub ends_at: Option<Timestamp>,
    /// The line items.
    pub items: Vec<ResultItem>,
    /// The provider's payload (only the keys the provider read, in their order).
    pub raw: Map<String, Value>,
    /// Why it was refunded.
    pub refund_reason: Option<String>,
    /// Whether a refund is a chargeback (a dispute).
    pub chargeback: bool,
    /// When the provider says the event happened.
    pub occurred_at: Option<Timestamp>,
    /// The provider's customer (a Stripe `cus_…`).
    pub customer_id: Option<String>,
    /// Whether a subscription cancels at its period end; `None` when the provider doesn't say.
    pub cancel_at_period_end: Option<bool>,
    /// The provider's event id (a Stripe `evt_…`, an Apple `notificationUUID`, a Google
    /// Pub/Sub `messageId`).
    pub event_id: Option<String>,
    /// What the event announces beyond the state it records.
    pub signal: Option<Signal>,
    /// The subscription a notification is about, when it isn't the subscription itself.
    pub subscription_id: Option<String>,
    /// When a scheduled cancellation takes effect (Stripe `cancel_at`).
    pub cancels_at: Option<Timestamp>,
}

impl ProviderResult {
    /// A result of `kind` from `provider`, for `provider_id`, in `status`.
    pub fn new(provider: impl Into<String>, kind: ResultType, provider_id: impl Into<String>, status: Status) -> Self {
        Self {
            provider: provider.into(),
            kind,
            provider_id: provider_id.into(),
            status,
            transaction_id: None,
            name: None,
            product_id: None,
            price: None,
            active_from: None,
            trial_ends_at: None,
            ends_at: None,
            items: Vec::new(),
            raw: Map::new(),
            refund_reason: None,
            chargeback: false,
            occurred_at: None,
            customer_id: None,
            cancel_at_period_end: None,
            event_id: None,
            signal: None,
            subscription_id: None,
            cancels_at: None,
        }
    }

    /// With the transaction id.
    #[must_use]
    pub fn transaction_id(mut self, id: impl Into<String>) -> Self {
        self.transaction_id = Some(id.into());
        self
    }

    /// With the plan name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// With the product id.
    #[must_use]
    pub fn product_id(mut self, id: impl Into<String>) -> Self {
        self.product_id = Some(id.into());
        self
    }

    /// With the price.
    #[must_use]
    pub fn price(mut self, price: Money) -> Self {
        self.price = Some(price);
        self
    }

    /// With the paid period's start.
    #[must_use]
    pub fn active_from(mut self, at: Timestamp) -> Self {
        self.active_from = Some(at);
        self
    }

    /// With the trial's end.
    #[must_use]
    pub fn trial_ends_at(mut self, at: Timestamp) -> Self {
        self.trial_ends_at = Some(at);
        self
    }

    /// With the paid period's end.
    #[must_use]
    pub fn ends_at(mut self, at: Timestamp) -> Self {
        self.ends_at = Some(at);
        self
    }

    /// With the line items.
    #[must_use]
    pub fn items(mut self, items: Vec<ResultItem>) -> Self {
        self.items = items;
        self
    }

    /// With the provider's payload.
    #[must_use]
    pub fn raw(mut self, raw: Map<String, Value>) -> Self {
        self.raw = raw;
        self
    }

    /// With the refund reason.
    #[must_use]
    pub fn refund_reason(mut self, reason: impl Into<String>) -> Self {
        self.refund_reason = Some(reason.into());
        self
    }

    /// As a chargeback, or not.
    #[must_use]
    pub fn chargeback(mut self, chargeback: bool) -> Self {
        self.chargeback = chargeback;
        self
    }

    /// With when it happened.
    #[must_use]
    pub fn occurred_at(mut self, at: Timestamp) -> Self {
        self.occurred_at = Some(at);
        self
    }

    /// With the provider's customer.
    #[must_use]
    pub fn customer_id(mut self, id: impl Into<String>) -> Self {
        self.customer_id = Some(id.into());
        self
    }

    /// With whether it cancels at its period end.
    #[must_use]
    pub fn cancel_at_period_end(mut self, cancels: bool) -> Self {
        self.cancel_at_period_end = Some(cancels);
        self
    }

    /// With the provider's event id.
    #[must_use]
    pub fn event_id(mut self, id: impl Into<String>) -> Self {
        self.event_id = Some(id.into());
        self
    }

    /// With a signal.
    #[must_use]
    pub fn signal(mut self, signal: Signal) -> Self {
        self.signal = Some(signal);
        self
    }

    /// With the subscription it is about.
    #[must_use]
    pub fn subscription_id(mut self, id: impl Into<String>) -> Self {
        self.subscription_id = Some(id.into());
        self
    }

    /// With when a scheduled cancellation takes effect.
    #[must_use]
    pub fn cancels_at(mut self, at: Timestamp) -> Self {
        self.cancels_at = Some(at);
        self
    }

    /// The audit snapshot (`NotificationResultFactory::snapshot()`): the PHP key order, prices as
    /// `{minor, decimal, currency}`, dates as ISO 8601 in UTC.
    #[must_use]
    pub fn snapshot(&self, origin: NotificationOrigin) -> Value {
        let money = |price: Option<&Money>| price.map_or(Value::Null, Money::to_json);
        let date = |at: Option<Timestamp>| at.map_or(Value::Null, |at| Value::String(time::iso(at)));
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|item| {
                json!({
                    "name": item.name,
                    "provider_id": item.provider_id,
                    "price": money(item.price.as_ref()),
                    "quantity": item.quantity,
                    "metered": item.metered,
                    "price_id": item.price_id,
                })
            })
            .collect();
        json!({
            "origin": origin.as_str(),
            "provider": self.provider,
            "type": self.kind.as_str(),
            "provider_id": self.provider_id,
            "status": self.status.as_str(),
            "transaction_id": self.transaction_id,
            "name": self.name,
            "product_id": self.product_id,
            "price": money(self.price.as_ref()),
            "active_from": date(self.active_from),
            "trial_ends_at": date(self.trial_ends_at),
            "ends_at": date(self.ends_at),
            "refund_reason": self.refund_reason,
            "chargeback": self.chargeback,
            "occurred_at": date(self.occurred_at),
            "customer_id": self.customer_id,
            "cancel_at_period_end": self.cancel_at_period_end,
            "event_id": self.event_id,
            "signal": self.signal.map(Signal::as_str),
            "subscription_id": self.subscription_id,
            "cancels_at": date(self.cancels_at),
            "items": items,
            "raw": Value::Object(self.raw.clone()),
        })
    }

    /// Rebuilds a result from an audit snapshot (`NotificationResultFactory::fromNotification()`),
    /// or `None` when it has no known type, status or provider id, or a price that can't be read.
    /// `provider` names the row's provider, used when the snapshot names none.
    #[must_use]
    pub fn from_snapshot(snapshot: &Value, provider: &str) -> Option<Self> {
        let data = snapshot.as_object()?;
        let kind = ResultType::parse(data.get("type")?.as_str()?)?;
        let status = Status::parse(data.get("status")?.as_str()?)?;
        let provider_id = php_string(data.get("provider_id").filter(|value| !value.is_null())?)?;
        let raw = data.get("raw").and_then(Value::as_object).cloned().unwrap_or_default();
        let string = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
        let moment = |key: &str| data.get(key).and_then(Value::as_str).and_then(time::parse_loose);
        let price = snapshot_money(data.get("price"))?;
        let items = snapshot_items(data.get("items"))?;
        let cancels_at = if data.contains_key("cancels_at") {
            moment("cancels_at")
        } else {
            raw.get("cancel_at").and_then(Value::as_i64).and_then(time::from_epoch)
        };
        Some(Self {
            provider: data
                .get("provider")
                .filter(|value| !value.is_null())
                .and_then(php_string)
                .unwrap_or_else(|| provider.to_owned()),
            kind,
            provider_id,
            status,
            transaction_id: string("transaction_id"),
            name: string("name"),
            product_id: string("product_id"),
            price,
            active_from: moment("active_from"),
            trial_ends_at: moment("trial_ends_at"),
            ends_at: moment("ends_at"),
            items,
            raw,
            refund_reason: string("refund_reason"),
            chargeback: data.get("chargeback").is_some_and(php_truthy),
            occurred_at: moment("occurred_at"),
            customer_id: string("customer_id"),
            cancel_at_period_end: data.get("cancel_at_period_end").and_then(Value::as_bool),
            event_id: string("event_id"),
            signal: data.get("signal").and_then(Value::as_str).and_then(Signal::parse),
            subscription_id: string("subscription_id"),
            cancels_at,
        })
    }
}

/// A snapshot price: `None` (inside `Some`) for anything that isn't an object; `None` when an
/// object can't be read as money (PHP's `MoneyException` makes the whole rebuild fail).
#[allow(clippy::option_option)]
fn snapshot_money(value: Option<&Value>) -> Option<Option<Money>> {
    match value {
        Some(value @ Value::Object(_)) => Money::from_json(value).ok().map(Some),
        // A PHP list is an array too, and `Money::fromArray` of one fails.
        Some(Value::Array(_)) => None,
        _ => Some(None),
    }
}

fn snapshot_items(value: Option<&Value>) -> Option<Vec<ResultItem>> {
    let mut items = Vec::new();
    let entries: Vec<&Value> = match value {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(Value::Object(map)) => map.values().collect(),
        _ => Vec::new(),
    };
    for entry in entries {
        let Some(item) = entry.as_object() else { continue };
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let string = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
        items.push(ResultItem {
            name: name.to_owned(),
            provider_id: string("provider_id"),
            price: snapshot_money(item.get("price"))?,
            quantity: item.get("quantity").and_then(Value::as_i64).unwrap_or(1),
            metered: item.get("metered") == Some(&Value::Bool(true)),
            price_id: string("price_id"),
        });
    }
    Some(items)
}

/// PHP's `(string)` of a scalar.
pub(crate) fn php_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(true) => Some("1".to_owned()),
        Value::Bool(false) | Value::Null => Some(String::new()),
        _ => None,
    }
}

/// PHP's `(bool)`.
pub(crate) fn php_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty() && text != "0",
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// The result of a provider's credential check (`purchases:verify`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectivityResult {
    /// Whether the credentials work.
    pub ok: bool,
    /// What the check found.
    pub message: String,
}

impl ConnectivityResult {
    /// A passed check.
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
        }
    }

    /// A failed check.
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eur(minor: i64) -> Money {
        Money::of_minor(minor, "EUR").unwrap_or_else(|error| panic!("{error}"))
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap_or_default()
    }

    #[test]
    fn a_built_result_round_trips_through_its_snapshot() {
        let item = ResultItem::new("Gold")
            .provider_id("si_1")
            .price(eur(999))
            .quantity(3)
            .metered(true)
            .price_id("price_1");
        let mut raw = Map::new();
        raw.insert("id".to_owned(), json!("sub_1"));
        let result = ProviderResult::new("stripe", ResultType::Subscription, "sub_1", Status::Completed)
            .transaction_id("in_1")
            .name("Gold plan")
            .product_id("prod_1")
            .price(eur(2997))
            .active_from(at(1_790_000_000))
            .trial_ends_at(at(1_790_086_400))
            .ends_at(at(1_792_592_000))
            .items(vec![item])
            .raw(raw)
            .refund_reason("duplicate")
            .chargeback(true)
            .occurred_at(at(1_790_000_001))
            .customer_id("cus_1")
            .cancel_at_period_end(true)
            .event_id("evt_1")
            .signal(Signal::TrialWillEnd)
            .subscription_id("sub_1")
            .cancels_at(at(1_792_592_000));
        let snapshot = result.snapshot(NotificationOrigin::Provider);
        assert_eq!(ProviderResult::from_snapshot(&snapshot, "other"), Some(result));
    }

    #[test]
    fn a_snapshot_it_cannot_read_rebuilds_nothing() {
        let base =
            json!({"type": "purchase", "status": "completed", "provider_id": 5, "raw": {"cancel_at": 1_790_000_000}});
        let rebuilt = ProviderResult::from_snapshot(&base, "apple").unwrap_or_else(|| panic!("readable"));
        assert_eq!(
            (rebuilt.provider.as_str(), rebuilt.provider_id.as_str()),
            ("apple", "5")
        );
        assert_eq!(rebuilt.cancels_at, Some(at(1_790_000_000)));
        for broken in [
            json!({"type": "nope", "status": "completed", "provider_id": "1"}),
            json!({"type": "purchase", "status": "completed", "provider_id": null}),
            json!({"type": "purchase", "status": "completed", "provider_id": "1", "price": []}),
            json!({"type": "purchase", "status": "completed", "provider_id": "1", "items": [{"name": "x", "price": {"amount": "x"}}]}),
        ] {
            assert_eq!(ProviderResult::from_snapshot(&broken, "apple"), None, "{broken}");
        }
        let items = json!({"type": "purchase", "status": "completed", "provider_id": "1", "items": {"a": {"name": "x"}, "b": 5, "c": {}}});
        assert_eq!(
            ProviderResult::from_snapshot(&items, "apple").map(|result| result.items.len()),
            Some(1)
        );
        assert_eq!(php_string(&json!(true)).as_deref(), Some("1"));
        assert_eq!(php_string(&json!(false)).as_deref(), Some(""));
        assert_eq!(php_string(&json!([])), None);
        assert!(php_truthy(&json!("a")) && php_truthy(&json!([1])) && php_truthy(&json!({"a": 1})));
        assert!(!php_truthy(&json!("0")) && !php_truthy(&json!(0.0)) && !php_truthy(&json!(null)));
    }
}
