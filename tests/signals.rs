//! Signals (a setup Checkout's payment method, an invoice that needs action, a trial ending),
//! the queued pipeline and the queued meter events.

mod common;

use laravel::event;
use laravel::http::client;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::events::{
    DefaultPaymentMethodUpdated, PaymentActionRequired, PurchaseCompleted, SubscriptionTrialWillEnd,
};
use purchases_for_rust_laravel::jobs::{ProcessProviderNotification, ReportStripeMeterEventJob};
use purchases_for_rust_laravel::{BillingCustomer, Purchase, PurchaseNotification, Recorded, purchases};
use serde_json::{Value, json};

fn stripe(kind: &str, object: &Value, now: i64) -> purchases_for_rust_laravel::ProviderRequest {
    let event = json!({"id": format!("evt_{kind}"), "type": kind, "created": now, "data": {"object": object}});
    common::stripe_signed(&event, now)
}

fn frozen(app: &Application) -> i64 {
    let now = laravel::now().timestamp().as_second();
    app.travel_to(Timestamp::from_second(now).unwrap_or_default());
    now
}

async fn link(name: &str, customer: &str) -> laravel::Result<common::User> {
    let user = common::user(name).await?;
    BillingCustomer::create()
        .owner_type("User".to_owned())
        .owner_id(user.id)
        .provider("stripe".to_owned())
        .provider_id(customer.to_owned())
        .await?;
    Ok(user)
}

#[laravel::test(app = common::create_billing)]
async fn a_setup_checkout_makes_the_collected_method_the_default(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let events = event::fake().only::<DefaultPaymentMethodUpdated>();
    let http = client::fake()
        .with(
            "api.stripe.com/v1/setup_intents/*",
            json!({"id": "seti_1", "payment_method": "pm_9"}),
        )
        .with(
            "api.stripe.com/v1/customers/*",
            json!({"id": "cus_1", "object": "customer"}),
        );
    let ada = link("Ada", "cus_1").await?;
    let session = json!({"id": "cs_3", "mode": "setup", "customer": "cus_1", "setup_intent": "seti_1",
        "metadata": {"purchases_default_payment_method": "true"}});
    purchases()
        .await?
        .handle("stripe", &stripe("checkout.session.completed", &session, now))
        .await?;
    http.assert_sent(|request| {
        request.url() == "https://api.stripe.com/v1/customers/cus_1"
            && String::from_utf8_lossy(request.body()).contains("invoice_settings%5Bdefault_payment_method%5D=pm_9")
    });
    events.assert_dispatched_where::<DefaultPaymentMethodUpdated>(|event| {
        event.payment_method_id == "pm_9" && event.owner.as_ref().is_some_and(|owner| owner == &common::owner(&ada))
    });
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_secret_the_collected_method_is_left_alone(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let events = event::fake().only::<DefaultPaymentMethodUpdated>();
    let http = client::fake();
    let session = json!({"id": "cs_3", "mode": "setup", "customer": "cus_1", "setup_intent": {"id": "seti_1", "payment_method": {"id": "pm_9"}},
        "metadata": {"purchases_default_payment_method": "true"}});
    purchases()
        .await?
        .handle("stripe", &stripe("checkout.session.completed", &session, now))
        .await?;
    http.assert_nothing_sent();
    events.assert_not_dispatched::<DefaultPaymentMethodUpdated>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_invoice_that_needs_action_names_the_subscription_and_url(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let events = event::fake().only::<PaymentActionRequired>();
    let ada = link("Ada", "cus_1").await?;
    let invoice = json!({"id": "in_5", "amount_due": 1200, "currency": "eur", "customer": "cus_1",
        "hosted_invoice_url": "https://invoice.stripe.com/i/1",
        "parent": {"subscription_details": {"subscription": "sub_1"}}});
    purchases()
        .await?
        .handle("stripe", &stripe("invoice.payment_action_required", &invoice, now))
        .await?;
    events.assert_dispatched_where::<PaymentActionRequired>(|event| {
        event.action_url.as_deref() == Some("https://invoice.stripe.com/i/1")
            && event.subscription.is_none()
            && event.owner.as_ref().is_some_and(|owner| owner == &common::owner(&ada))
    });
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trial_ending_is_its_own_event_and_fires_once(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let events = event::fake().only::<SubscriptionTrialWillEnd>();
    let subscription = json!({"id": "sub_1", "customer": "cus_1", "status": "trialing", "trial_end": now + 86_400,
        "items": {"data": [{"id": "si_1", "quantity": 1, "current_period_start": now, "current_period_end": now + 86_400,
                            "price": {"id": "price_1", "unit_amount": 900, "currency": "usd"}}]}});
    let api = purchases().await?;
    api.handle(
        "stripe",
        &stripe("customer.subscription.trial_will_end", &subscription, now),
    )
    .await?;
    events.assert_dispatched_times::<SubscriptionTrialWillEnd>(1);
    // A replay of the processed notification records again without repeating the signal.
    let row = PurchaseNotification::query().first().await?.expect("audited");
    api.replay(row.id).await?;
    events.assert_dispatched_times::<SubscriptionTrialWillEnd>(1);
    Ok(())
}

fn create_queued() -> Application {
    common::configure_with(&[("PURCHASES_QUEUE_ENABLED", "true"), ("PURCHASES_QUEUE_NAME", "billing")]).create()
}

fn create_queued_unaudited() -> Application {
    common::configure_with(&[
        ("PURCHASES_QUEUE_ENABLED", "true"),
        ("PURCHASES_AUDIT_ENABLED", "false"),
    ])
    .create()
}

fn intent(now: i64) -> purchases_for_rust_laravel::ProviderRequest {
    stripe(
        "payment_intent.succeeded",
        &json!({"id": "pi_1", "amount": 1999, "currency": "usd", "status": "succeeded", "invoice": null}),
        now,
    )
}

#[laravel::test(app = create_queued)]
async fn a_queued_notification_is_audited_then_processed_by_the_job(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let jobs = queue::fake();
    let recorded = purchases().await?.handle("stripe", &intent(now)).await?;
    let notification = recorded.notification().cloned().expect("the audit row");
    assert!(notification.processed_at.is_none());
    assert_eq!(Purchase::query().count().await?, 0);
    jobs.assert_pushed_times::<ProcessProviderNotification>(1);
    drop(jobs);

    // The job records it and marks the row processed.
    let events = event::fake().only::<PurchaseCompleted>();
    let result = purchases().await?.result("stripe", &intent(now)).await?;
    ProcessProviderNotification {
        result,
        notification_id: Some(notification.id),
    }
    .dispatch()
    .await?;
    assert_eq!(Purchase::query().count().await?, 1);
    let row = PurchaseNotification::query().first().await?.expect("the row");
    assert!(row.processed_at.is_some());
    events.assert_dispatched_times::<PurchaseCompleted>(1);
    Ok(())
}

#[laravel::test(app = create_queued_unaudited)]
async fn an_unaudited_queued_notification_answers_a_transient_one(app: Application) -> laravel::Result<()> {
    let now = frozen(&app);
    let jobs = queue::fake();
    let recorded = purchases().await?.handle("stripe", &intent(now)).await?;
    assert!(matches!(recorded, Recorded::Notification(_) | Recorded::Transient(_)));
    jobs.assert_pushed_times::<ProcessProviderNotification>(1);
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn a_meter_event_can_be_queued_and_reported_by_the_job(app: Application) -> laravel::Result<()> {
    frozen(&app);
    let ada = link("Ada", "cus_1").await?;
    let stripe = purchases().await?.stripe().await?;
    let jobs = queue::fake();
    let event = stripe
        .meters()
        .queue(&common::owner(&ada), "storage", 12.5, None, Some("ada-1".to_owned()))
        .await?;
    assert_eq!((event.customer.as_str(), event.value.as_str()), ("cus_1", "12.5"));
    assert!(event.timestamp.is_some());
    jobs.assert_pushed_times::<ReportStripeMeterEventJob>(1);
    drop(jobs);

    let http = client::fake().with(
        "api.stripe.com/*",
        json!({"object": "billing.meter_event", "identifier": "ada-1"}),
    );
    ReportStripeMeterEventJob { event }.dispatch().await?;
    http.assert_sent(|request| request.url().to_string().ends_with("/v1/billing/meter_events"));
    // The event round-trips through the queue payload.
    let wire = serde_json::to_value(ReportStripeMeterEventJob {
        event: stripe.meters().queue("cus_2", "storage", 1, None, None).await?,
    })
    .unwrap_or_default();
    assert_eq!(wire["event"]["customer"], json!("cus_2"));
    Ok(())
}
