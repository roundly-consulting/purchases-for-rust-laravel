//! The models, their factories, scopes and helpers.

mod common;

use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::{
    BillingCustomer, Purchase, PurchaseItem, PurchaseNotification, PurchaseRefund, Status, Subscription,
    SubscriptionItem,
};

fn at(offset: i64) -> Timestamp {
    Timestamp::from_second(laravel::now().timestamp().as_second() + offset).unwrap_or_default()
}

#[laravel::test(app = common::create)]
async fn factories_build_rows_like_the_php_ones(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::owner(&common::user("Ada").await?);
    let purchase = Purchase::factory().owned_by(&ada).create().await?;
    assert_eq!(purchase.owner(), Some(ada.clone()));
    assert!(purchase.price_money()?.is_some());
    let item = PurchaseItem::factory().for_purchase(&purchase).create().await?;
    assert!(item.price_money()?.is_some());
    assert_eq!(purchase.items().await?.len(), 1);
    let refund = PurchaseRefund::factory()
        .for_purchase(&purchase)
        .chargeback()
        .create()
        .await?;
    assert!(refund.chargeback);
    assert!(refund.price_money()?.is_some());
    assert_eq!(purchase.refunds().await?.len(), 1);
    assert_eq!(refund.purchase().await?.map(|found| found.id), Some(purchase.id));
    assert!(!refund.is_trashed() && !purchase.is_trashed());

    let subscription = Subscription::factory().owned_by(&ada).create().await?;
    let metered = SubscriptionItem::factory()
        .for_subscription(&subscription)
        .create()
        .quantity(None::<i64>)
        .await?;
    assert!(metered.price_money()?.is_some());
    assert!(metered.is_metered());
    assert_eq!(subscription.items().await?.len(), 1);
    assert!(subscription.price_money()?.is_some());
    let customer = BillingCustomer::factory().owned_by(&ada).create().await?;
    assert_eq!(customer.owner(), ada);

    assert_eq!(Purchase::of(&ada)?.count().await?, 1);
    assert_eq!(Subscription::of(&ada)?.count().await?, 1);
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
async fn subscription_helpers_read_the_dates(app: Application) -> laravel::Result<()> {
    app.travel_to(at(0));
    let active = Subscription::factory()
        .create()
        .trial_ends_at(Some(at(3 * 86_400)))
        .ends_at(Some(at(5 * 86_400)))
        .await?;
    assert!(active.is_active());
    assert!(active.on_trial());
    assert_eq!(active.days_until_renewal(), Some(5));
    assert!(active.is_expiring(7));
    assert!(!active.is_expiring(2));
    assert!(active.owner().is_none());

    let over = Subscription::factory().create().ends_at(Some(at(-60))).await?;
    assert!(!over.is_active());
    assert_eq!(over.days_until_renewal(), Some(0));
    let canceled = Subscription::factory().create().status(Status::Canceled).await?;
    assert!(!canceled.is_active());

    let now = at(0);
    assert_eq!(
        Subscription::query().filter(Subscription::active(now)).count().await?,
        1
    );
    assert_eq!(
        Subscription::query()
            .filter(Subscription::trialing(now))
            .count()
            .await?,
        1
    );
    assert_eq!(
        Subscription::query()
            .filter(Subscription::expiring(now, 7))
            .count()
            .await?,
        1
    );
    assert_eq!(Subscription::query().filter(Subscription::canceled()).count().await?, 1);
    assert!(Subscription::query().filter(Subscription::ongoing()).count().await? >= 1);
    assert_eq!(
        Subscription::query()
            .filter(Subscription::for_provider("apple"))
            .filter(Subscription::by_transaction("none"))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_notification_row_reads_its_origin_and_event(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let row = PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some("purchase".to_owned()))
        .signature_verified(false)
        .payload(serde_json::json!({"origin": "host", "event_id": "evt_9"}))
        .await?;
    assert_eq!(row.origin(), purchases_for_rust_laravel::NotificationOrigin::Host);
    assert_eq!(row.resolved_event_id().as_deref(), Some("evt_9"));
    assert!(!row.is_trashed());
    assert_eq!(
        PurchaseNotification::query()
            .filter(PurchaseNotification::pending())
            .filter(PurchaseNotification::for_provider("stripe"))
            .count()
            .await?,
        1
    );
    Ok(())
}

/// A window past jiff's span range (an admin filter's input) reads as "any time from now",
/// as Carbon's far-future date does, never as a panic.
#[laravel::test(app = common::create)]
async fn a_huge_expiry_window_never_panics(app: Application) -> laravel::Result<()> {
    app.travel_to(at(0));
    let subscription = Subscription::factory().create().ends_at(Some(at(400 * 86_400))).await?;
    assert!(subscription.is_expiring(i64::MAX));
    assert!(!subscription.is_expiring(i64::MIN));
    assert_eq!(
        Subscription::query()
            .filter(Subscription::expiring(at(0), 10_000_000))
            .count()
            .await?,
        1
    );
    // Both ends stay inside PostgreSQL's timestamp range.
    for days in [i64::MAX, i64::MIN, -3_000_000] {
        let expected = u64::from(days > 0);
        assert_eq!(
            Subscription::query()
                .filter(Subscription::expiring(at(0), days))
                .count()
                .await?,
            expected,
            "{days}"
        );
    }
    Ok(())
}
