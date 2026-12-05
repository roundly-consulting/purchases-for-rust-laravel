//! Stripe billing inputs and outputs (the PHP `DataTransferObjects\Stripe`). Each input checks
//! itself when it is turned into Stripe parameters, before any call, with the PHP twin's
//! messages; a `None` parameter is left out of the request.

use std::fmt;

use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use crate::billing::ItemRef;
use crate::error::{PurchasesError, Result};
use crate::models::Subscription;
use crate::providers::stripe::enums::{
    BillingMode, CancelAt, CollectionMethod, MeterAggregation, MissingPaymentMethod, PaymentBehavior,
    PaymentMethodCollection, ProrationBehavior, SaveDefaultPaymentMethod,
};

fn invalid(message: &str) -> PurchasesError {
    PurchasesError::billing(message)
}

/// PHP's `trim($value) === ''`.
pub(crate) fn blank(value: &str) -> bool {
    value.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B']).is_empty()
}

fn metadata(map: &Map<String, Value>) -> Value {
    if map.is_empty() {
        Value::Null
    } else {
        Value::Object(map.clone())
    }
}

/// A customer's address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddressData {
    /// Line 1.
    pub line1: Option<String>,
    /// Line 2.
    pub line2: Option<String>,
    /// The city.
    pub city: Option<String>,
    /// The state.
    pub state: Option<String>,
    /// The postal code.
    pub postal_code: Option<String>,
    /// The ISO country (upper-cased when sent).
    pub country: Option<String>,
}

impl AddressData {
    pub(crate) fn to_params(&self) -> Value {
        json!({
            "line1": self.line1,
            "line2": self.line2,
            "city": self.city,
            "state": self.state,
            "postal_code": self.postal_code,
            "country": self.country.as_ref().map(|country| country.to_ascii_uppercase()),
        })
    }
}

/// A customer tax id (`eu_vat`, `DE123456789`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxIdData {
    /// The type.
    pub kind: String,
    /// The number.
    pub value: String,
}

impl TaxIdData {
    /// A tax id.
    #[must_use]
    pub fn new(kind: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            value: value.into(),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if blank(&self.kind) || blank(&self.value) {
            return Err(invalid("A tax id needs a type and a value."));
        }
        Ok(())
    }

    /// Whether Stripe's tax id is this one (the number compared without spaces, any case).
    #[must_use]
    pub fn matches(&self, kind: &str, value: &str) -> bool {
        kind == self.kind && normalized(value) == normalized(&self.value)
    }
}

fn normalized(value: &str) -> String {
    // `preg_replace('/\s+/', '')`: PCRE's `\s` is ASCII whitespace with the vertical tab.
    value
        .chars()
        .filter(|char| !matches!(char, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
        .collect::<String>()
        .to_ascii_uppercase()
}

/// What `customers().sync()` writes. `tax_ids: None` leaves Stripe's tax ids alone; a list
/// (even empty) makes them exactly that list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomerData {
    /// The name.
    pub name: Option<String>,
    /// The email.
    pub email: Option<String>,
    /// The address.
    pub address: Option<AddressData>,
    /// The tax ids.
    pub tax_ids: Option<Vec<TaxIdData>>,
    /// String metadata.
    pub metadata: Map<String, Value>,
    /// The preferred locale.
    pub preferred_locale: Option<String>,
}

impl CustomerData {
    /// An empty customer update.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// With a name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// With an email.
    #[must_use]
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    /// With an address.
    #[must_use]
    pub fn address(mut self, address: AddressData) -> Self {
        self.address = Some(address);
        self
    }

    /// With exactly these tax ids.
    #[must_use]
    pub fn tax_ids(mut self, tax_ids: Vec<TaxIdData>) -> Self {
        self.tax_ids = Some(tax_ids);
        self
    }

    /// With a metadata entry.
    #[must_use]
    pub fn metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), Value::String(value.into()));
        self
    }

    /// With a preferred locale.
    #[must_use]
    pub fn preferred_locale(mut self, locale: impl Into<String>) -> Self {
        self.preferred_locale = Some(locale.into());
        self
    }

    pub(crate) fn to_params(&self) -> Result<Map<String, Value>> {
        for tax_id in self.tax_ids.iter().flatten() {
            tax_id.validate()?;
        }
        Ok(object(json!({
            "name": self.name,
            "email": self.email,
            "address": self.address.as_ref().map(AddressData::to_params),
            "metadata": metadata(&self.metadata),
            "preferred_locales": self.preferred_locale.as_ref().map(|locale| vec![locale.clone()]),
        })))
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// One price a subscription bills.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionPrice {
    /// The Stripe price.
    pub price: String,
    /// The quantity (none for a metered price).
    pub quantity: Option<i64>,
    /// String metadata.
    pub metadata: Map<String, Value>,
}

impl SubscriptionPrice {
    /// A licensed price with a quantity.
    #[must_use]
    pub fn licensed(price: impl Into<String>, quantity: i64) -> Self {
        Self {
            price: price.into(),
            quantity: Some(quantity),
            metadata: Map::new(),
        }
    }

    /// A metered price (no quantity).
    #[must_use]
    pub fn metered(price: impl Into<String>) -> Self {
        Self {
            price: price.into(),
            quantity: None,
            metadata: Map::new(),
        }
    }

    /// Adds a metadata value to the item.
    #[must_use]
    pub fn metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), Value::String(value.into()));
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if blank(&self.price) {
            return Err(invalid("A subscription price needs a Stripe price id."));
        }
        if self.quantity.is_some_and(|quantity| quantity < 0) {
            return Err(invalid("A quantity cannot be negative."));
        }
        Ok(())
    }

    fn to_params(&self) -> Value {
        json!({"price": self.price, "quantity": self.quantity, "metadata": metadata(&self.metadata)})
    }
}

fn validate_trial(
    prices: &[SubscriptionPrice],
    trial_days: Option<i64>,
    trial_end: Option<MissingPaymentMethod>,
) -> Result<()> {
    if prices.is_empty() {
        return Err(invalid("A subscription needs at least one price."));
    }
    for price in prices {
        price.validate()?;
    }
    if trial_days.is_some_and(|days| days < 1) {
        return Err(invalid("A trial must last at least one day."));
    }
    if trial_end.is_some() && trial_days.is_none() {
        return Err(invalid("A trial end behaviour needs a trial."));
    }
    Ok(())
}

fn trial_settings(trial_end: Option<MissingPaymentMethod>) -> Value {
    trial_end.map_or(
        Value::Null,
        |end| json!({"end_behavior": {"missing_payment_method": end.as_str()}}),
    )
}

/// A subscription to create (`subscriptions().create()` / `start()`).
#[derive(Debug, Clone, PartialEq)]
pub struct CreateSubscription {
    /// The prices it bills.
    pub prices: Vec<SubscriptionPrice>,
    /// The name it is recorded under.
    pub name: Option<String>,
    /// Trial days.
    pub trial_days: Option<i64>,
    /// Stripe Tax.
    pub automatic_tax: Option<bool>,
    /// How it is collected.
    pub collection_method: Option<CollectionMethod>,
    /// Days until a sent invoice is due (`send_invoice` only).
    pub days_until_due: Option<i64>,
    /// How a payment that needs action is handled.
    pub payment_behavior: Option<PaymentBehavior>,
    /// String metadata.
    pub metadata: Map<String, Value>,
    /// The billing mode (else the configured one).
    pub billing_mode: Option<BillingMode>,
    /// What a trial ending without a payment method does (else the configured behaviour).
    pub trial_end_behavior: Option<MissingPaymentMethod>,
    /// Whether the payment method becomes the subscription's default.
    pub save_default_payment_method: Option<SaveDefaultPaymentMethod>,
}

impl CreateSubscription {
    /// A subscription billing `prices`.
    #[must_use]
    pub fn new(prices: Vec<SubscriptionPrice>) -> Self {
        Self {
            prices,
            name: None,
            trial_days: None,
            automatic_tax: None,
            collection_method: None,
            days_until_due: None,
            payment_behavior: None,
            metadata: Map::new(),
            billing_mode: None,
            trial_end_behavior: None,
            save_default_payment_method: None,
        }
    }

    /// Recorded under `name`.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// With a trial.
    #[must_use]
    pub fn trial_days(mut self, days: i64) -> Self {
        self.trial_days = Some(days);
        self
    }

    /// With Stripe Tax on or off.
    #[must_use]
    pub fn automatic_tax(mut self, enabled: bool) -> Self {
        self.automatic_tax = Some(enabled);
        self
    }

    /// Collected this way.
    #[must_use]
    pub fn collection_method(mut self, method: CollectionMethod) -> Self {
        self.collection_method = Some(method);
        self
    }

    /// Sent invoices due after `days`.
    #[must_use]
    pub fn days_until_due(mut self, days: i64) -> Self {
        self.days_until_due = Some(days);
        self
    }

    /// With a payment behaviour.
    #[must_use]
    pub fn payment_behavior(mut self, behavior: PaymentBehavior) -> Self {
        self.payment_behavior = Some(behavior);
        self
    }

    /// With a metadata entry.
    #[must_use]
    pub fn metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), Value::String(value.into()));
        self
    }

    /// In a billing mode.
    #[must_use]
    pub fn billing_mode(mut self, mode: BillingMode) -> Self {
        self.billing_mode = Some(mode);
        self
    }

    /// With a trial end behaviour.
    #[must_use]
    pub fn trial_end_behavior(mut self, behavior: MissingPaymentMethod) -> Self {
        self.trial_end_behavior = Some(behavior);
        self
    }

    /// Saving the payment method as the default.
    #[must_use]
    pub fn save_default_payment_method(mut self, save: SaveDefaultPaymentMethod) -> Self {
        self.save_default_payment_method = Some(save);
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        validate_trial(&self.prices, self.trial_days, self.trial_end_behavior)?;
        if self.days_until_due.is_some() && self.collection_method != Some(CollectionMethod::SendInvoice) {
            return Err(invalid(
                "Days until due apply only to the send_invoice collection method.",
            ));
        }
        Ok(())
    }

    pub(crate) fn to_params(
        &self,
        customer: &str,
        default_mode: Option<BillingMode>,
        default_trial_end: Option<MissingPaymentMethod>,
    ) -> Map<String, Value> {
        let mode = self.billing_mode.or(default_mode);
        let trial_end = self.trial_days.and(self.trial_end_behavior.or(default_trial_end));
        object(json!({
            "customer": customer,
            "items": self.prices.iter().map(SubscriptionPrice::to_params).collect::<Vec<_>>(),
            "trial_period_days": self.trial_days,
            "automatic_tax": self.automatic_tax.map(|enabled| json!({"enabled": enabled})),
            "collection_method": self.collection_method.map(CollectionMethod::as_str),
            "days_until_due": self.days_until_due,
            "payment_behavior": self.payment_behavior.map(PaymentBehavior::as_str),
            "metadata": metadata(&self.metadata),
            "billing_mode": mode.map(|mode| json!({"type": mode.as_str()})),
            "trial_settings": trial_settings(trial_end),
            "payment_settings": self.save_default_payment_method.map(|save| json!({"save_default_payment_method": save.as_str()})),
        }))
    }
}

/// A subscription Checkout (`subscriptions().checkout()`).
#[derive(Debug, Clone, PartialEq)]
pub struct CheckoutSubscription {
    /// The prices it bills.
    pub prices: Vec<SubscriptionPrice>,
    /// Where Stripe sends the customer after paying.
    pub success_url: String,
    /// Where Stripe sends the customer who backs out.
    pub cancel_url: Option<String>,
    /// Trial days.
    pub trial_days: Option<i64>,
    /// Stripe Tax.
    pub automatic_tax: Option<bool>,
    /// The subscription's string metadata.
    pub metadata: Map<String, Value>,
    /// Your reference.
    pub client_reference_id: Option<String>,
    /// The billing mode (else the configured one).
    pub billing_mode: Option<BillingMode>,
    /// What a trial ending without a payment method does.
    pub trial_end_behavior: Option<MissingPaymentMethod>,
    /// Whether Checkout collects a payment method.
    pub payment_method_collection: Option<PaymentMethodCollection>,
}

impl CheckoutSubscription {
    /// A Checkout billing `prices`, returning to `success_url`.
    #[must_use]
    pub fn new(prices: Vec<SubscriptionPrice>, success_url: impl Into<String>) -> Self {
        Self {
            prices,
            success_url: success_url.into(),
            cancel_url: None,
            trial_days: None,
            automatic_tax: None,
            metadata: Map::new(),
            client_reference_id: None,
            billing_mode: None,
            trial_end_behavior: None,
            payment_method_collection: None,
        }
    }

    /// With a cancel URL.
    #[must_use]
    pub fn cancel_url(mut self, url: impl Into<String>) -> Self {
        self.cancel_url = Some(url.into());
        self
    }

    /// With a trial.
    #[must_use]
    pub fn trial_days(mut self, days: i64) -> Self {
        self.trial_days = Some(days);
        self
    }

    /// With Stripe Tax on or off.
    #[must_use]
    pub fn automatic_tax(mut self, enabled: bool) -> Self {
        self.automatic_tax = Some(enabled);
        self
    }

    /// With a metadata entry.
    #[must_use]
    pub fn metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), Value::String(value.into()));
        self
    }

    /// With your reference.
    #[must_use]
    pub fn client_reference_id(mut self, id: impl Into<String>) -> Self {
        self.client_reference_id = Some(id.into());
        self
    }

    /// In a billing mode.
    #[must_use]
    pub fn billing_mode(mut self, mode: BillingMode) -> Self {
        self.billing_mode = Some(mode);
        self
    }

    /// With a trial end behaviour.
    #[must_use]
    pub fn trial_end_behavior(mut self, behavior: MissingPaymentMethod) -> Self {
        self.trial_end_behavior = Some(behavior);
        self
    }

    /// Collecting a payment method always or only when needed.
    #[must_use]
    pub fn payment_method_collection(mut self, collection: PaymentMethodCollection) -> Self {
        self.payment_method_collection = Some(collection);
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        validate_trial(&self.prices, self.trial_days, self.trial_end_behavior)
    }

    pub(crate) fn to_params(
        &self,
        customer: &str,
        default_mode: Option<BillingMode>,
        default_trial_end: Option<MissingPaymentMethod>,
    ) -> Map<String, Value> {
        let mode = self.billing_mode.or(default_mode);
        let trial_end = self.trial_days.and(self.trial_end_behavior.or(default_trial_end));
        let mut subscription_data = Map::new();
        for (key, value) in [
            ("trial_period_days", json!(self.trial_days)),
            ("metadata", metadata(&self.metadata)),
            (
                "billing_mode",
                mode.map_or(Value::Null, |mode| json!({"type": mode.as_str()})),
            ),
            ("trial_settings", trial_settings(trial_end)),
        ] {
            if !value.is_null() {
                subscription_data.insert(key.to_owned(), value);
            }
        }
        object(json!({
            "mode": "subscription",
            "customer": customer,
            "line_items": self.prices.iter().map(|price| json!({"price": price.price, "quantity": price.quantity})).collect::<Vec<_>>(),
            "success_url": self.success_url,
            "cancel_url": self.cancel_url,
            "client_reference_id": self.client_reference_id,
            "automatic_tax": self.automatic_tax.map(|enabled| json!({"enabled": enabled})),
            "customer_update": (self.automatic_tax == Some(true)).then(|| json!({"address": "auto"})),
            "payment_method_collection": self.payment_method_collection.map(PaymentMethodCollection::as_str),
            "subscription_data": if subscription_data.is_empty() { Value::Null } else { Value::Object(subscription_data) },
        }))
    }
}

/// One change to a subscription's items.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemChange {
    /// The Stripe item changed (none for an added item).
    pub item: Option<String>,
    /// The new price.
    pub price: Option<String>,
    /// The new quantity.
    pub quantity: Option<i64>,
    /// Whether the item is removed.
    pub deleted: bool,
    /// Whether a removed metered item's usage is cleared.
    pub clear_usage: bool,
}

impl ItemChange {
    /// Sets an item's quantity.
    ///
    /// # Errors
    ///
    /// An item without a Stripe id.
    pub fn quantity(item: impl Into<ItemRef>, quantity: i64) -> Result<Self> {
        Ok(Self::of(
            Some(item.into().stripe_id()?),
            None,
            Some(quantity),
            false,
            false,
        ))
    }

    /// Swaps an item to another price.
    ///
    /// # Errors
    ///
    /// An item without a Stripe id.
    pub fn swap(item: impl Into<ItemRef>, price: impl Into<String>, quantity: Option<i64>) -> Result<Self> {
        Ok(Self::of(
            Some(item.into().stripe_id()?),
            Some(price.into()),
            quantity,
            false,
            false,
        ))
    }

    /// Adds a price.
    #[must_use]
    pub fn add(price: impl Into<String>, quantity: Option<i64>) -> Self {
        Self::of(None, Some(price.into()), quantity, false, false)
    }

    /// Removes an item.
    ///
    /// # Errors
    ///
    /// An item without a Stripe id.
    pub fn remove(item: impl Into<ItemRef>, clear_usage: bool) -> Result<Self> {
        Ok(Self::of(Some(item.into().stripe_id()?), None, None, true, clear_usage))
    }

    const fn of(
        item: Option<String>,
        price: Option<String>,
        quantity: Option<i64>,
        deleted: bool,
        clear_usage: bool,
    ) -> Self {
        Self {
            item,
            price,
            quantity,
            deleted,
            clear_usage,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.quantity.is_some_and(|quantity| quantity < 0) {
            return Err(invalid("A quantity cannot be negative."));
        }
        if self.price.as_ref().is_some_and(|price| blank(price)) {
            return Err(invalid("A subscription price needs a Stripe price id."));
        }
        Ok(())
    }

    fn to_params(&self) -> Value {
        json!({
            "id": self.item,
            "price": self.price,
            "quantity": self.quantity,
            "deleted": self.deleted.then_some(true),
            "clear_usage": self.clear_usage.then_some(true),
        })
    }
}

/// A change to a subscription (`subscriptions().change()`, `preview()`).
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionChange {
    /// The item changes.
    pub items: Vec<ItemChange>,
    /// How the change prorates.
    pub proration: ProrationBehavior,
    /// The moment the proration is computed for.
    pub proration_date: Option<Timestamp>,
    /// How a payment that needs action is handled.
    pub payment_behavior: Option<PaymentBehavior>,
}

impl SubscriptionChange {
    /// A change of `items`, prorated.
    #[must_use]
    pub fn new(items: Vec<ItemChange>) -> Self {
        Self {
            items,
            proration: ProrationBehavior::default(),
            proration_date: None,
            payment_behavior: None,
        }
    }

    /// Prorated this way.
    #[must_use]
    pub fn proration(mut self, proration: ProrationBehavior) -> Self {
        self.proration = proration;
        self
    }

    /// Prorated as of `at`.
    #[must_use]
    pub fn proration_date(mut self, at: Timestamp) -> Self {
        self.proration_date = Some(at);
        self
    }

    /// With a payment behaviour.
    #[must_use]
    pub fn payment_behavior(mut self, behavior: PaymentBehavior) -> Self {
        self.payment_behavior = Some(behavior);
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.items.is_empty() {
            return Err(invalid("A subscription change needs at least one item change."));
        }
        self.items.iter().try_for_each(ItemChange::validate)
    }

    pub(crate) fn to_params(&self) -> Map<String, Value> {
        object(json!({
            "items": self.items.iter().map(ItemChange::to_params).collect::<Vec<_>>(),
            "proration_behavior": self.proration.as_str(),
            "proration_date": self.proration_date.map(laravel::time::Timestamp::as_second),
            "payment_behavior": self.payment_behavior.map(PaymentBehavior::as_str),
        }))
    }

    pub(crate) fn to_preview_params(&self) -> Value {
        json!({
            "items": self.items.iter().map(ItemChange::to_params).collect::<Vec<_>>(),
            "proration_behavior": self.proration.as_str(),
            "proration_date": self.proration_date.map(laravel::time::Timestamp::as_second),
        })
    }
}

/// A billing meter to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeterData {
    /// The event name usage is reported under.
    pub event_name: String,
    /// The display name.
    pub display_name: String,
    /// How it aggregates.
    pub aggregation: MeterAggregation,
    /// The payload key carrying the customer.
    pub customer_payload_key: String,
    /// The payload key carrying the value.
    pub value_payload_key: String,
}

impl MeterData {
    /// A summing meter.
    #[must_use]
    pub fn new(event_name: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            event_name: event_name.into(),
            display_name: display_name.into(),
            aggregation: MeterAggregation::Sum,
            customer_payload_key: "stripe_customer_id".to_owned(),
            value_payload_key: "value".to_owned(),
        }
    }

    /// Aggregating this way.
    #[must_use]
    pub fn aggregation(mut self, aggregation: MeterAggregation) -> Self {
        self.aggregation = aggregation;
        self
    }

    /// With other payload keys.
    #[must_use]
    pub fn payload_keys(mut self, customer: impl Into<String>, value: impl Into<String>) -> Self {
        self.customer_payload_key = customer.into();
        self.value_payload_key = value.into();
        self
    }

    pub(crate) fn to_params(&self) -> Result<Map<String, Value>> {
        if blank(&self.event_name) || self.event_name.len() > 100 {
            return Err(invalid("A meter event name must be 1 to 100 characters long."));
        }
        if blank(&self.display_name) || self.display_name.len() > 250 {
            return Err(invalid("A meter display name must be 1 to 250 characters long."));
        }
        Ok(object(json!({
            "display_name": self.display_name,
            "event_name": self.event_name,
            "default_aggregation": {"formula": self.aggregation.as_str()},
            "customer_mapping": {"type": "by_id", "event_payload_key": self.customer_payload_key},
            "value_settings": if self.aggregation == MeterAggregation::Count {
                Value::Null
            } else {
                json!({"event_payload_key": self.value_payload_key})
            },
        })))
    }
}

/// A usage value: an integer, a float or a decimal string.
#[derive(Debug, Clone, PartialEq)]
pub enum MeterValue {
    /// An integer.
    Int(i64),
    /// A float (formatted to twelve decimals, trailing zeros dropped).
    Float(f64),
    /// A decimal string (`-?\d+(\.\d+)?`).
    Text(String),
}

impl From<i64> for MeterValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for MeterValue {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for MeterValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<&str> for MeterValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for MeterValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl MeterValue {
    /// The decimal string Stripe is sent (`MeterEventData::decimal()`).
    ///
    /// # Errors
    ///
    /// A float that isn't finite, or text that isn't a decimal number.
    pub fn decimal(&self) -> Result<String> {
        let value = match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => {
                if !value.is_finite() {
                    return Err(invalid("A meter event value must be a finite number."));
                }
                let text = format!("{value:.12}");
                text.trim_end_matches('0').trim_end_matches('.').to_owned()
            }
            Self::Text(value) => value.clone(),
        };
        if !is_decimal(&value) {
            return Err(invalid("A meter event value must be a number."));
        }
        Ok(if value == "-0" { "0".to_owned() } else { value })
    }
}

/// `/^-?\d+(\.\d+)?$/` (PCRE's `$` also takes one trailing newline).
fn is_decimal(value: &str) -> bool {
    let value = value.strip_suffix('\n').unwrap_or(value);
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    all_digits(whole) && fraction.is_none_or(all_digits)
}

/// A usage event to report.
#[derive(Clone, PartialEq)]
pub struct MeterEventData {
    /// The meter's event name.
    pub event_name: String,
    /// The Stripe customer.
    pub customer: String,
    /// The value, as a decimal string.
    pub value: String,
    /// When the usage happened (Stripe's receipt time when none).
    pub timestamp: Option<Timestamp>,
    /// The event's identifier (also its idempotency key).
    pub identifier: String,
    /// The payload key carrying the customer.
    pub customer_payload_key: String,
    /// The payload key carrying the value.
    pub value_payload_key: String,
}

impl fmt::Debug for MeterEventData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MeterEventData")
            .field("event_name", &self.event_name)
            .field("customer", &self.customer)
            .field("value", &self.value)
            .field("timestamp", &self.timestamp)
            .field("identifier", &self.identifier)
            .finish_non_exhaustive()
    }
}

impl serde::Serialize for MeterEventData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        Wire {
            event_name: self.event_name.clone(),
            customer: self.customer.clone(),
            value: self.value.clone(),
            timestamp: self.timestamp.map(laravel::time::Timestamp::as_second),
            identifier: self.identifier.clone(),
            customer_payload_key: self.customer_payload_key.clone(),
            value_payload_key: self.value_payload_key.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for MeterEventData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        Ok(Self {
            event_name: wire.event_name,
            customer: wire.customer,
            value: wire.value,
            timestamp: wire.timestamp.and_then(crate::time::from_epoch),
            identifier: wire.identifier,
            customer_payload_key: wire.customer_payload_key,
            value_payload_key: wire.value_payload_key,
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Wire {
    event_name: String,
    customer: String,
    value: String,
    timestamp: Option<i64>,
    identifier: String,
    customer_payload_key: String,
    value_payload_key: String,
}

impl MeterEventData {
    /// An event for `customer` (a Stripe `cus_…`). A missing identifier is a fresh UUID.
    ///
    /// # Errors
    ///
    /// A blank event name or customer, a bad identifier, or a value that isn't a number.
    pub fn new(
        event_name: impl Into<String>,
        customer: impl Into<String>,
        value: impl Into<MeterValue>,
        timestamp: Option<Timestamp>,
        identifier: Option<String>,
    ) -> Result<Self> {
        let event_name = event_name.into();
        let customer = customer.into();
        if blank(&event_name) || blank(&customer) {
            return Err(invalid("A meter event needs an event name and a Stripe customer."));
        }
        let identifier = identifier.unwrap_or_else(|| laravel::str::uuid().to_string());
        if blank(&identifier) || identifier.len() > 100 {
            return Err(invalid("A meter event identifier must be 1 to 100 characters long."));
        }
        Ok(Self {
            event_name,
            customer,
            value: value.into().decimal()?,
            timestamp,
            identifier,
            customer_payload_key: "stripe_customer_id".to_owned(),
            value_payload_key: "value".to_owned(),
        })
    }

    pub(crate) fn to_params(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert(self.customer_payload_key.clone(), Value::String(self.customer.clone()));
        payload.insert(self.value_payload_key.clone(), Value::String(self.value.clone()));
        object(json!({
            "event_name": self.event_name,
            "payload": payload,
            "identifier": self.identifier,
            "timestamp": self.timestamp.map(laravel::time::Timestamp::as_second),
        }))
    }
}

/// What `subscriptions().start()` started: the recorded subscription and, when the first
/// invoice needs paying, how to collect it. Its `Debug` never shows the client secret.
#[derive(Clone)]
pub struct StartedSubscription {
    /// The recorded subscription.
    pub subscription: Subscription,
    /// The first invoice.
    pub invoice_id: Option<String>,
    /// Where the customer pays it.
    pub hosted_invoice_url: Option<String>,
    /// The Payment Element's client secret.
    pub client_secret: Option<String>,
}

impl fmt::Debug for StartedSubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartedSubscription")
            .field("subscription", &self.subscription)
            .field("invoice_id", &self.invoice_id)
            .field("hosted_invoice_url", &self.hosted_invoice_url)
            .field("client_secret", &self.client_secret.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

impl StartedSubscription {
    /// Whether the customer still has to pay the first invoice.
    #[must_use]
    pub fn requires_payment(&self) -> bool {
        self.hosted_invoice_url.is_some() || self.client_secret.is_some()
    }
}

/// When a scheduled cancellation takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelTime {
    /// A future moment.
    At(Timestamp),
    /// A named moment (`min_period_end`, `max_period_end`).
    Named(CancelAt),
}

impl From<Timestamp> for CancelTime {
    fn from(at: Timestamp) -> Self {
        Self::At(at)
    }
}

impl From<CancelAt> for CancelTime {
    fn from(at: CancelAt) -> Self {
        Self::Named(at)
    }
}
