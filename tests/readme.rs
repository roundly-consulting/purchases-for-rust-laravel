//! The README's usage example, run as written (Stripe answered by the HTTP client fake).

mod common;

use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use purchases_for_rust_laravel::data::{CreateSubscription, CustomerData, SubscriptionPrice, TaxIdData};
use purchases_for_rust_laravel::providers::stripe::ProrationBehavior;
use purchases_for_rust_laravel::{HasPurchases, ProviderRequest, PurchasesError, purchases};
use serde_json::json;

fn stripe_answer(request: &Request) -> serde_json::Value {
    let url = request.url().to_string();
    if url.contains("/v1/customers") {
        json!({"id": "cus_1", "object": "customer", "tax_ids": {"data": []}})
    } else if url.contains("/v1/subscriptions") {
        json!({
            "id": "sub_1", "object": "subscription", "customer": "cus_1", "status": "trialing",
            "trial_end": 4_102_444_800_i64, "metadata": {"purchases_name": "team"},
            "items": {"data": [
                {"id": "si_seats", "quantity": 11, "current_period_start": 1_761_955_200, "current_period_end": 4_102_444_800_i64,
                 "price": {"id": "price_seats", "product": "prod_1", "unit_amount": 1200, "currency": "eur", "recurring": {"usage_type": "licensed"}}},
                {"id": "si_storage", "current_period_start": 1_761_955_200, "current_period_end": 4_102_444_800_i64,
                 "price": {"id": "price_storage", "product": "prod_2", "unit_amount": 5, "currency": "eur", "recurring": {"usage_type": "metered"}}},
            ]},
        })
    } else {
        json!({"object": "billing.meter_event", "event_name": "storage_gb_days", "identifier": "id-1", "payload": {}})
    }
}

#[laravel::test(app = common::create_billing)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("api.stripe.com/*", |request: &Request| stripe_answer(request));
    let acme = common::user("Acme").await?;

    // From your own handler: an unsigned request is refused.
    let request = ProviderRequest::json(&json!({}));
    let refused = purchases().await?.handle("stripe", &request).await;
    assert!(matches!(refused, Err(PurchasesError::Verification(_))));

    let stripe = purchases().await?.stripe().await?;
    let company = ModelRef::of(&acme);
    stripe
        .customers()
        .sync(
            &company,
            CustomerData::new()
                .name("Acme s.r.o.")
                .email("billing@acme.test")
                .tax_ids(vec![TaxIdData::new("eu_vat", "SK2020123456")]),
            None,
        )
        .await?;

    let subscription = stripe
        .subscriptions()
        .create(
            &company,
            CreateSubscription::new(vec![
                SubscriptionPrice::licensed("price_seats", 10),
                SubscriptionPrice::metered("price_storage"),
            ])
            .name("team")
            .trial_days(7),
            None,
        )
        .await?;

    if let Some(seats) = subscription.item_for("price_seats").await? {
        stripe
            .subscriptions()
            .update_quantity(&seats, 11, ProrationBehavior::default(), None)
            .await?;
    }
    stripe
        .meters()
        .report(&company, "storage_gb_days", 12.5, None, None)
        .await?;

    // The README's `if let` ran: the seats item exists.
    assert!(subscription.item_for("price_seats").await?.is_some());
    assert!(acme.subscribed_to("team").await?);
    assert!(acme.active_subscription(Some("team")).await?.is_some());
    Ok(())
}
