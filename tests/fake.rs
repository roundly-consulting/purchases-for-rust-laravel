//! The fake: pushed results, recorded calls, stubs and the assertion messages.

mod common;

use std::sync::Arc;

use laravel::http::client;
use laravel::testing::prelude::*;
use purchases_for_rust_laravel::data::{CreateSubscription, SubscriptionPrice};
use purchases_for_rust_laravel::providers::stripe::{PaymentFailure, PaymentMethod};
use purchases_for_rust_laravel::testing::FakeResult;
use purchases_for_rust_laravel::{
    BillingCall, ProviderRequest, PurchaseNotification, PurchasesApi, PurchasesFake, Recorded, ResultType, Status,
    Subscription, purchases,
};
use serde_json::json;

fn swap(app: &Application) -> Arc<PurchasesFake> {
    let fake = Arc::new(PurchasesFake::new());
    app.swap_as(fake.clone() as Arc<dyn PurchasesApi>);
    fake
}

#[laravel::test(app = common::create)]
async fn a_pushed_result_is_recorded_and_asserted(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    fake.assert_nothing_handled();
    fake.push(
        "stripe",
        FakeResult::purchase("stripe", Some("pi_1"), Status::Completed),
    );
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, Some("pro")),
    );
    fake.push("stripe", FakeResult::refund("stripe", Some("re_1"), true));

    let api = purchases().await?;
    let request = ProviderRequest::new();
    assert!(api.handle("stripe", &request).await?.purchase().is_some());
    assert!(api.handle("stripe", &request).await?.subscription().is_some());
    assert!(api.handle("stripe", &request).await?.refund().is_some());

    fake.assert_handled("stripe");
    fake.assert_handled_count(3);
    fake.assert_purchase_recorded(Some("stripe"));
    fake.assert_subscription_recorded(None);
    fake.assert_refund_recorded(Some("stripe"));
    fake.assert_subscription_started(Some("stripe"));
    assert_eq!(fake.handled_results().len(), 3);
    assert_eq!(fake.started().len(), 1);
    // The fake records without the audit log.
    assert_eq!(PurchaseNotification::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn result_answers_the_pushed_result_then_the_real_provider(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    fake.push(
        "google",
        FakeResult::purchase("google", Some("GPA.1"), Status::Completed),
    );
    let api = purchases().await?;
    let result = api.result("google", &ProviderRequest::new()).await?;
    assert_eq!(result.provider_id, "GPA.1");
    assert_eq!(result.kind, ResultType::Purchase);
    // Nothing queued: the real provider verifies (and refuses) the request.
    assert!(api.result("google", &ProviderRequest::new()).await.is_err());
    assert!(api.has("google").await);
    assert!(!api.has("paypal").await);
    assert_eq!(api.ids().await, vec!["apple", "google", "stripe"]);
    assert!(api.can_bill("stripe").await);
    assert!(!api.can_bill("apple").await);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_informational_push_is_transient(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mut result = FakeResult::purchase("stripe", Some("evt"), Status::Completed);
    result.kind = ResultType::Notification;
    fake.push("stripe", result);
    let recorded = purchases().await?.handle("stripe", &ProviderRequest::new()).await?;
    assert!(matches!(recorded, Recorded::Transient(_)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn sync_and_replay_are_recorded(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    fake.assert_nothing_synced();
    fake.assert_nothing_replayed();
    let api = purchases().await?;
    api.sync(FakeResult::purchase("apple", Some("1000"), Status::Completed))
        .await?;
    fake.assert_synced(Some("apple"));
    fake.assert_synced(None);
    assert_eq!(fake.synced_results().len(), 1);
    let ada = common::user("Ada").await?;
    let owned = api
        .sync_with_owner(
            FakeResult::purchase("google", Some("GPA.1"), Status::Completed),
            common::owner(&ada),
        )
        .await?
        .expect("recorded");
    fake.assert_synced(Some("google"));
    assert_eq!(fake.synced_results().len(), 2);
    assert_eq!(
        owned.purchase().and_then(purchases_for_rust_laravel::Purchase::owner),
        Some(common::owner(&ada))
    );

    let row = PurchaseNotification::query().first().await?.expect("the audit row");
    api.replay(row.id).await?;
    fake.assert_replayed(Some(row.id));
    fake.assert_replayed(None);
    // A refused replay records nothing.
    assert!(api.replay(row.id + 50).await.is_err());
    fake.assert_replayed(Some(row.id));
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn billing_calls_are_recorded_and_stubs_answer(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let _http = client::fake();
    fake.assert_nothing_billed();
    let ada = common::owner(&common::user("Ada").await?);
    let method = PaymentMethod::from_raw(
        json!({"id": "pm_1", "type": "card", "card": {"brand": "visa", "last4": "4242"}})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    fake.fake_default_payment_method(Some(method));
    let failure = PaymentFailure::from_raw(
        json!({"id": "pi_1", "last_payment_error": {"code": "card_declined", "message": "Declined"}})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    fake.fake_last_payment_failure_using(move |_| Some(failure.clone()));

    let stripe = purchases().await?.stripe().await?;
    let found = stripe.customers().default_payment_method(&ada).await?.expect("stubbed");
    assert_eq!(found.id, "pm_1");
    let failed = stripe.invoices().last_payment_failure(&ada).await?.expect("stubbed");
    assert_eq!(failed.code.as_deref(), Some("card_declined"));
    let _ = stripe
        .subscriptions()
        .create(
            &ada,
            CreateSubscription::new(vec![SubscriptionPrice::licensed("price_1", 1)]),
            Some("k"),
        )
        .await;

    fake.assert_billed("customers.defaultPaymentMethod");
    fake.assert_billed("invoices.lastPaymentFailure");
    fake.assert_billed_matching(
        "subscriptions.create",
        |call| matches!(call, BillingCall::SubscriptionsCreate { idempotency_key: Some(key), .. } if key == "k"),
    );
    fake.assert_not_billed("subscriptions.cancel");
    assert_eq!(fake.billing_calls().len(), 3);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_renewal_is_not_a_start(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let api = purchases().await?;
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Pending, None),
    );
    api.handle("stripe", &ProviderRequest::new()).await?;
    assert!(fake.started().is_empty());
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, None),
    );
    api.handle("stripe", &ProviderRequest::new()).await?;
    fake.assert_subscription_started(None);
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, None),
    );
    api.handle("stripe", &ProviderRequest::new()).await?;
    assert_eq!(fake.started().len(), 1);
    assert_eq!(Subscription::query().count().await?, 1);
    Ok(())
}

#[test]
#[should_panic(expected = "Expected the billing call [portal].")]
fn assert_billed_fails_without_the_call() {
    PurchasesFake::new().assert_billed("portal");
}

#[test]
#[should_panic(expected = "Expected a [stripe] notification to be handled.")]
fn assert_handled_fails_when_nothing_handled() {
    PurchasesFake::new().assert_handled("stripe");
}

#[test]
#[should_panic(expected = "Expected a result to be synced for [apple].")]
fn assert_synced_fails_when_nothing_synced() {
    PurchasesFake::new().assert_synced(Some("apple"));
}

#[test]
#[should_panic(expected = "Expected notification #7 to be replayed.")]
fn assert_replayed_fails_for_another_id() {
    PurchasesFake::new().assert_replayed(Some(7));
}

#[test]
#[should_panic(expected = "Expected a Purchase to be recorded.")]
fn assert_purchase_recorded_fails_when_none_arrived() {
    PurchasesFake::new().assert_purchase_recorded(None);
}

#[test]
#[should_panic(expected = "Expected SubscriptionStarted to fire for [stripe].")]
fn assert_subscription_started_fails_when_none_started() {
    PurchasesFake::new().assert_subscription_started(Some("stripe"));
}

#[laravel::test(app = common::create_billing)]
async fn every_billing_call_is_recorded_under_its_php_name(app: Application) -> laravel::Result<()> {
    use purchases_for_rust_laravel::data::{
        CheckoutSubscription, CustomerData, ItemChange, MeterData, SubscriptionChange,
    };
    use purchases_for_rust_laravel::providers::stripe::ProrationBehavior;
    let fake = swap(&app);
    // Stripe answers nothing: every call is recorded before it runs, and its failure is ignored.
    let _http = client::fake().with("*", 500);
    let ada = common::owner(&common::user("Ada").await?);
    let stripe = purchases().await?.stripe().await?;
    let none = ProrationBehavior::None;
    let prices = || CreateSubscription::new(vec![SubscriptionPrice::licensed("price_1", 1)]);
    let _ = stripe
        .customers()
        .sync(&ada, CustomerData::new().name("Ada"), None)
        .await;
    let _ = stripe.customers().default_payment_method(&ada).await;
    let subscriptions = stripe.subscriptions();
    let _ = subscriptions.create(&ada, prices(), None).await;
    let _ = subscriptions.start(&ada, prices(), None).await;
    let checkout = CheckoutSubscription::new(vec![SubscriptionPrice::licensed("price_1", 1)], "https://app.test/ok");
    let _ = subscriptions.checkout(&ada, checkout, None).await;
    let _ = subscriptions.update_quantity("si_1", 2, none, None).await;
    let _ = subscriptions.swap("si_1", "price_2", None, none, None).await;
    let _ = subscriptions.add_item("sub_1", "price_3", Some(1), none, None).await;
    let _ = subscriptions.remove_item("si_1", none, false, None).await;
    let change = SubscriptionChange::new(vec![ItemChange::add("price_4", None)]);
    let _ = subscriptions.change(Some("sub_1".into()), change, None).await;
    let _ = subscriptions.cancel("sub_1", false, false, None).await;
    let _ = subscriptions.cancel_at_period_end("sub_1", None).await;
    let _ = subscriptions
        .cancel_at("sub_1", laravel::now().timestamp(), None, None)
        .await;
    let _ = subscriptions.resume("sub_1", None).await;
    let _ = subscriptions.refresh("sub_1").await;
    let _ = stripe.meters().create(MeterData::new("storage", "Storage"), None).await;
    let _ = stripe.meters().report("cus_1", "storage", 1, None, None).await;
    let _ = stripe.meters().queue("cus_1", "storage", 1, None, None).await;
    let _ = stripe.invoices().last_payment_failure(&ada).await;
    let _ = stripe
        .checkout()
        .setup(&ada, "https://app.test/ok", "https://app.test/no", None, None)
        .await;
    let _ = stripe.portal(&ada, None, None, None).await;

    let names: Vec<&str> = fake.billing_calls().iter().map(BillingCall::operation).collect();
    assert_eq!(
        names,
        [
            "customers.sync",
            "customers.defaultPaymentMethod",
            "subscriptions.create",
            "subscriptions.start",
            "subscriptions.checkout",
            "subscriptions.updateQuantity",
            "subscriptions.swap",
            "subscriptions.addItem",
            "subscriptions.removeItem",
            "subscriptions.change",
            "subscriptions.cancel",
            "subscriptions.cancelAtPeriodEnd",
            "subscriptions.cancelAt",
            "subscriptions.resume",
            "subscriptions.refresh",
            "meters.create",
            "meters.report",
            "meters.queue",
            "invoices.lastPaymentFailure",
            "checkout.setup",
            "portal",
        ]
    );
    for handle in [
        format!("{stripe:?}"),
        format!("{:?}", stripe.customers()),
        format!("{:?}", stripe.subscriptions()),
        format!("{:?}", stripe.meters()),
        format!("{:?}", stripe.invoices()),
        format!("{:?}", stripe.checkout()),
    ] {
        assert!(handle.contains("faked: true"), "{handle}");
    }
    Ok(())
}
