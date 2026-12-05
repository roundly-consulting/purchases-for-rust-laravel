//! Stripe's objects as the package reads them (the PHP `Providers\Stripe\ValueObjects`). Each
//! keeps the object Stripe sent in `raw`.

use laravel::time::{Timestamp, ToSpan, civil};
use money_for_rust_laravel::Money;
use serde_json::{Map, Value};

use super::amount::stripe_money;
use super::enums::{EventType, MeterAggregation, PaymentIntentStatus, SubscriptionStatus};
use crate::data_set::{self, DataSet};
use crate::time;

/// A string value, when it is a string.
pub(crate) fn text(value: Option<Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// A non-empty string value.
pub(crate) fn filled(value: Option<Value>) -> Option<String> {
    text(value).filter(|text| !text.is_empty())
}

/// An id, or the id of an expanded object, when it is a non-empty string.
pub(crate) fn id_of(value: Option<Value>) -> Option<String> {
    match value {
        Some(Value::Object(object)) => filled(object.get("id").cloned()),
        other => filled(other),
    }
}

/// An integer epoch, as a timestamp.
// Taken by value: every caller hands over a freshly read value.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn epoch(value: Option<Value>) -> Option<Timestamp> {
    value.as_ref().and_then(Value::as_i64).and_then(time::from_epoch)
}

/// A decoded webhook event envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct StripeEvent {
    /// The event id (`evt_…`).
    pub id: Option<String>,
    /// Its type.
    pub kind: EventType,
    /// `data.object`.
    pub object: Map<String, Value>,
    /// The whole event.
    pub raw: Map<String, Value>,
    /// When Stripe created it.
    pub created: Option<Timestamp>,
}

impl StripeEvent {
    /// Reads an event.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let kind = text(data.value("type"));
        let object = match data.value("data.object") {
            Some(Value::Object(object)) => object,
            _ => Map::new(),
        };
        Self {
            id: text(data.value("id")),
            kind: EventType::from_name(kind.as_deref().unwrap_or("unknown")),
            object,
            created: epoch(data.value("created")),
            raw,
        }
    }
}

/// A payment intent.
#[derive(Debug, Clone, PartialEq)]
pub struct PaymentIntent {
    /// `pi_…`.
    pub id: Option<String>,
    /// Its status.
    pub status: Option<PaymentIntentStatus>,
    /// Its amount.
    pub amount: Option<Money>,
    /// Its customer.
    pub customer: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// The object.
    pub raw: Map<String, Value>,
}

impl PaymentIntent {
    /// Reads a payment intent.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            id: text(data.value("id")),
            status: text(raw.get("status").cloned()).and_then(|status| PaymentIntentStatus::parse(&status)),
            amount: stripe_money(&mut data, "amount", "currency"),
            customer: text(data.value("customer")),
            description: text(data.value("description")),
            raw,
        }
    }
}

/// A Checkout session.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckoutSession {
    /// `cs_…`.
    pub id: Option<String>,
    /// `paid`, `unpaid`, `no_payment_required`.
    pub payment_status: Option<String>,
    /// The total.
    pub amount_total: Option<Money>,
    /// Its customer.
    pub customer: Option<String>,
    /// The subscription it started.
    pub subscription: Option<String>,
    /// The payment intent it created.
    pub payment_intent: Option<String>,
    /// The object.
    pub raw: Map<String, Value>,
    /// Where to send the customer.
    pub url: Option<String>,
}

impl CheckoutSession {
    /// Reads a session.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            id: text(data.value("id")),
            payment_status: text(data.value("payment_status")),
            amount_total: stripe_money(&mut data, "amount_total", "currency"),
            customer: text(data.value("customer")),
            subscription: text(data.value("subscription")),
            payment_intent: text(data.value("payment_intent")),
            url: text(data.value("url")),
            raw,
        }
    }
}

/// A customer's tax id (`eu_vat` `DE123456789`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxId {
    /// `txi_…`.
    pub id: String,
    /// `eu_vat`, …
    pub kind: String,
    /// The number.
    pub value: String,
}

impl TaxId {
    /// Reads a tax id, `None` unless it has a string id, type and value.
    #[must_use]
    pub fn try_from_raw(raw: &Map<String, Value>) -> Option<Self> {
        Some(Self {
            id: raw.get("id")?.as_str()?.to_owned(),
            kind: raw.get("type")?.as_str()?.to_owned(),
            value: raw.get("value")?.as_str()?.to_owned(),
        })
    }
}

/// A Stripe customer, as `customers().sync()` left it.
#[derive(Debug, Clone, PartialEq)]
pub struct Customer {
    /// `cus_…`.
    pub id: String,
    /// Its name.
    pub name: Option<String>,
    /// Its email.
    pub email: Option<String>,
    /// Its tax ids.
    pub tax_ids: Vec<TaxId>,
    /// Its string metadata.
    pub metadata: Map<String, Value>,
    /// The object.
    pub raw: Map<String, Value>,
}

impl Customer {
    /// Reads a customer.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let tax_ids = match data.value("tax_ids.data") {
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(Value::as_object)
                .filter_map(TaxId::try_from_raw)
                .collect(),
            Some(Value::Object(map)) => map
                .values()
                .filter_map(Value::as_object)
                .filter_map(TaxId::try_from_raw)
                .collect(),
            _ => Vec::new(),
        };
        let metadata = match data.value("metadata") {
            Some(Value::Object(map)) => map.into_iter().filter(|(_, value)| value.is_string()).collect(),
            _ => Map::new(),
        };
        Self {
            id: data.value("id").map_or_default(|id| php_string(&id)),
            name: filled(data.value("name")),
            email: filled(data.value("email")),
            tax_ids,
            metadata,
            raw,
        }
    }
}

/// PHP's `(string)` of a scalar.
fn php_string(value: &Value) -> String {
    crate::result::php_string(value).unwrap_or_default()
}

/// A Stripe invoice.
#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    /// `in_…`.
    pub id: Option<String>,
    /// `draft`, `open`, `paid`, `uncollectible`, `void`.
    pub status: Option<String>,
    /// What was paid.
    pub amount_paid: Option<Money>,
    /// Its customer.
    pub customer: Option<String>,
    /// The subscription that generated it.
    pub subscription: Option<String>,
    /// The object.
    pub raw: Map<String, Value>,
    /// Its number, once finalized.
    pub number: Option<String>,
    /// When it was created.
    pub created: Option<Timestamp>,
    /// The total after discounts and tax.
    pub total: Option<Money>,
    /// What the customer pays.
    pub amount_due: Option<Money>,
    /// The upper-case currency.
    pub currency: Option<String>,
    /// Where the customer views and pays it.
    pub hosted_invoice_url: Option<String>,
    /// Its PDF.
    pub invoice_pdf: Option<String>,
    /// When it is due (`send_invoice` collection only).
    pub due_date: Option<Timestamp>,
}

impl Invoice {
    /// Reads an invoice.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let subscription = data
            .value("parent.subscription_details.subscription")
            .filter(|value| !value.is_null());
        let subscription = subscription.or_else(|| data.value("subscription"));
        let currency = filled(data.value("currency")).map(|currency| currency.to_ascii_uppercase());
        Self {
            id: filled(data.value("id")),
            status: filled(data.value("status")),
            amount_paid: stripe_money(&mut data, "amount_paid", "currency"),
            customer: id_of(data.value("customer")),
            subscription: id_of(subscription),
            number: filled(data.value("number")),
            created: epoch(data.value("created")),
            total: stripe_money(&mut data, "total", "currency"),
            amount_due: stripe_money(&mut data, "amount_due", "currency"),
            currency,
            hosted_invoice_url: filled(data.value("hosted_invoice_url")),
            invoice_pdf: filled(data.value("invoice_pdf")),
            due_date: epoch(data.value("due_date")),
            raw,
        }
    }
}

/// One page of an owner's invoices, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceList {
    /// The invoices.
    pub invoices: Vec<Invoice>,
    /// Whether another page follows.
    pub has_more: bool,
}

impl InvoiceList {
    /// Reads a list.
    #[must_use]
    pub fn from_raw(raw: &Map<String, Value>) -> Self {
        let invoices = match raw.get("data") {
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(Value::as_object)
                .cloned()
                .map(Invoice::from_raw)
                .collect(),
            Some(Value::Object(map)) => map
                .values()
                .filter_map(Value::as_object)
                .cloned()
                .map(Invoice::from_raw)
                .collect(),
            _ => Vec::new(),
        };
        Self {
            invoices,
            has_more: raw.get("has_more") == Some(&Value::Bool(true)),
        }
    }

    /// The `starting_after` that reads the next page (the last invoice's id), `None` on the last.
    #[must_use]
    pub fn next_cursor(&self) -> Option<String> {
        if !self.has_more {
            return None;
        }
        self.invoices.last().and_then(|invoice| invoice.id.clone())
    }

    /// Whether the page holds no invoice.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.invoices.is_empty()
    }
}

/// One line of an invoice preview.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceLine {
    /// Its description.
    pub description: Option<String>,
    /// Its amount.
    pub amount: Option<Money>,
    /// Its quantity.
    pub quantity: Option<i64>,
    /// The price it bills.
    pub price_id: Option<String>,
    /// The subscription item it bills.
    pub subscription_item: Option<String>,
    /// Whether it prorates a mid-period change.
    pub proration: bool,
    /// Its period's start.
    pub period_start: Option<Timestamp>,
    /// Its period's end.
    pub period_end: Option<Timestamp>,
    /// The line.
    pub raw: Map<String, Value>,
}

impl InvoiceLine {
    /// Reads a line.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let description = text(data.value("description"));
        let quantity = data.value("quantity").as_ref().and_then(Value::as_i64);
        let proration = coalesce(&mut data, "parent.subscription_item_details.proration", "proration");
        let price = coalesce(&mut data, "pricing.price_details.price", "price");
        let item = coalesce(
            &mut data,
            "parent.subscription_item_details.subscription_item",
            "subscription_item",
        );
        Self {
            description,
            amount: stripe_money(&mut data, "amount", "currency"),
            quantity,
            price_id: id_of(price),
            subscription_item: id_of(item),
            proration: proration == Some(Value::Bool(true)),
            period_start: epoch(data.value("period.start")),
            period_end: epoch(data.value("period.end")),
            raw,
        }
    }
}

/// PHP's `$a ?? $b` over two reads: the first unless it is missing or null.
pub(crate) fn coalesce(data: &mut DataSet, first: &str, second: &str) -> Option<Value> {
    data.value(first)
        .filter(|value| !value.is_null())
        .or_else(|| data.value(second))
}

/// The invoice Stripe would issue next for a subscription, with a planned change applied.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoicePreview {
    /// What the customer would pay.
    pub amount_due: Option<Money>,
    /// The invoice total.
    pub total: Option<Money>,
    /// The total before discounts and tax.
    pub subtotal: Option<Money>,
    /// The upper-case currency.
    pub currency: Option<String>,
    /// The period's start.
    pub period_start: Option<Timestamp>,
    /// The period's end.
    pub period_end: Option<Timestamp>,
    /// When Stripe would charge it.
    pub next_payment_attempt: Option<Timestamp>,
    /// Its lines.
    pub lines: Vec<InvoiceLine>,
    /// The preview.
    pub raw: Map<String, Value>,
}

impl InvoicePreview {
    /// Reads a preview.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let currency = text(data.value("currency")).map(|currency| currency.to_ascii_uppercase());
        let lines = match data.value("lines.data") {
            Some(Value::Array(list)) => list
                .into_iter()
                .filter_map(|line| line.as_object().cloned())
                .map(InvoiceLine::from_raw)
                .collect(),
            Some(Value::Object(map)) => map
                .into_iter()
                .filter_map(|(_, line)| line.as_object().cloned())
                .map(InvoiceLine::from_raw)
                .collect(),
            _ => Vec::new(),
        };
        Self {
            amount_due: stripe_money(&mut data, "amount_due", "currency"),
            total: stripe_money(&mut data, "total", "currency"),
            subtotal: stripe_money(&mut data, "subtotal", "currency"),
            currency,
            period_start: epoch(data.value("period_start")),
            period_end: epoch(data.value("period_end")),
            next_payment_attempt: epoch(data.value("next_payment_attempt")),
            lines,
            raw,
        }
    }

    /// The lines that bill the planned change itself.
    #[must_use]
    pub fn prorations(&self) -> Vec<&InvoiceLine> {
        self.lines.iter().filter(|line| line.proration).collect()
    }
}

/// A billing meter.
#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    /// `mtr_…`.
    pub id: String,
    /// The event name usage is reported under.
    pub event_name: String,
    /// Its display name.
    pub display_name: Option<String>,
    /// How it aggregates.
    pub aggregation: Option<MeterAggregation>,
    /// Whether it is active.
    pub active: bool,
    /// The payload key carrying the customer.
    pub customer_payload_key: String,
    /// The payload key carrying the value.
    pub value_payload_key: String,
    /// The meter.
    pub raw: Map<String, Value>,
}

impl Meter {
    /// Reads a meter.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let display_name = text(data.value("display_name"));
        let customer_key = filled(data.value("customer_mapping.event_payload_key"));
        let value_key = filled(data.value("value_settings.event_payload_key"));
        let formula = text(data.value("default_aggregation.formula"));
        Self {
            id: data.value("id").map_or_default(|id| php_string(&id)),
            event_name: data.value("event_name").map_or_default(|name| php_string(&name)),
            display_name,
            aggregation: formula.and_then(|formula| MeterAggregation::parse(&formula)),
            active: data.value("status") == Some(Value::String("active".to_owned())),
            customer_payload_key: customer_key.unwrap_or_else(|| "stripe_customer_id".to_owned()),
            value_payload_key: value_key.unwrap_or_else(|| "value".to_owned()),
            raw,
        }
    }
}

/// A usage event Stripe accepted (receipt, not the billed total).
#[derive(Debug, Clone, PartialEq)]
pub struct MeterEvent {
    /// The meter's event name.
    pub event_name: String,
    /// The event's identifier.
    pub identifier: Option<String>,
    /// The payload.
    pub payload: Map<String, Value>,
    /// When the usage happened.
    pub timestamp: Option<Timestamp>,
    /// The event.
    pub raw: Map<String, Value>,
}

impl MeterEvent {
    /// Reads an event.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let identifier = text(data.value("identifier"));
        let timestamp = epoch(data.value("timestamp"));
        let payload = match data.value("payload") {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        Self {
            event_name: data.value("event_name").map_or_default(|name| php_string(&name)),
            identifier,
            payload,
            timestamp,
            raw,
        }
    }
}

/// A customer's last failed payment attempt.
#[derive(Debug, Clone, PartialEq)]
pub struct PaymentFailure {
    /// When the failed charge was made, else when the payment intent was created.
    pub at: Option<Timestamp>,
    /// `card_declined`, `expired_card`, …
    pub code: Option<String>,
    /// The issuer's reason (cards only).
    pub decline_code: Option<String>,
    /// Stripe's message, in English.
    pub message: Option<String>,
    /// The payment intent.
    pub payment_intent: Option<String>,
    /// The payment intent object.
    pub raw: Map<String, Value>,
}

impl PaymentFailure {
    /// Reads a failure off a payment intent.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let at = coalesce(&mut data, "latest_charge.created", "created");
        Self {
            at: epoch(at),
            code: filled(data.value("last_payment_error.code")),
            decline_code: filled(data.value("last_payment_error.decline_code")),
            message: filled(data.value("last_payment_error.message")),
            payment_intent: filled(data.value("id")),
            raw,
        }
    }
}

/// A payment method (the customer's default one).
#[derive(Debug, Clone, PartialEq)]
pub struct PaymentMethod {
    /// `pm_…`.
    pub id: String,
    /// `card`, `sepa_debit`, `us_bank_account`, … (`unknown` when Stripe sent none).
    pub kind: String,
    /// A card's lower-case brand (`visa`).
    pub brand: Option<String>,
    /// The last four digits.
    pub last4: Option<String>,
    /// A card's expiry month (1–12).
    pub exp_month: Option<i64>,
    /// A card's expiry year.
    pub exp_year: Option<i64>,
    /// The object.
    pub raw: Map<String, Value>,
}

impl PaymentMethod {
    /// Reads a payment method.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let kind = filled(data.value("type")).unwrap_or_else(|| "unknown".to_owned());
        let card = kind == "card";
        let month = data
            .value("card.exp_month")
            .as_ref()
            .and_then(Value::as_i64)
            .filter(|month| (1..=12).contains(month));
        let year = data
            .value("card.exp_year")
            .as_ref()
            .and_then(Value::as_i64)
            .filter(|year| (1970..=9999).contains(year));
        Self {
            id: data.value("id").map_or_default(|id| php_string(&id)),
            brand: if card { filled(data.value("card.brand")) } else { None },
            last4: filled(data.value(&format!("{kind}.last4"))),
            exp_month: if card { month } else { None },
            exp_year: if card { year } else { None },
            kind,
            raw,
        }
    }

    /// Whether it is a card.
    #[must_use]
    pub fn is_card(&self) -> bool {
        self.kind == "card"
    }

    /// The first moment the card no longer works (the start of the month after its expiry
    /// month, UTC), `None` without an expiry.
    #[must_use]
    pub fn expires_at(&self) -> Option<Timestamp> {
        let (Some(month), Some(year)) = (self.exp_month, self.exp_year) else {
            return None;
        };
        let first = civil::date(i16::try_from(year).ok()?, i8::try_from(month).ok()?, 1);
        let next = first.checked_add(1.month()).ok()?;
        next.to_zoned_datetime(laravel::time::tz::TimeZone::UTC)
            .ok()
            .map(|zoned| zoned.timestamp())
    }

    /// Whether the card's expiry month has ended at `at` (now by default).
    #[must_use]
    pub fn is_expired(&self, at: Option<Timestamp>) -> bool {
        self.expires_at()
            .is_some_and(|expires| at.unwrap_or_else(time::now) >= expires)
    }
}

/// A Customer Portal session: send the customer to `url` (short-lived, never store it).
#[derive(Debug, Clone, PartialEq)]
pub struct PortalSession {
    /// `bps_…`.
    pub id: String,
    /// Where to send the customer.
    pub url: String,
    /// Its customer.
    pub customer: Option<String>,
    /// Where the portal returns to.
    pub return_url: Option<String>,
    /// The object.
    pub raw: Map<String, Value>,
}

impl PortalSession {
    /// Reads a session.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let customer = text(data.value("customer"));
        let return_url = text(data.value("return_url"));
        Self {
            id: data.value("id").map_or_default(|id| php_string(&id)),
            url: data.value("url").map_or_default(|url| php_string(&url)),
            customer,
            return_url,
            raw,
        }
    }
}

/// A Stripe subscription object (the PHP `ValueObjects\Subscription`). Since API version
/// 2025-03-31 the period lives on each item; both shapes are read, the items as the earliest
/// start and the latest end.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionObject {
    /// `sub_…`.
    pub id: Option<String>,
    /// Its status.
    pub status: Option<SubscriptionStatus>,
    /// Its customer.
    pub customer: Option<String>,
    /// The period's start.
    pub current_period_start: Option<Timestamp>,
    /// The period's end.
    pub current_period_end: Option<Timestamp>,
    /// When the trial ends.
    pub trial_end: Option<Timestamp>,
    /// When it was canceled.
    pub canceled_at: Option<Timestamp>,
    /// The object.
    pub raw: Map<String, Value>,
    /// The first item's price's product.
    pub product_id: Option<String>,
}

impl SubscriptionObject {
    /// Reads a subscription.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let id = text(data.value("id"));
        let status = text(raw.get("status").cloned()).and_then(|status| SubscriptionStatus::parse(&status));
        let customer = text(data.value("customer"));
        let start = numeric_epoch(data.value("current_period_start"))
            .or_else(|| item_period(&mut data, "current_period_start", true));
        let end = numeric_epoch(data.value("current_period_end"))
            .or_else(|| item_period(&mut data, "current_period_end", false));
        let trial_end = numeric_epoch(data.value("trial_end"));
        let canceled_at = numeric_epoch(data.value("canceled_at"));
        let product_id = id_of(data.value("items.data.0.price.product"));
        Self {
            id,
            status,
            customer,
            current_period_start: start,
            current_period_end: end,
            trial_end,
            canceled_at,
            raw,
            product_id,
        }
    }
}

/// An `is_numeric` value's `(int)`, as an epoch.
fn numeric_epoch(value: Option<Value>) -> Option<Timestamp> {
    let value = value?;
    if !data_set::is_numeric(&value) {
        return None;
    }
    time::from_epoch(data_set::php_int(&value))
}

fn item_period(data: &mut DataSet, key: &str, earliest: bool) -> Option<Timestamp> {
    let items = data.value("items.data");
    let list: Vec<Value> = match items {
        Some(Value::Array(list)) => list,
        Some(Value::Object(map)) => map.into_iter().map(|(_, value)| value).collect(),
        _ => Vec::new(),
    };
    let mut picked: Option<i64> = None;
    for item in &list {
        let Some(value) = item.get(key).and_then(Value::as_i64) else {
            continue;
        };
        if picked.is_none_or(|held| if earliest { value < held } else { value > held }) {
            picked = Some(value);
        }
    }
    picked.and_then(time::from_epoch)
}
