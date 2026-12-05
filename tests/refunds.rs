//! Refunds and chargebacks synced as results: the purchase and subscription they move, repeats,
//! amount changes, stale events and a won dispute.

mod common;

use laravel::event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use purchases_for_rust_laravel::events::{ChargebackReceived, PurchaseRefunded};
use purchases_for_rust_laravel::{
    ProviderResult, Purchase, PurchaseRefund, ResultType, Status, Subscription, purchases,
};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_790_000_000 + second).unwrap_or_default()
}

fn usd(minor: i64) -> Money {
    Money::of_minor(minor, "USD").unwrap_or_else(|error| panic!("{error}"))
}

fn refund(id: &str, transaction: &str, minor: i64, second: i64) -> ProviderResult {
    ProviderResult::new("stripe", ResultType::Refund, id, Status::Refunded)
        .transaction_id(transaction)
        .price(usd(minor))
        .refund_reason("requested_by_customer")
        .occurred_at(at(second))
}

#[laravel::test(app = common::create)]
async fn a_refund_moves_its_purchase_and_a_changed_amount_fires_again(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<PurchaseRefunded>();
    let purchase = Purchase::factory()
        .create()
        .provider(Some("stripe".to_owned()))
        .provider_id(Some("pi_1".to_owned()))
        .status(Status::Completed)
        .await?;
    let api = purchases().await?;
    let first = api
        .sync(refund("re_1", "pi_1", 500, 10))
        .await?
        .and_then(|recorded| recorded.refund().cloned());
    let first = first.expect("a refund");
    assert_eq!(first.purchase_id, Some(purchase.id));
    assert_eq!(
        Purchase::find(purchase.id).await?.map(|row| row.status),
        Some(Status::Refunded)
    );
    events.assert_dispatched_times::<PurchaseRefunded>(1);

    // The same amount again is a repeat; a larger one fires again.
    api.sync(refund("re_1", "pi_1", 500, 11)).await?;
    events.assert_dispatched_times::<PurchaseRefunded>(1);
    api.sync(refund("re_1", "pi_1", 900, 12)).await?;
    events.assert_dispatched_times::<PurchaseRefunded>(2);
    // An older event changes nothing.
    api.sync(refund("re_1", "pi_1", 100, 1)).await?;
    let stored = PurchaseRefund::query().first().await?.expect("the refund");
    assert_eq!(
        stored.price_money()?.map(|money| money.to_string()).as_deref(),
        Some("9.00 USD")
    );
    assert_eq!(PurchaseRefund::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refund_of_a_subscription_transaction_moves_the_subscription(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let subscription = Subscription::factory()
        .create()
        .provider(Some("stripe".to_owned()))
        .provider_id(Some("sub_1".to_owned()))
        .transaction_id(Some("in_1".to_owned()))
        .await?;
    purchases().await?.sync(refund("re_2", "in_1", 900, 10)).await?;
    assert_eq!(
        Subscription::find(subscription.id).await?.map(|row| row.status),
        Some(Status::Refunded)
    );

    // A refund naming the subscription by id, for a transaction it has moved past, leaves it.
    let moved = Subscription::factory()
        .create()
        .provider(Some("stripe".to_owned()))
        .provider_id(Some("re_3".to_owned()))
        .transaction_id(Some("in_new".to_owned()))
        .await?;
    purchases().await?.sync(refund("re_3", "in_old", 900, 10)).await?;
    assert_eq!(
        Subscription::find(moved.id).await?.map(|row| row.status),
        Some(Status::Completed)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_won_dispute_restores_the_purchase(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<ChargebackReceived>();
    let purchase = Purchase::factory()
        .create()
        .provider(Some("stripe".to_owned()))
        .provider_id(Some("pi_9".to_owned()))
        .status(Status::Completed)
        .await?;
    let api = purchases().await?;
    let lost = refund("dp_1", "pi_9", 1999, 10).chargeback(true);
    api.sync(lost).await?;
    assert_eq!(
        Purchase::find(purchase.id).await?.map(|row| row.status),
        Some(Status::Refunded)
    );
    events.assert_dispatched_times::<ChargebackReceived>(1);

    let mut won = refund("dp_1", "pi_9", 1999, 20).chargeback(true);
    won.status = Status::Completed;
    api.sync(won).await?;
    assert_eq!(
        Purchase::find(purchase.id).await?.map(|row| row.status),
        Some(Status::Completed)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refund_without_a_purchase_is_kept_on_its_own(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut orphan = ProviderResult::new("stripe", ResultType::Refund, "re_9", Status::Refunded);
    orphan.occurred_at = Some(at(1));
    let recorded = purchases()
        .await?
        .sync(orphan)
        .await?
        .and_then(|recorded| recorded.refund().cloned());
    let recorded = recorded.expect("a refund");
    assert!(recorded.purchase_id.is_none() && recorded.price.is_none());
    Ok(())
}
