//! The Stripe provider with a secret key: lookups the webhook mapping makes, redirect callbacks,
//! direct fetches and connectivity.

mod common;

use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::providers::stripe::{Stripe, StripeCallback};
use purchases_for_rust_laravel::{Provider, ProviderRequest, ResultType, Status};
use serde_json::{Value, json};

fn signed(kind: &str, object: &Value, now: i64) -> ProviderRequest {
    common::stripe_signed(
        &json!({"id": format!("evt_{kind}"), "type": kind, "created": now, "data": {"object": object}}),
        now,
    )
}

fn frozen(app: &Application) -> i64 {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(Timestamp::from_second(now).unwrap_or_default());
    now
}

fn subscription() -> Value {
    json!({"id": "sub_1", "object": "subscription", "customer": "cus_1", "status": "past_due",
        "items": {"data": [{"id": "si_1", "quantity": 2, "current_period_start": 1_761_955_200, "current_period_end": 4_102_444_800_i64,
            "price": {"id": "price_1", "product": "prod_1", "unit_amount": 999, "currency": "usd"}}]}})
}

fn answers(request: &Request) -> Value {
    let url = request.url().to_string();
    if url.contains("/v1/subscriptions/") {
        subscription()
    } else if url.contains("/v1/invoice_payments") && url.contains("invoice=") {
        json!({"data": [
            {"payment": {"type": "payment_intent", "payment_intent": "pi_other"}, "is_default": false},
            {"payment": {"type": "payment_intent", "payment_intent": "pi_default"}, "is_default": true},
        ]})
    } else if url.contains("/v1/invoice_payments") {
        json!({"data": [{"invoice": "in_1"}]})
    } else if url.contains("/v1/charges/") {
        json!({"id": "ch_1", "customer": "cus_7"})
    } else if url.contains("/v1/checkout/sessions/") {
        json!({"id": "cs_1", "mode": "payment", "payment_status": "paid", "amount_total": 500, "currency": "eur"})
    } else if url.contains("/v1/payment_intents/") {
        json!({"id": "pi_1", "amount": 500, "currency": "eur", "status": "succeeded"})
    } else if url.contains("/v1/invoices/") {
        json!({"id": "in_1", "status": "paid", "amount_paid": 500, "currency": "eur"})
    } else {
        json!({"object": "balance"})
    }
}

#[laravel::test(app = common::create_billing)]
async fn a_paid_subscription_invoice_reads_the_subscription_now(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let http = client::fake().with("api.stripe.com/*", |request: &Request| {
        client::response()
            .header("Date", "Sun, 15 Nov 2026 10:00:00 GMT")
            .json(answers(request))
    });
    let invoice = json!({"id": "in_3", "amount_paid": 2500, "currency": "eur", "parent": {"subscription_details": {"subscription": "sub_1"}}});
    let result = Stripe::new().result(&signed("invoice.paid", &invoice, now)).await?;
    assert_eq!(result.kind, ResultType::Subscription);
    assert_eq!(result.provider_id, "sub_1");
    assert_eq!(result.status, Status::InGrace);
    assert_eq!(result.occurred_at.map(Timestamp::as_second), Some(1_794_736_800));
    http.assert_sent(|request| request.url().to_string().ends_with("/v1/subscriptions/sub_1"));
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn payment_intents_and_invoices_ask_the_invoice_payments_api(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let _http = client::fake().with("api.stripe.com/*", |request: &Request| answers(request));
    // A payment intent that pays an invoice is the invoice's business.
    let intent = json!({"id": "pi_2", "amount": 1999, "currency": "usd", "status": "succeeded"});
    let result = Stripe::new()
        .result(&signed("payment_intent.succeeded", &intent, now))
        .await?;
    assert_eq!(result.kind, ResultType::Notification);
    // A one-off invoice is a purchase under its default payment intent.
    let invoice =
        json!({"id": "in_2", "amount_paid": 2500, "currency": "eur", "customer": "cus_1", "billing_reason": "manual"});
    let result = Stripe::new().result(&signed("invoice.paid", &invoice, now)).await?;
    assert_eq!(result.kind, ResultType::Purchase);
    assert_eq!(result.transaction_id.as_deref(), Some("pi_default"));
    // A dispute without a customer asks for its charge's.
    let dispute = json!({"id": "dp_1", "payment_intent": "pi_1", "amount": 1999, "currency": "usd", "status": "needs_response", "charge": "ch_1"});
    let result = Stripe::new()
        .result(&signed("charge.dispute.created", &dispute, now))
        .await?;
    assert_eq!(result.customer_id.as_deref(), Some("cus_7"));
    assert!(result.chargeback);
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn redirects_and_direct_fetches_read_stripe(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("api.stripe.com/*", |request: &Request| answers(request));
    let stripe = Stripe::new();
    let session = stripe
        .callback(&ProviderRequest::new().query_string("session_id=cs_1"))
        .await?;
    assert!(matches!(session, StripeCallback::Session(_)));
    let intent = stripe
        .callback(&ProviderRequest::new().query_string("payment_intent=pi_1"))
        .await?;
    assert!(matches!(intent, StripeCallback::PaymentIntent(_)));
    let error = stripe.callback(&ProviderRequest::new()).await.expect_err("no id");
    assert_eq!(error.to_string(), "No Stripe session or payment intent id provided.");
    assert_eq!(stripe.payment_intent("pi_1").await?.id.as_deref(), Some("pi_1"));
    assert_eq!(stripe.subscription("sub_1").await?.id.as_deref(), Some("sub_1"));
    assert_eq!(stripe.session("cs_1").await?.id.as_deref(), Some("cs_1"));
    assert_eq!(stripe.invoice("in_1").await?.id.as_deref(), Some("in_1"));
    assert!(stripe.payment_intent("..").await.is_err());
    assert!(stripe.verify_connectivity().await.expect("a check").ok);
    assert!(stripe.is_configured() && stripe.supports_billing());

    let _http = client::fake().with("api.stripe.com/*", 404);
    let error = stripe
        .callback(&ProviderRequest::new().query_string("session_id=cs_x"))
        .await
        .expect_err("rejected");
    assert_eq!(error.to_string(), "Stripe rejected the session id.");
    assert!(!stripe.verify_connectivity().await.expect("a check").ok);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_secret_lookups_are_skipped_or_refused(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let http = client::fake();
    let invoice = json!({"id": "in_3", "amount_paid": 2500, "currency": "eur", "subscription": "sub_1"});
    let result = Stripe::new().result(&signed("invoice.paid", &invoice, now)).await?;
    assert_eq!(result.kind, ResultType::Notification);
    let error = Stripe::new().payment_intent("pi_1").await.expect_err("no key");
    assert_eq!(error.to_string(), "Stripe secret key is not configured.");
    http.assert_nothing_sent();
    assert!(!Stripe::new().is_configured());
    Ok(())
}
