//! The PHP twin's contract fixtures: the SQLite schema of the seven tables, the Stripe-Signature
//! verdicts, every Stripe billing request as it goes over the wire, the Stripe and Google webhook
//! results as audit snapshots, the store money conversions and the meter event values.

mod common;

use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use purchases_for_rust_laravel::data::{
    AddressData, CheckoutSubscription, CreateSubscription, CustomerData, ItemChange, MeterData, MeterValue,
    SubscriptionChange, SubscriptionPrice, TaxIdData,
};
use purchases_for_rust_laravel::providers::apple::{NotificationType, TransactionInfo};
use purchases_for_rust_laravel::providers::stripe::{
    BillingMode, CancelAt, CollectionMethod, MeterAggregation, MissingPaymentMethod, PaymentBehavior,
    PaymentMethodCollection, ProrationBehavior, SaveDefaultPaymentMethod,
};
use purchases_for_rust_laravel::providers::{apple, google, stripe};
use purchases_for_rust_laravel::testing::PayloadFactory;
use purchases_for_rust_laravel::{BillingCustomer, NotificationOrigin, ProviderRequest, purchases};
use serde_json::{Value, json};

fn golden(name: &str) -> Value {
    testing_for_rust_laravel::goldens::json(common::DIR, &format!("contract/{name}"))
}

/// The JSON text in the key order it was built in: the goldens are compared byte for byte.
fn text(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap_or_default()
}

/// What a call returned, or the message of what it threw (the PHP `purchasesOutcome`).
fn outcome<T, E: std::fmt::Display>(result: Result<T, E>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => json!({ "ok": ok(value) }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

/// An error outcome cut to its first sentence: money's messages then name the Rust API where the
/// PHP twin's name `Currencies::register()` (money `a544a63`); the error itself must still match.
fn first_sentence(outcome: Value) -> Value {
    match outcome["error"].as_str() {
        Some(message) => json!({ "error": message.split_inclusive(". ").next().unwrap_or(message).trim_end() }),
        None => outcome,
    }
}

fn money(value: Option<Money>) -> Value {
    value.map_or(Value::Null, |money| money.to_json())
}

// The PHP golden is the integer-keyed contract (PHP skips it on other key types).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        common::DIR,
        "contract/schema.sqlite.json",
        &[
            "purchases",
            "purchase_items",
            "subscriptions",
            "subscription_items",
            "purchase_refunds",
            "purchase_notifications",
            "billing_customers",
        ],
    )
    .await
}

#[test]
fn the_stripe_signature_verdicts_match_the_php_twin() {
    let fixture = golden("stripe-signatures.json");
    let now = fixture["now"].as_i64().unwrap_or_default();
    let secret = fixture["secret"].as_str().unwrap_or_default();
    let payload = fixture["payload"].as_str().unwrap_or_default();
    let tolerance = fixture["tolerance"].as_i64().unwrap_or_default();
    let vectors = fixture["vectors"].as_array().cloned().unwrap_or_default();
    assert_eq!(vectors.len(), 17);
    for vector in vectors {
        let header = vector["header"].as_str().unwrap_or_default();
        let verdict = outcome(
            stripe::signature::verify(payload.as_bytes(), header, secret, tolerance, now),
            |()| json!("verified"),
        );
        assert_eq!(verdict, vector["verdict"], "{}", vector["name"]);
    }
}

#[test]
fn the_meter_values_match_the_php_twin() {
    let fixture = golden("meter-values.json");
    let vectors = fixture.as_array().cloned().unwrap_or_default();
    assert_eq!(vectors.len(), 20);
    for vector in vectors {
        let value = match &vector["input"] {
            Value::Number(number) if number.is_i64() => MeterValue::Int(number.as_i64().unwrap_or_default()),
            Value::String(text) => MeterValue::Text(text.clone()),
            Value::Object(float) => match &float["float"] {
                Value::String(special) if special == "NAN" => MeterValue::Float(f64::NAN),
                Value::String(_) => MeterValue::Float(f64::INFINITY),
                number => MeterValue::Float(number.as_f64().unwrap_or_default()),
            },
            other => panic!("unexpected input {other}"),
        };
        let event = purchases_for_rust_laravel::data::MeterEventData::new(
            "storage",
            "cus_1",
            value,
            None,
            Some("id-1".to_owned()),
        );
        assert_eq!(
            outcome(event, |event| json!(event.value)),
            vector["value"],
            "{}",
            vector["input"]
        );
    }
}

#[test]
fn the_money_conversions_match_the_php_twin() {
    let fixture = golden("money.json");

    for case in fixture["stripe"].as_array().cloned().unwrap_or_default() {
        let amount = match &case["amount"] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let currency = case["currency"].as_str().unwrap_or_default();
        let actual = outcome(stripe::to_money(&amount, currency), |money| money.to_json());
        assert_eq!(
            text(&first_sentence(actual)),
            text(&first_sentence(case["money"].clone())),
            "stripe {amount} {currency}"
        );
    }

    for case in fixture["apple"].as_array().cloned().unwrap_or_default() {
        let mut raw = case["transaction"].as_object().cloned().unwrap_or_default();
        raw.insert("environment".to_owned(), json!("Production"));
        let transaction = TransactionInfo::from_raw(raw);
        let kind =
            NotificationType::parse(case["type"].as_str().unwrap_or_default()).unwrap_or(NotificationType::Unknown);
        let actual = money(apple::notification_price(&transaction, kind));
        assert_eq!(text(&actual), text(&case["money"]), "apple {}", case["transaction"]);
    }

    for case in fixture["google"].as_array().cloned().unwrap_or_default() {
        let actual = money(google::money::from_money(&case["value"]));
        assert_eq!(text(&actual), text(&case["money"]), "google {}", case["value"]);
    }
}

#[laravel::test(app = common::create)]
async fn the_stripe_results_match_the_php_twin(app: Application) -> laravel::Result<()> {
    app.travel_to(Timestamp::from_second(1_763_200_800).unwrap_or_default());
    let provider = purchases().await?.provider("stripe").await?;
    let fixture = golden("stripe-results.json");
    let cases = fixture.as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 25);
    for case in cases {
        let name = case["name"].as_str().unwrap_or_default();
        let event = json!({
            "id": format!("evt_{}", name.replace(' ', "_")),
            "type": case["type"],
            "created": 1_763_200_000,
            "data": {"object": case["object"]},
        });
        let result = provider.result(&common::stripe_signed(&event, 1_763_200_800)).await?;
        assert_eq!(
            text(&result.snapshot(NotificationOrigin::Provider)),
            text(&case["snapshot"]),
            "{name}"
        );
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_google_results_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let provider = purchases().await?.provider("google").await?;
    let fixture = golden("google-results.json");
    let cases = fixture.as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 8);
    for case in cases {
        let mut envelope = PayloadFactory::google_envelope(&case["notification"]);
        envelope["message"]["messageId"] = json!("msg-1");
        let result = provider.result(&ProviderRequest::json(&envelope)).await?;
        assert_eq!(
            text(&result.snapshot(NotificationOrigin::Provider)),
            text(&case["snapshot"]),
            "{}",
            case["name"]
        );
    }
    Ok(())
}

/// A subscription item in the current API shape (the PHP `stripeBillingItem()`).
fn item(id: &str, price: &str, quantity: Option<i64>) -> Value {
    let mut item = json!({
        "id": id,
        "object": "subscription_item",
        "current_period_start": 1_761_955_200,
        "current_period_end": 1_764_547_200,
        "price": {
            "id": price,
            "object": "price",
            "nickname": null,
            "lookup_key": null,
            "product": format!("prod_{price}"),
            "currency": "eur",
            "unit_amount": 1200,
            "recurring": {"interval": "month", "usage_type": if quantity.is_none() { "metered" } else { "licensed" }},
        },
    });
    if let Some(quantity) = quantity {
        item["quantity"] = json!(quantity);
    }
    item
}

/// The PHP `stripeBillingSubscription()`.
fn subscription() -> Value {
    json!({
        "id": "sub_1",
        "object": "subscription",
        "customer": "cus_1",
        "status": "active",
        "cancel_at_period_end": false,
        "cancel_at": null,
        "canceled_at": null,
        "trial_end": null,
        "metadata": [],
        "items": {
            "object": "list",
            "data": [item("si_seats", "price_seats", Some(10)), item("si_storage", "price_storage", None)],
            "has_more": false,
        },
    })
}

/// The canned Stripe answers (the PHP `purchasesContractStripeAnswer()`).
fn answer(request: &Request) -> Value {
    let url = request.url().to_string();
    let path = url
        .trim_start_matches("https://api.stripe.com")
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    let get = request.method() == laravel::http::Method::GET;
    if path.starts_with("/v1/subscription_items/") {
        json!({"id": "si_x", "object": "subscription_item", "subscription": "sub_1"})
    } else if path.starts_with("/v1/subscriptions") {
        subscription()
    } else if path.contains("/tax_ids/") {
        json!({"id": "txi_old", "object": "tax_id", "deleted": true})
    } else if path.ends_with("/tax_ids") {
        json!({"id": "txi_new", "object": "tax_id", "type": "eu_vat", "value": "DE123456789"})
    } else if path.starts_with("/v1/customers") {
        json!({
            "id": if path == "/v1/customers" { "cus_new" } else { "cus_1" },
            "object": "customer",
            "name": "Acme",
            "email": "billing@acme.test",
            "metadata": {"team": "7"},
            "tax_ids": {"object": "list", "data": [{"id": "txi_old", "type": "eu_vat", "value": "DE999999999"}]},
            "invoice_settings": {"default_payment_method": null},
        })
    } else if path == "/v1/checkout/sessions" {
        json!({"id": "cs_1", "object": "checkout.session", "url": "https://checkout.stripe.com/c/cs_1"})
    } else if path == "/v1/billing_portal/sessions" {
        json!({"id": "bps_1", "object": "billing_portal.session", "url": "https://billing.stripe.com/p/bps_1", "customer": "cus_1"})
    } else if path == "/v1/billing/meter_events" {
        json!({"object": "billing.meter_event", "event_name": "storage", "identifier": "id-1", "payload": [], "timestamp": 1_763_200_800})
    } else if path == "/v1/billing/meters" && get {
        json!({"object": "list", "data": [], "has_more": false})
    } else if path == "/v1/billing/meters" {
        json!({"id": "mtr_1", "object": "billing.meter", "event_name": "storage", "status": "active"})
    } else if path == "/v1/invoices/create_preview" {
        json!({"object": "invoice", "currency": "eur", "amount_due": 1200, "lines": {"data": []}})
    } else {
        json!({"object": "list", "data": [], "has_more": false})
    }
}

// One PHP scenario (`matches the stripe requests contract fixture`), kept whole to read side by side.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = common::create_billing)]
async fn the_stripe_requests_match_the_php_twin(app: Application) -> laravel::Result<()> {
    app.travel_to(at("2026-11-15T10:00:00Z"));
    let http = client::fake().with("*", |request: &Request| {
        client::response()
            .status(200)
            .header("Date", "Sun, 15 Nov 2026 10:00:00 GMT")
            .json(answer(request))
    });
    let fresh = common::owner(&common::user("Fresh").await?);
    let acme = common::user("Acme").await?;
    let owner = common::owner(&acme);
    BillingCustomer::create()
        .owner_type("User".to_owned())
        .owner_id(acme.id)
        .provider("stripe".to_owned())
        .provider_id("cus_1".to_owned())
        .await?;
    let stripe = purchases().await?.stripe().await?;
    let mut requests: Vec<Value> = Vec::new();
    let mut seen = 0;
    let mut collect = |name: &str, requests: &mut Vec<Value>| {
        let sent = http.sent();
        for request in &sent[seen..] {
            requests.push(json!({
                "call": name,
                "method": request.method().as_str(),
                "url": request.url().to_string(),
                "body": String::from_utf8_lossy(request.body()),
                "idempotency_key": request.header("idempotency-key"),
                "stripe_version": request.header("stripe-version"),
            }));
        }
        seen = sent.len();
    };

    let address = AddressData {
        line1: Some("Main St 1".to_owned()),
        city: Some("Bratislava".to_owned()),
        postal_code: Some("811 01".to_owned()),
        country: Some("sk".to_owned()),
        ..AddressData::default()
    };
    let customer = CustomerData::new()
        .name("Fresh & Co")
        .email("a+b@fresh.test")
        .address(address)
        .tax_ids(vec![TaxIdData::new("eu_vat", "SK 2020 1234 56")])
        .metadata("team", "7")
        .metadata("note", "x y/z")
        .preferred_locale("sk");
    stripe
        .customers()
        .sync(&fresh, customer, Some("key-customer-create"))
        .await?;
    collect("customers.sync create", &mut requests);
    let customer = CustomerData::new()
        .name("Acme")
        .tax_ids(vec![TaxIdData::new("eu_vat", "DE123456789")]);
    stripe
        .customers()
        .sync(&owner, customer, Some("key-customer-update"))
        .await?;
    collect("customers.sync update", &mut requests);
    stripe.customers().default_payment_method(&owner).await?;
    collect("customers.defaultPaymentMethod", &mut requests);

    let create = CreateSubscription::new(vec![
        SubscriptionPrice::licensed("price_seats", 10),
        SubscriptionPrice::metered("price_storage").metadata("kind", "metered"),
    ])
    .name("pro")
    .trial_days(14)
    .automatic_tax(true)
    .collection_method(CollectionMethod::SendInvoice)
    .days_until_due(30)
    .payment_behavior(PaymentBehavior::DefaultIncomplete)
    .metadata("plan", "pro")
    .billing_mode(BillingMode::Flexible)
    .trial_end_behavior(MissingPaymentMethod::Pause)
    .save_default_payment_method(SaveDefaultPaymentMethod::OnSubscription);
    stripe
        .subscriptions()
        .create(&owner, create, Some("key-create"))
        .await?;
    collect("subscriptions.create", &mut requests);
    let start = CreateSubscription::new(vec![SubscriptionPrice::licensed("price_seats", 1)]).automatic_tax(false);
    stripe.subscriptions().start(&owner, start, Some("key-start")).await?;
    collect("subscriptions.start", &mut requests);
    let checkout = CheckoutSubscription::new(
        vec![
            SubscriptionPrice::licensed("price_seats", 3),
            SubscriptionPrice::metered("price_storage"),
        ],
        "https://app.test/done?session={CHECKOUT_SESSION_ID}",
    )
    .cancel_url("https://app.test/cancel")
    .trial_days(7)
    .automatic_tax(true)
    .metadata("plan", "pro")
    .client_reference_id("ref 1")
    .trial_end_behavior(MissingPaymentMethod::Cancel)
    .payment_method_collection(PaymentMethodCollection::IfRequired);
    stripe
        .subscriptions()
        .checkout(&owner, checkout, Some("key-checkout"))
        .await?;
    collect("subscriptions.checkout", &mut requests);

    let subscriptions = stripe.subscriptions();
    subscriptions
        .update_quantity("si_seats", 12, ProrationBehavior::AlwaysInvoice, Some("key-quantity"))
        .await?;
    collect("subscriptions.updateQuantity", &mut requests);
    subscriptions
        .swap(
            "si_seats",
            "price_annual",
            Some(12),
            ProrationBehavior::CreateProrations,
            Some("key-swap"),
        )
        .await?;
    collect("subscriptions.swap", &mut requests);
    subscriptions
        .add_item("sub_1", "price_storage", None, ProrationBehavior::None, Some("key-add"))
        .await?;
    collect("subscriptions.addItem", &mut requests);
    subscriptions
        .remove_item(
            "si_storage",
            ProrationBehavior::CreateProrations,
            true,
            Some("key-remove"),
        )
        .await?;
    collect("subscriptions.removeItem", &mut requests);
    let change = SubscriptionChange::new(vec![
        ItemChange::quantity("si_seats", 0)?,
        ItemChange::add("price_extra", Some(2)),
        ItemChange::remove("si_storage", false)?,
    ])
    .proration(ProrationBehavior::CreateProrations)
    .proration_date(at("2026-11-16T00:00:00Z"))
    .payment_behavior(PaymentBehavior::PendingIfIncomplete);
    subscriptions
        .change(Some("sub_1".into()), change, Some("key-change"))
        .await?;
    collect("subscriptions.change", &mut requests);
    subscriptions.cancel("sub_1", true, true, Some("key-cancel")).await?;
    collect("subscriptions.cancel", &mut requests);
    subscriptions
        .cancel("sub_1", false, false, Some("key-cancel-plain"))
        .await?;
    collect("subscriptions.cancel plain", &mut requests);
    subscriptions
        .cancel_at_period_end("sub_1", Some("key-period-end"))
        .await?;
    collect("subscriptions.cancelAtPeriodEnd", &mut requests);
    subscriptions
        .cancel_at(
            "sub_1",
            at("2026-12-24T12:00:00Z"),
            Some(ProrationBehavior::None),
            Some("key-cancel-at"),
        )
        .await?;
    collect("subscriptions.cancelAt date", &mut requests);
    subscriptions
        .cancel_at("sub_1", CancelAt::MaxPeriodEnd, None, Some("key-cancel-at-helper"))
        .await?;
    collect("subscriptions.cancelAt helper", &mut requests);
    subscriptions.resume("sub_1", Some("key-resume")).await?;
    collect("subscriptions.resume", &mut requests);
    subscriptions.refresh("sub a/b?c").await?;
    collect("subscriptions.refresh", &mut requests);
    let preview = SubscriptionChange::new(vec![ItemChange::swap("si_seats", "price_annual", None)?])
        .proration_date(at("2026-11-16T00:00:00Z"));
    subscriptions.preview("sub_1", Some(&preview)).await?;
    collect("subscriptions.preview", &mut requests);
    subscriptions
        .swap(
            "si_x",
            "price_annual",
            None,
            ProrationBehavior::CreateProrations,
            Some("key-swap-unknown"),
        )
        .await?;
    collect("subscriptions.swap unknown item", &mut requests);

    let meters = stripe.meters();
    let meter = MeterData::new("storage", "Storage (GB)")
        .aggregation(MeterAggregation::Last)
        .payload_keys("stripe_customer_id", "gb");
    meters.create(meter, Some("key-meter")).await?;
    collect("meters.create", &mut requests);
    let meter = MeterData::new("api_calls", "API calls").aggregation(MeterAggregation::Count);
    meters.create(meter, Some("key-meter-count")).await?;
    collect("meters.create count", &mut requests);
    meters.find("storage").await?;
    collect("meters.find", &mut requests);
    meters
        .report(
            &owner,
            "storage",
            1.5,
            Some(at("2026-11-15T09:00:00Z")),
            Some("storage-7-2026-11-15".to_owned()),
        )
        .await?;
    collect("meters.report", &mut requests);
    meters
        .report("cus_9", "storage", "-0", None, Some("id-2".to_owned()))
        .await?;
    collect("meters.report id", &mut requests);

    stripe.invoices().list(&owner, 25, Some("in_9")).await?;
    collect("invoices.list", &mut requests);
    stripe.invoices().list(&owner, 10, None).await?;
    collect("invoices.list default", &mut requests);
    stripe.invoices().last_payment_failure(&owner).await?;
    collect("invoices.lastPaymentFailure", &mut requests);
    stripe
        .checkout()
        .setup(
            &owner,
            "https://app.test/ok",
            "https://app.test/back",
            None,
            Some("key-setup"),
        )
        .await?;
    collect("checkout.setup", &mut requests);
    stripe
        .portal(&owner, Some("https://app.test/billing"), None, Some("key-portal"))
        .await?;
    collect("portal", &mut requests);

    let fixture = golden("stripe-requests.json");
    let expected = fixture.as_array().cloned().unwrap_or_default();
    for (index, (actual, expected)) in requests.iter().zip(&expected).enumerate() {
        assert_eq!(text(actual), text(expected), "request {index}");
    }
    assert_eq!(requests.len(), expected.len());
    Ok(())
}
