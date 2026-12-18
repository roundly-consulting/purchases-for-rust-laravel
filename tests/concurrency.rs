//! Racing deliveries never record twice: a unique `(provider, event_id)` claim decides which
//! delivery processes an event, and every row is found-or-created under the unique provider keys
//! with a row lock (PostgreSQL, MySQL) or the write lock (SQLite, whose busy refusals are retried
//! here, as a store's retry would).

mod common;

use std::future::Future;

use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use purchases_for_rust_laravel::{
    ProviderResult, Purchase, PurchaseNotification, PurchaseRefund, PurchasesError, PurchasesServiceProvider,
    ResultType, Status, purchases,
};
use serde_json::json;

/// A real database the tasks share (no per-test transaction): a file on SQLite, a database of
/// its own on PostgreSQL and MySQL.
fn create_shared(name: &str, envs: &[(&str, &str)]) -> Application {
    let url = if common::on_server() {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        match url.rfind('/') {
            Some(slash) => format!("{}/purchases_{name}", &url[..slash]),
            None => url,
        }
    } else {
        let path = std::env::temp_dir().join(format!("purchases-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    };
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    let mut all = vec![
        ("DB_CONNECTION".to_owned(), connection),
        ("DATABASE_URL".to_owned(), url),
        ("PURCHASES_STRIPE_WEBHOOK_SECRET".to_owned(), "whsec_test".to_owned()),
        (
            "PURCHASES_KEY_TYPE".to_owned(),
            purchases_for_rust_laravel::owner_key_type().to_owned(),
        ),
    ];
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    testing_for_rust_laravel::app::configure(common::DIR, PurchasesServiceProvider::new())
        .with_envs(all)
        .with_migrations(common::fixture_migrations())
        .create()
}

fn create_deliveries() -> Application {
    create_shared("deliveries", &[("PURCHASES_AUDIT_DEDUPLICATE", "true")])
}

fn create_results() -> Application {
    create_shared("results", &[])
}

fn create_refunds() -> Application {
    create_shared("refunds", &[])
}

/// One write, retried while the database is too busy to take it (SQLite's busy refusal) or
/// another delivery holds the event (the store retries those).
async fn retried<T, F, Fut>(write: F) -> Result<T, PurchasesError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, PurchasesError>>,
{
    let mut attempts = 0;
    loop {
        attempts += 1;
        match write().await {
            Err(PurchasesError::Framework(_) | PurchasesError::EventInProgress { .. }) if attempts < 200 => {
                tokio::task::yield_now().await;
            }
            outcome => return outcome,
        }
    }
}

/// Spawns `count` racers and waits for all of them.
async fn race<F, Fut>(count: usize, racer: F) -> laravel::Result<()>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<(), PurchasesError>> + Send + 'static,
{
    let tasks: Vec<_> = (0..count).map(|_| laravel::task::spawn(racer())).collect();
    for task in tasks {
        task.await??;
    }
    Ok(())
}

fn usd(minor: i64) -> Money {
    Money::of_minor(minor, "USD").unwrap_or_else(|error| panic!("{error}"))
}

#[laravel::test(app = create_deliveries)]
async fn racing_deliveries_of_one_event_record_it_once(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let now = laravel::now().timestamp().as_second();
    let event = json!({"id": "evt_race", "type": "payment_intent.succeeded", "created": now,
        "data": {"object": {"id": "pi_race", "amount": 1999, "currency": "usd", "status": "succeeded", "invoice": null}}});
    let request = common::stripe_signed(&event, now);
    race(12, move || {
        let request = request.clone();
        async move {
            retried(|| {
                let request = request.clone();
                async move { purchases().await?.handle("stripe", &request).await }
            })
            .await
            .map(|_| ())
        }
    })
    .await?;

    assert_eq!(Purchase::query().count().await?, 1);
    let notifications = PurchaseNotification::query().get().await?;
    assert_eq!(notifications.len(), 1);
    assert!(notifications[0].processed_at.is_some());
    Ok(())
}

#[laravel::test(app = create_results)]
async fn racing_results_for_one_purchase_keep_one_row(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    race(12, || async {
        retried(|| async {
            let result = ProviderResult::new("stripe", ResultType::Purchase, "pi_once", Status::Completed)
                .transaction_id("pi_once")
                .price(usd(1999));
            purchases().await?.sync(result).await
        })
        .await
        .map(|_| ())
    })
    .await?;

    let purchases = Purchase::query().get().await?;
    assert_eq!(purchases.len(), 1);
    assert_eq!(purchases[0].status, Status::Completed);
    Ok(())
}

#[laravel::test(app = create_refunds)]
async fn racing_refunds_record_one_refund(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let purchase = Purchase::factory()
        .create()
        .provider(Some("stripe".to_owned()))
        .provider_id(Some("pi_r".to_owned()))
        .status(Status::Completed)
        .await?;
    race(12, || async {
        retried(|| async {
            let result = ProviderResult::new("stripe", ResultType::Refund, "re_once", Status::Refunded)
                .transaction_id("pi_r")
                .price(usd(1999));
            purchases().await?.sync(result).await
        })
        .await
        .map(|_| ())
    })
    .await?;

    assert_eq!(PurchaseRefund::query().count().await?, 1);
    assert_eq!(
        Purchase::find(purchase.id).await?.map(|row| row.status),
        Some(Status::Refunded)
    );
    Ok(())
}
