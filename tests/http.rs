//! The webhook route: `POST {prefix}/webhooks/{provider}` and its status codes.

mod common;

use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::{Purchase, PurchaseNotification};
use serde_json::json;

fn signed(now: i64, event_id: &str) -> (String, String) {
    let body = json!({
        "id": event_id,
        "type": "payment_intent.succeeded",
        "created": now,
        "data": {"object": {"id": "pi_1", "amount": 1999, "currency": "usd", "status": "succeeded", "invoice": null}},
    })
    .to_string();
    let signature = crypto_for_rust_laravel::hash::Hmac::new(crypto_for_rust_laravel::hash::HashAlgorithm::Sha256)
        .sign_hex(format!("{now}.{body}"), "whsec_test")
        .unwrap_or_default();
    (body, format!("t={now},v1={signature}"))
}

fn create_routed_deduplicating() -> Application {
    common::configure_with(&[
        ("PURCHASES_ROUTES_ENABLED", "true"),
        ("PURCHASES_AUDIT_DEDUPLICATE", "true"),
    ])
    .create()
}

#[laravel::test(app = common::create_routed)]
async fn a_signed_webhook_is_recorded(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(Timestamp::from_second(now).unwrap_or_default());
    let (body, header) = signed(now, "evt_1");
    app.post("/purchases/webhooks/stripe")
        .header("Stripe-Signature", header)
        .header("Content-Type", "application/json")
        .body(body)
        .await
        .assert_no_content();
    assert_eq!(Purchase::query().count().await?, 1);
    assert_eq!(PurchaseNotification::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_routed)]
async fn a_bad_signature_is_a_400_and_an_unknown_provider_a_404(app: Application) -> laravel::Result<()> {
    app.post("/purchases/webhooks/stripe")
        .header("Stripe-Signature", "t=1,v1=00")
        .body("{}")
        .await
        .assert_status(400);
    app.post("/purchases/webhooks/paypal")
        .body("{}")
        .await
        .assert_status(404);
    assert_eq!(Purchase::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_routed)]
async fn another_apps_google_notification_is_acknowledged(app: Application) -> laravel::Result<()> {
    let notification = json!({"version": "1.0", "packageName": "com.other.app", "eventTimeMillis": "1763200000000",
        "subscriptionNotification": {"version": "1.0", "notificationType": 4, "purchaseToken": "tok", "subscriptionId": "gold"}});
    let envelope = purchases_for_rust_laravel::testing::PayloadFactory::google_envelope(&notification);
    app.post("/purchases/webhooks/google")
        .json(envelope)
        .await
        .assert_no_content();
    assert_eq!(Purchase::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = create_routed_deduplicating)]
async fn a_redelivery_during_processing_is_a_409(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(Timestamp::from_second(now).unwrap_or_default());
    PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some("purchase".to_owned()))
        .signature_verified(true)
        .payload(json!({}))
        .event_id(Some("evt_busy".to_owned()))
        .claimed_at(Some(Timestamp::from_second(now).unwrap_or_default()))
        .await?;
    let (body, header) = signed(now, "evt_busy");
    app.post("/purchases/webhooks/stripe")
        .header("Stripe-Signature", header)
        .body(body)
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_route_is_off_by_default(app: Application) -> laravel::Result<()> {
    app.post("/purchases/webhooks/stripe")
        .body("{}")
        .await
        .assert_status(404);
    Ok(())
}
