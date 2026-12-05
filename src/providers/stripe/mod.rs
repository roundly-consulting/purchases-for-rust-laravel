//! The Stripe provider: verified webhooks into purchase, subscription and refund results, the
//! redirect callback, and (the only provider that can) outbound billing through
//! [`PurchasesApi::stripe`](crate::PurchasesApi::stripe).

pub(crate) mod amount;
pub(crate) mod api;
pub mod enums;
pub(crate) mod form;
pub mod objects;
pub(crate) mod results;
pub mod signature;

use laravel::http::Method;
use package_toolkit_for_rust_laravel::async_trait;
use serde_json::{Map, Value, json};

pub use self::amount::{SCALE_EXCEPTIONS, to_money};
pub use self::api::BillingResponse;
pub use self::enums::*;
pub use self::objects::*;

use self::amount::stripe_money;
use self::api::StripeClient;
use self::objects::{filled, id_of};
use self::results::{SubscriptionContext, from_object};
use super::{Provider, ProviderRequest, store};
use crate::config::PurchasesConfig;
use crate::data_set::DataSet;
use crate::enums::{ResultType, Signal, Status};
use crate::error::{PurchasesError, Result};
use crate::result::{ConnectivityResult, ProviderResult};

/// The Stripe API version the parsers are written against (`PURCHASES_STRIPE_API_VERSION`).
pub const API_VERSION: &str = "2026-05-27.dahlia";

/// Stripe's API root (`PURCHASES_STRIPE_BASE_URL`).
pub const DEFAULT_BASE_URL: &str = "https://api.stripe.com/v1";

/// The metadata key a setup Checkout is marked with: its payment method becomes the customer's
/// default ([`Signal::PaymentMethodCollected`]).
pub const SETUP_DEFAULT_PAYMENT_METHOD: &str = "purchases_default_payment_method";

/// What a redirect callback verified: a Checkout session or a payment intent.
#[derive(Debug, Clone, PartialEq)]
pub enum StripeCallback {
    /// The `session_id` the client sent.
    Session(CheckoutSession),
    /// The `payment_intent` the client sent.
    PaymentIntent(PaymentIntent),
}

/// The Stripe provider (`stripe`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Stripe;

impl Stripe {
    /// The provider.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Verifies the webhook signature against the raw body and decodes the event.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`]: no webhook secret, a bad signature, a stale or future
    /// timestamp, or a body that is not a JSON object.
    pub fn event(&self, request: &ProviderRequest) -> Result<StripeEvent> {
        let config = PurchasesConfig::current();
        let secret = config
            .stripe_webhook_secret()
            .ok_or_else(|| PurchasesError::verification("Stripe webhook secret is not configured."))?;
        signature::verify(
            request.content(),
            request.header_value("stripe-signature").unwrap_or(""),
            secret,
            config.stripe_tolerance.get(),
            laravel::now().timestamp().as_second(),
        )?;
        match serde_json::from_slice::<Value>(request.content()) {
            Ok(Value::Object(decoded)) => Ok(StripeEvent::from_raw(decoded)),
            _ => Err(PurchasesError::verification("Malformed Stripe webhook payload.")),
        }
    }

    /// Fetches a payment intent.
    ///
    /// # Errors
    ///
    /// No secret key, a malformed id, or Stripe refused or was unreachable.
    pub async fn payment_intent(&self, id: &str) -> Result<PaymentIntent> {
        Ok(PaymentIntent::from_raw(object(
            self.get(&["payment_intents", id]).await?,
        )))
    }

    /// Fetches a subscription.
    ///
    /// # Errors
    ///
    /// As [`payment_intent`](Self::payment_intent).
    pub async fn subscription(&self, id: &str) -> Result<SubscriptionObject> {
        Ok(SubscriptionObject::from_raw(object(
            self.get(&["subscriptions", id]).await?,
        )))
    }

    /// Fetches a Checkout session.
    ///
    /// # Errors
    ///
    /// As [`payment_intent`](Self::payment_intent).
    pub async fn session(&self, id: &str) -> Result<CheckoutSession> {
        Ok(CheckoutSession::from_raw(object(
            self.get(&["checkout", "sessions", id]).await?,
        )))
    }

    /// Fetches an invoice.
    ///
    /// # Errors
    ///
    /// As [`payment_intent`](Self::payment_intent).
    pub async fn invoice(&self, id: &str) -> Result<Invoice> {
        Ok(Invoice::from_raw(object(self.get(&["invoices", id]).await?)))
    }

    /// Verifies a redirect: the `session_id` the client sent, else its `payment_intent`. Both
    /// must be strings; an id Stripe rejects is refused. Nothing about the request is
    /// authenticated: call it from your own route.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for a missing, malformed or rejected id; a store error
    /// when Stripe can't be asked.
    pub async fn callback(&self, request: &ProviderRequest) -> Result<StripeCallback> {
        let session = callback_id(request, "session_id", "session id")?;
        let payment_intent = callback_id(request, "payment_intent", "payment intent id")?;
        if let Some(session) = session {
            let raw = self
                .look_up(&["checkout", "sessions", &session], "Stripe rejected the session id.")
                .await?;
            return Ok(StripeCallback::Session(CheckoutSession::from_raw(object(raw))));
        }
        if let Some(intent) = payment_intent {
            let raw = self
                .look_up(&["payment_intents", &intent], "Stripe rejected the payment intent id.")
                .await?;
            return Ok(StripeCallback::PaymentIntent(PaymentIntent::from_raw(object(raw))));
        }
        Err(PurchasesError::verification(
            "No Stripe session or payment intent id provided.",
        ))
    }

    fn client() -> Result<StripeClient> {
        StripeClient::from_config(&PurchasesConfig::current())
            .ok_or_else(|| PurchasesError::verification("Stripe secret key is not configured."))
    }

    async fn get(&self, segments: &[&str]) -> Result<Value> {
        let path = format!("/{}", store::segments("Malformed Stripe id.", segments)?);
        Ok(Self::client()?.get_json(&path, None).await?.0)
    }

    async fn look_up(&self, segments: &[&str], rejected: &str) -> Result<Value> {
        let path = format!("/{}", store::segments("Malformed Stripe id.", segments)?);
        let client = Self::client()?;
        let response = client.request(Method::GET, &path).ensure_successful().send().await;
        let response = store::look_up(response, rejected, None).map_err(|error| match error {
            PurchasesError::Store { status, message } => PurchasesError::Store {
                status,
                message: client.redact(&message),
            },
            other => other,
        })?;
        Ok(response.json::<Value>().unwrap_or(Value::Null))
    }

    async fn map(&self, event: &StripeEvent) -> Result<ProviderResult> {
        let mut data = DataSet::new(event.object.clone());
        let event_id = event.id.clone();
        let fallback = event.id.clone().unwrap_or_default();
        match event.kind.result_type() {
            ResultType::Unknown => {
                let mut result = ProviderResult::new("stripe", ResultType::Unknown, fallback, Status::Processing);
                result.raw.clone_from(&event.object);
                result.occurred_at = event.created;
                result.event_id = event_id;
                return Ok(result);
            }
            ResultType::Refund => return self.refund(event, &mut data).await,
            ResultType::Subscription => {
                let signal = (event.kind == EventType::SubscriptionTrialWillEnd).then_some(Signal::TrialWillEnd);
                return Ok(from_object(
                    &event.object,
                    event.created,
                    "stripe",
                    SubscriptionContext {
                        name: None,
                        fallback_id: Some(fallback),
                        event_id,
                        signal,
                    },
                ));
            }
            _ => {}
        }
        if event.kind == EventType::InvoicePaymentActionRequired {
            return Ok(action_required(event, &mut data));
        }
        let id = filled(data.value("id")).unwrap_or_else(|| fallback.clone());
        if is_subscription_billing(event.kind, &mut data) || self.pays_an_invoice(event.kind, &mut data, &id).await? {
            if let Some(subscription) = self.invoiced_subscription(event, &mut data).await? {
                return Ok(subscription);
            }
            let collected = collects_default_payment_method(event.kind, &mut data);
            let mut result = ProviderResult::new("stripe", ResultType::Notification, id, Status::Processing);
            result.raw.clone_from(&event.object);
            result.occurred_at = event.created;
            result.customer_id = if collected { customer_of(&mut data) } else { None };
            result.event_id = event_id;
            result.signal = collected.then_some(Signal::PaymentMethodCollected);
            return Ok(result);
        }
        let payment_intent = if event.kind == EventType::CheckoutSessionCompleted {
            filled(data.value("payment_intent"))
        } else {
            None
        };
        let key = payment_intent.unwrap_or_else(|| id.clone());
        let transaction = if event.kind == EventType::InvoicePaid {
            self.invoice_payment_intent(&mut data, &id)
                .await?
                .unwrap_or_else(|| key.clone())
        } else {
            key.clone()
        };
        let status = purchase_status(event.kind, &mut data);
        let mut result = ProviderResult::new("stripe", ResultType::Purchase, key, status);
        result.transaction_id = Some(transaction);
        result.price = stripe_money(&mut data, purchase_amount_key(event.kind), "currency");
        result.raw.clone_from(&event.object);
        result.occurred_at = event.created;
        result.customer_id = customer_of(&mut data);
        result.event_id = event_id;
        Ok(result)
    }

    /// A subscription invoice that was paid or failed moves its subscription: the subscription
    /// is fetched now and ordered at Stripe's answer time. Without a secret key the event stays
    /// informational.
    async fn invoiced_subscription(&self, event: &StripeEvent, data: &mut DataSet) -> Result<Option<ProviderResult>> {
        if event.kind != EventType::InvoicePaid && event.kind != EventType::InvoicePaymentFailed {
            return Ok(None);
        }
        let Some(subscription) = id_of(objects::coalesce(
            data,
            "parent.subscription_details.subscription",
            "subscription",
        )) else {
            return Ok(None);
        };
        let Some(client) = StripeClient::from_config(&PurchasesConfig::current()) else {
            return Ok(None);
        };
        let path = format!(
            "/{}",
            store::segments("Malformed Stripe id.", &["subscriptions", &subscription])?
        );
        let (fetched, header) = client.get_json(&path, None).await?;
        let Value::Object(fetched) = fetched else {
            return Ok(None);
        };
        let answered = header.as_deref().and_then(api::parse_http_date);
        Ok(Some(from_object(
            &fetched,
            answered.or(event.created),
            "stripe",
            SubscriptionContext {
                event_id: event.id.clone(),
                ..SubscriptionContext::default()
            },
        )))
    }

    /// Whether a payment intent pays an invoice: its `invoice` before API version 2025-03-31,
    /// else Stripe's Invoice Payments API (which needs the secret key).
    async fn pays_an_invoice(&self, kind: EventType, data: &mut DataSet, payment_intent: &str) -> Result<bool> {
        if kind != EventType::PaymentIntentSucceeded && kind != EventType::PaymentIntentFailed {
            return Ok(false);
        }
        if data.has_key("invoice") {
            return Ok(filled(data.value("invoice")).is_some());
        }
        let query = json!({"payment": {"type": "payment_intent", "payment_intent": payment_intent}, "limit": 1});
        let (body, _) = Self::client()?.get_json("/invoice_payments", query.as_object()).await?;
        Ok(match body.get("data") {
            Some(Value::Array(list)) => !list.is_empty(),
            Some(Value::Object(map)) => !map.is_empty(),
            _ => false,
        })
    }

    /// The payment intent that paid an invoice: its `payment_intent` before API version
    /// 2025-03-31, else the Invoice Payments API's (the default one wins).
    async fn invoice_payment_intent(&self, data: &mut DataSet, invoice: &str) -> Result<Option<String>> {
        if data.has_key("payment_intent") {
            return Ok(id_of(data.value("payment_intent")));
        }
        let query = json!({"invoice": invoice, "status": "paid"});
        let (body, _) = Self::client()?.get_json("/invoice_payments", query.as_object()).await?;
        let payments: Vec<Value> = match body.get("data") {
            Some(Value::Array(list)) => list.clone(),
            Some(Value::Object(map)) => map.values().cloned().collect(),
            _ => Vec::new(),
        };
        let mut found = None;
        for payment in payments {
            let Value::Object(payment) = payment else {
                continue;
            };
            let Some(intent) = filled(crate::data_set::get(&payment, "payment.payment_intent").cloned()) else {
                continue;
            };
            if payment.get("is_default") == Some(&Value::Bool(true)) {
                return Ok(Some(intent));
            }
            found.get_or_insert(intent);
        }
        Ok(found)
    }

    async fn refund(&self, event: &StripeEvent, data: &mut DataSet) -> Result<ProviderResult> {
        let chargeback = event.kind.is_chargeback();
        let payment_intent = filled(data.value("payment_intent"));
        let id = filled(data.value("id")).unwrap_or_else(|| event.id.clone().unwrap_or_default());
        let customer = if chargeback {
            self.dispute_customer(data).await?
        } else {
            customer_of(data)
        };
        if chargeback && let Some(dispute) = dispute(event, data, &id, payment_intent.as_ref(), customer.as_ref()) {
            return Ok(dispute);
        }
        let reason = objects::text(data.value("reason"));
        let status = if !chargeback && data.value("refunded") == Some(Value::Bool(false)) {
            Status::Completed
        } else {
            Status::Refunded
        };
        let provider_id = if chargeback {
            id
        } else {
            payment_intent.clone().unwrap_or(id)
        };
        let mut result = ProviderResult::new("stripe", ResultType::Refund, provider_id, status);
        result.transaction_id = payment_intent;
        result.price = stripe_money(data, if chargeback { "amount" } else { "amount_refunded" }, "currency");
        result.raw.clone_from(&event.object);
        result.refund_reason = reason;
        result.chargeback = chargeback;
        result.occurred_at = event.created;
        result.customer_id = customer;
        result.event_id.clone_from(&event.id);
        Ok(result)
    }

    /// The customer a dispute is about: its `customer`, an expanded charge's, else Stripe's
    /// answer for the charge (with a secret key). A failed lookup fails the delivery.
    async fn dispute_customer(&self, data: &mut DataSet) -> Result<Option<String>> {
        if let Some(customer) = customer_of(data) {
            return Ok(Some(customer));
        }
        let charge = data.value("charge");
        if let Some(Value::Object(charge)) = charge {
            return Ok(customer_of(&mut DataSet::new(charge)));
        }
        let Some(charge) = filled(charge) else {
            return Ok(None);
        };
        let Some(client) = StripeClient::from_config(&PurchasesConfig::current()) else {
            return Ok(None);
        };
        let path = format!("/{}", store::segments("Malformed Stripe id.", &["charges", &charge])?);
        let (body, _) = client.get_json(&path, None).await?;
        Ok(id_of(body.get("customer").cloned()))
    }
}

#[async_trait]
impl Provider for Stripe {
    fn id(&self) -> String {
        "stripe".to_owned()
    }

    async fn result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        let event = self.event(request)?;
        self.map(&event).await
    }

    /// Fetches the account balance with the secret key.
    async fn verify_connectivity(&self) -> Option<ConnectivityResult> {
        let outcome = match Self::client() {
            Ok(client) => client.get_json("/balance", None).await.map(|_| ()),
            Err(error) => Err(error),
        };
        Some(match outcome {
            Ok(()) => ConnectivityResult::ok("Stripe secret key is valid."),
            Err(error) => ConnectivityResult::failed(error.to_string()),
        })
    }

    fn supports_billing(&self) -> bool {
        true
    }

    fn is_configured(&self) -> bool {
        let config = PurchasesConfig::current();
        config.stripe_secret().is_some() && config.stripe_webhook_secret().is_some()
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// A redirect id the client sent: missing, null and `""` mean none; any other non-string is
/// refused (a skipped session id would verify the payment intent next to it instead).
fn callback_id(request: &ProviderRequest, key: &str, label: &str) -> Result<Option<String>> {
    match request.input(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) if id.is_empty() => Ok(None),
        Some(Value::String(id)) => Ok(Some(id.clone())),
        Some(_) => Err(PurchasesError::verification(format!("Malformed Stripe {label}."))),
    }
}

/// The customer an object names: its id, or an expanded customer's.
fn customer_of(data: &mut DataSet) -> Option<String> {
    id_of(data.value("customer"))
}

fn action_required(event: &StripeEvent, data: &mut DataSet) -> ProviderResult {
    let id = filled(data.value("id"));
    let subscription = id_of(objects::coalesce(
        data,
        "parent.subscription_details.subscription",
        "subscription",
    ));
    let mut result = ProviderResult::new(
        "stripe",
        ResultType::Notification,
        id.unwrap_or_else(|| event.id.clone().unwrap_or_default()),
        Status::Pending,
    );
    result.price = stripe_money(data, "amount_due", "currency");
    result.raw.clone_from(&event.object);
    result.occurred_at = event.created;
    result.customer_id = customer_of(data);
    result.event_id.clone_from(&event.id);
    result.signal = Some(Signal::PaymentActionRequired);
    result.subscription_id = subscription;
    result
}

/// Whether a purchase-shaped event is really subscription billing: a `subscription` or `setup`
/// Checkout, or an invoice a subscription generated.
fn is_subscription_billing(kind: EventType, data: &mut DataSet) -> bool {
    match kind {
        EventType::CheckoutSessionCompleted => {
            matches!(
                objects::text(data.value("mode")).as_deref(),
                Some("subscription" | "setup")
            )
        }
        EventType::InvoicePaid | EventType::InvoicePaymentFailed => {
            filled(data.value("parent.subscription_details.subscription")).is_some()
                || filled(data.value("subscription")).is_some()
                || objects::text(data.value("billing_reason")).is_some_and(|reason| reason.starts_with("subscription"))
        }
        _ => false,
    }
}

/// Whether a completed Checkout is a setup session `checkout().setup()` opened.
fn collects_default_payment_method(kind: EventType, data: &mut DataSet) -> bool {
    kind == EventType::CheckoutSessionCompleted
        && objects::text(data.value("mode")).as_deref() == Some("setup")
        && objects::text(data.value(&format!("metadata.{SETUP_DEFAULT_PAYMENT_METHOD}"))).as_deref() == Some("true")
}

const fn purchase_amount_key(kind: EventType) -> &'static str {
    match kind {
        EventType::CheckoutSessionCompleted => "amount_total",
        EventType::InvoicePaid => "amount_paid",
        EventType::InvoicePaymentFailed => "amount_due",
        _ => "amount",
    }
}

fn purchase_status(kind: EventType, data: &mut DataSet) -> Status {
    match kind {
        EventType::PaymentIntentFailed | EventType::InvoicePaymentFailed => Status::Failed,
        EventType::InvoicePaid => Status::Completed,
        EventType::CheckoutSessionCompleted => {
            if matches!(
                objects::text(data.value("payment_status")).as_deref(),
                Some("paid" | "no_payment_required")
            ) {
                Status::Completed
            } else {
                Status::Pending
            }
        }
        _ => objects::text(data.value("status"))
            .and_then(|status| PaymentIntentStatus::parse(&status))
            .map_or(Status::Processing, PaymentIntentStatus::status),
    }
}

/// A dispute is a chargeback only while the funds are gone: an inquiry or an update is
/// informational, a won dispute a reversed (completed) chargeback. `None`: record it as a
/// chargeback.
fn dispute(
    event: &StripeEvent,
    data: &mut DataSet,
    id: &str,
    payment_intent: Option<&String>,
    customer: Option<&String>,
) -> Option<ProviderResult> {
    let status = objects::text(data.value("status")).unwrap_or_default();
    let informational = event.kind == EventType::ChargeDisputeUpdated
        || status.starts_with("warning_")
        || (event.kind == EventType::ChargeDisputeClosed && status != "won" && status != "lost");
    if informational {
        let mut result = ProviderResult::new("stripe", ResultType::Notification, id, Status::Processing);
        result.transaction_id = payment_intent.cloned();
        result.raw.clone_from(&event.object);
        result.occurred_at = event.created;
        result.customer_id = customer.cloned();
        result.event_id.clone_from(&event.id);
        return Some(result);
    }
    if status == "won" {
        let reason = objects::text(data.value("reason"));
        let mut result = ProviderResult::new("stripe", ResultType::Refund, id, Status::Completed);
        result.transaction_id = payment_intent.cloned();
        result.price = stripe_money(data, "amount", "currency");
        result.raw.clone_from(&event.object);
        result.refund_reason = reason;
        result.chargeback = true;
        result.occurred_at = event.created;
        result.customer_id = customer.cloned();
        result.event_id.clone_from(&event.id);
        return Some(result);
    }
    None
}
