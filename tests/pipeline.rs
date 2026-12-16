//! The notification pipeline: audit snapshots, recording, the events a change warrants, the
//! event order rules, deduplication and replays.

mod common;

use laravel::event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::events::{
    ChargebackReceived, PurchaseCompleted, PurchaseRecorded, PurchaseRefunded, SubscriptionCanceled,
    SubscriptionStarted, SubscriptionUpdated,
};
use purchases_for_rust_laravel::testing::FakeResult;
use purchases_for_rust_laravel::{
    NotificationOrigin, Purchase, PurchaseNotification, PurchaseRefund, PurchasesError, Recorded, ResultType, Status,
    Subscription, purchases,
};
use serde_json::{Value, json};

fn second(at: i64) -> Timestamp {
    Timestamp::from_second(at).unwrap_or_default()
}

/// A signed Stripe event of `kind` for `object`, created at `created`.
fn stripe(kind: &str, object: &Value, created: i64) -> purchases_for_rust_laravel::ProviderRequest {
    let event = json!({
        "id": format!("evt_{kind}_{created}"),
        "type": kind,
        "created": created,
        "data": {"object": object},
    });
    common::stripe_signed(&event, laravel::now().timestamp().as_second())
}

fn intent(id: &str, status: &str) -> Value {
    json!({"id": id, "object": "payment_intent", "amount": 1999, "currency": "usd", "status": status, "invoice": null})
}

fn charge_refunded(intent: &str) -> Value {
    json!({"id": "ch_1", "payment_intent": intent, "amount_refunded": 1999, "currency": "usd", "refunded": true, "reason": "requested_by_customer"})
}

fn subscription(status: &str) -> Value {
    json!({
        "id": "sub_1", "object": "subscription", "customer": "cus_1", "status": status,
        "cancel_at_period_end": false, "cancel_at": null, "canceled_at": null, "trial_end": null,
        "items": {"data": [{
            "id": "si_1", "quantity": 2, "current_period_start": 1_761_955_200, "current_period_end": 1_764_547_200,
            "price": {"id": "price_1", "product": "prod_1", "unit_amount": 999, "currency": "usd"},
        }]},
    })
}

async fn notifications() -> laravel::Result<Vec<PurchaseNotification>> {
    PurchaseNotification::query().get().await
}

#[laravel::test(app = common::create)]
async fn a_webhook_records_the_purchase_and_its_audit_snapshot(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let events = event::fake().only::<PurchaseRecorded>().only::<PurchaseCompleted>();
    let recorded = purchases()
        .await?
        .handle(
            "stripe",
            &stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now),
        )
        .await?;
    let purchase = recorded.purchase().cloned().expect("a purchase");
    assert_eq!(purchase.status, Status::Completed);
    assert_eq!(purchase.provider_id.as_deref(), Some("pi_1"));
    assert_eq!(
        purchase.price_money()?.map(|money| money.to_string()),
        Some("19.99 USD".to_owned())
    );
    events.assert_dispatched_times::<PurchaseRecorded>(1);
    events.assert_dispatched_times::<PurchaseCompleted>(1);

    let rows = notifications().await?;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].signature_verified);
    assert!(rows[0].processed_at.is_some());
    assert_eq!(rows[0].kind.as_deref(), Some("purchase"));
    assert_eq!(rows[0].origin(), NotificationOrigin::Provider);
    assert_eq!(rows[0].payload["provider_id"], json!("pi_1"));

    // The same delivery again changes nothing and fires nothing new.
    purchases()
        .await?
        .handle(
            "stripe",
            &stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now),
        )
        .await?;
    assert_eq!(Purchase::query().count().await?, 1);
    events.assert_dispatched_times::<PurchaseCompleted>(1);
    Ok(())
}

#[laravel::test(app = common::create_unaudited)]
async fn the_audit_log_can_be_switched_off(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    purchases()
        .await?
        .handle(
            "stripe",
            &stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now),
        )
        .await?;
    assert_eq!(PurchaseNotification::query().count().await?, 0);
    assert_eq!(Purchase::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_informational_result_records_nothing(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let recorded = purchases()
        .await?
        .handle("stripe", &stripe("customer.created", &json!({"id": "cus_1"}), now))
        .await?;
    let notification = recorded.notification().cloned().expect("the audit row");
    assert!(notification.processed_at.is_some());
    assert_eq!(Purchase::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create_unaudited)]
async fn an_unaudited_informational_result_is_transient(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let recorded = purchases()
        .await?
        .handle("stripe", &stripe("customer.created", &json!({"id": "cus_1"}), now))
        .await?;
    assert!(matches!(recorded, Recorded::Transient(_)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_bad_signature_is_refused_and_audits_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let request = purchases_for_rust_laravel::ProviderRequest::json(&json!({"id": "evt_1"}))
        .header("Stripe-Signature", "t=1,v1=00");
    let error = purchases()
        .await?
        .handle("stripe", &request)
        .await
        .expect_err("refused");
    assert!(matches!(error, PurchasesError::Verification(_)));
    assert_eq!(PurchaseNotification::query().count().await?, 0);

    let error = purchases()
        .await?
        .handle("paypal", &request)
        .await
        .expect_err("unknown");
    assert_eq!(error.to_string(), "No provider registered for [paypal].");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refund_flips_the_purchase_and_a_chargeback_is_its_own_event(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let events = event::fake().only::<PurchaseRefunded>().only::<ChargebackReceived>();
    let api = purchases().await?;
    api.handle(
        "stripe",
        &stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now - 10),
    )
    .await?;
    let recorded = api
        .handle("stripe", &stripe("charge.refunded", &charge_refunded("pi_1"), now))
        .await?;
    let refund = recorded.refund().cloned().expect("a refund");
    assert!(!refund.chargeback);
    let purchase = refund.purchase().await?.expect("the related purchase");
    assert_eq!(purchase.status, Status::Refunded);
    events.assert_dispatched_times::<PurchaseRefunded>(1);

    // The payment event redelivered after the refund never un-refunds the purchase.
    api.handle(
        "stripe",
        &stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now - 10),
    )
    .await?;
    let purchase = Purchase::query().first().await?.expect("the purchase");
    assert_eq!(purchase.status, Status::Refunded);

    let dispute = json!({"id": "dp_1", "payment_intent": "pi_1", "amount": 1999, "currency": "usd", "status": "needs_response", "reason": "fraudulent"});
    api.handle("stripe", &stripe("charge.dispute.created", &dispute, now + 5))
        .await?;
    events.assert_dispatched_times::<ChargebackReceived>(1);
    assert_eq!(
        PurchaseRefund::query()
            .filter(PurchaseRefund::chargebacks())
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_subscription_starts_updates_and_never_moves_backwards(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let events = event::fake()
        .only::<SubscriptionStarted>()
        .only::<SubscriptionCanceled>()
        .only::<SubscriptionUpdated>();
    let api = purchases().await?;
    let recorded = api
        .handle(
            "stripe",
            &stripe("customer.subscription.created", &subscription("active"), now - 100),
        )
        .await?;
    let started = recorded.subscription().cloned().expect("a subscription");
    assert_eq!(started.status, Status::Completed);
    assert_eq!(started.items().await?.len(), 1);
    events.assert_dispatched_times::<SubscriptionStarted>(1);

    api.handle(
        "stripe",
        &stripe("customer.subscription.deleted", &subscription("canceled"), now),
    )
    .await?;
    events.assert_dispatched_times::<SubscriptionCanceled>(1);

    // An older update arriving late never revives it.
    api.handle(
        "stripe",
        &stripe("customer.subscription.updated", &subscription("active"), now - 50),
    )
    .await?;
    let stored = Subscription::query().first().await?.expect("the subscription");
    assert_eq!(stored.status, Status::Canceled);
    assert_eq!(Subscription::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_deduplicating)]
async fn a_deduplicated_event_is_processed_once(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let events = event::fake().only::<PurchaseCompleted>();
    let api = purchases().await?;
    let request = stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now);
    let first = api.handle("stripe", &request).await?;
    assert!(first.purchase().is_some());
    let repeat = api.handle("stripe", &request).await?;
    let notification = repeat.notification().cloned().expect("the first audit row");
    assert_eq!(
        notification.event_id.as_deref(),
        Some(format!("evt_payment_intent.succeeded_{now}").as_str())
    );
    assert_eq!(PurchaseNotification::query().count().await?, 1);
    events.assert_dispatched_times::<PurchaseCompleted>(1);
    Ok(())
}

#[laravel::test(app = common::create_deduplicating)]
async fn a_redelivery_waits_for_a_running_claim_then_takes_over_a_stale_one(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let api = purchases().await?;
    let request = stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now);
    let event_id = format!("evt_payment_intent.succeeded_{now}");
    // Another delivery holds the claim and hasn't finished.
    PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some("purchase".to_owned()))
        .signature_verified(true)
        .payload(json!({}))
        .event_id(Some(event_id.clone()))
        .claimed_at(Some(second(now)))
        .await?;
    let error = api.handle("stripe", &request).await.expect_err("in progress");
    assert!(matches!(error, PurchasesError::EventInProgress { .. }));
    assert_eq!(
        error.to_string(),
        format!("The stripe event [{event_id}] is still being processed; deliver it again later.")
    );

    // Past the claim timeout the next delivery takes it over.
    app.travel_to(second(now + 301));
    let fresh = common::stripe_signed(
        &json!({"id": event_id, "type": "payment_intent.succeeded", "created": now, "data": {"object": intent("pi_1", "succeeded")}}),
        now + 301,
    );
    let recorded = api.handle("stripe", &fresh).await?;
    assert!(recorded.purchase().is_some());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn sync_audits_a_host_result_and_replay_reruns_it(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = purchases().await?;
    let result = FakeResult::purchase("stripe", Some("pi_9"), Status::Completed);
    let recorded = api.sync(result).await?.expect("recorded");
    assert!(recorded.purchase().is_some());
    let row = PurchaseNotification::query().first().await?.expect("the audit row");
    assert!(!row.signature_verified);
    assert_eq!(row.origin(), NotificationOrigin::Host);

    let replayed = api.replay(row.id).await?.expect("replayed");
    assert!(replayed.purchase().is_some());
    assert_eq!(PurchaseNotification::query().count().await?, 1);
    assert_eq!(Purchase::query().count().await?, 1);

    let error = api.replay(row.id + 100).await.expect_err("missing");
    assert!(error.to_string().contains("is not stored"), "{error}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_unverified_provider_row_is_never_replayed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let row = PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some(ResultType::Purchase.as_str().to_owned()))
        .signature_verified(false)
        .payload(FakeResult::purchase("stripe", Some("pi_1"), Status::Completed).snapshot(NotificationOrigin::Provider))
        .await?;
    let error = purchases().await?.replay(row.id).await.expect_err("refused");
    assert!(error.to_string().contains("signature"), "{error}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn sync_links_an_apple_or_google_row_to_the_owner_handed_in(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada").await?;
    let lin = common::user("Lin").await?;
    let api = purchases().await?;
    let apple = FakeResult::purchase("apple", Some("txn_owned"), Status::Completed);
    let recorded = api
        .sync_with_owner(apple, common::owner(&ada))
        .await?
        .expect("recorded");
    let purchase = recorded.purchase().expect("a purchase");
    assert_eq!(purchase.owner(), Some(common::owner(&ada)));
    let google = FakeResult::subscription("google", Some("GPA.owned"), Status::Completed, Some("pro"));
    api.sync_with_owner(google, common::owner(&ada)).await?;
    assert_eq!(api.for_owner(common::owner(&ada)).purchases()?.count().await?, 1);
    assert_eq!(api.for_owner(common::owner(&ada)).subscriptions()?.count().await?, 1);

    // An owner already linked is never replaced.
    let later = FakeResult::subscription("google", Some("GPA.owned"), Status::InGrace, Some("pro"));
    api.sync_with_owner(later, common::owner(&lin)).await?;
    assert_eq!(api.for_owner(common::owner(&lin)).subscriptions()?.count().await?, 0);
    assert_eq!(api.for_owner(common::owner(&ada)).subscriptions()?.count().await?, 1);

    // Without an owner the row stays unlinked.
    let ownerless = FakeResult::purchase("apple", Some("txn_ownerless"), Status::Completed);
    let recorded = api.sync(ownerless).await?.expect("recorded");
    assert_eq!(recorded.purchase().expect("a purchase").owner(), None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_owner_handle_reads_one_owner(app: Application) -> laravel::Result<()> {
    use purchases_for_rust_laravel::HasPurchases;

    let _ = &app;
    let ada = common::user("Ada").await?;
    let lin = common::user("Lin").await?;
    let api = purchases().await?;
    let result = FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, Some("pro"));
    purchases_for_rust_laravel::actions::SyncProviderResult
        .execute(result)
        .await?;
    let mut stored = Subscription::query().first().await?.expect("stored");
    stored
        .update()
        .owner_type(Some("User".to_owned()))
        .owner_id(Some(ada.id))
        .await?;

    let mine = api.for_owner(common::owner(&ada));
    assert_eq!(mine.subscriptions()?.count().await?, 1);
    assert!(mine.active_subscription(Some("pro")).await?.is_some());
    assert!(mine.subscribed_to("pro").await?);
    assert!(mine.has_ongoing_subscription().await?);
    let theirs = api.for_owner(common::owner(&lin));
    assert_eq!(theirs.subscriptions()?.count().await?, 0);
    assert!(!theirs.subscribed_to("pro").await?);
    assert_eq!(theirs.purchases()?.count().await?, 0);

    assert!(ada.subscribed_to("pro").await?);
    assert!(ada.active_subscription(Some("pro")).await?.is_some());
    assert_eq!(HasPurchases::purchases(&ada)?.count().await?, 0);
    assert_eq!(ada.subscriptions()?.count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_payload_factory_builds_events_the_providers_accept(app: Application) -> laravel::Result<()> {
    use purchases_for_rust_laravel::testing::PayloadFactory;
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let intent = json!({"id": "pi_7", "amount": 1999, "currency": "usd", "status": "succeeded", "invoice": null});
    let event = PayloadFactory::stripe_event("payment_intent.succeeded", &intent);
    assert!(event["id"].as_str().is_some_and(|id| id.starts_with("evt_")));
    assert_eq!(event["created"], json!(now));
    let recorded = purchases()
        .await?
        .handle("stripe", &common::stripe_signed(&event, now))
        .await?;
    assert_eq!(
        recorded.purchase().map(|purchase| purchase.provider_id.clone()),
        Some(Some("pi_7".to_owned()))
    );

    let apple = PayloadFactory::apple_notification("DID_RENEW", Some("BILLING_RECOVERY"), "1000");
    assert_eq!(apple["notificationUUID"], json!("uuid-1000"));
    assert_eq!(apple["subtype"], json!("BILLING_RECOVERY"));
    assert_eq!(apple["data"]["transactionInfo"]["transactionId"], json!("1000"));
    assert!(
        PayloadFactory::apple_notification("TEST", None, "1")
            .get("subtype")
            .is_none()
    );
    Ok(())
}

const SPAN_OVERFLOW: &str = "999999999999999";

fn create_with_a_huge_claim_timeout() -> Application {
    common::configure_with(&[
        ("PURCHASES_AUDIT_DEDUPLICATE", "true"),
        ("PURCHASES_AUDIT_CLAIM_TIMEOUT", SPAN_OVERFLOW),
    ])
    .create()
}

/// A claim timeout past jiff's span range passes boot validation (PHP takes any int): it reads
/// as "never stale", never as a panic on the next redelivery.
#[laravel::test(app = create_with_a_huge_claim_timeout)]
async fn a_huge_claim_timeout_never_panics(app: Application) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(second(now));
    let event_id = format!("evt_payment_intent.succeeded_{now}");
    PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some("purchase".to_owned()))
        .signature_verified(true)
        .payload(json!({}))
        .event_id(Some(event_id))
        .claimed_at(Some(second(now - 86_400)))
        .await?;
    let request = stripe("payment_intent.succeeded", &intent("pi_1", "succeeded"), now);
    let error = purchases()
        .await?
        .handle("stripe", &request)
        .await
        .expect_err("in progress");
    assert!(matches!(error, PurchasesError::EventInProgress { .. }), "{error}");
    Ok(())
}
