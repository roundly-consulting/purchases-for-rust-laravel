//! Regression pins for the 2026-12-15 claude.ai chat review findings.

mod common;

use std::sync::Arc;

use laravel::event;
use laravel::testing::prelude::*;
use purchases_for_rust_laravel::events::SubscriptionStarted;
use purchases_for_rust_laravel::testing::FakeResult;
use purchases_for_rust_laravel::{ProviderRequest, PurchasesApi, PurchasesFake, Status, purchases};

#[laravel::test(app = common::create)]
async fn f1_the_fake_sees_a_start_while_events_are_faked(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(PurchasesFake::new());
    app.swap_as(fake.clone() as Arc<dyn PurchasesApi>);
    let events = event::fake().only::<SubscriptionStarted>();
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, Some("pro")),
    );

    purchases().await?.handle("stripe", &ProviderRequest::new()).await?;

    events.assert_dispatched::<SubscriptionStarted>();
    fake.assert_subscription_started(Some("stripe"));
    assert_eq!(fake.started().len(), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn f1_a_start_is_seen_once_with_live_listeners(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(PurchasesFake::new());
    app.swap_as(fake.clone() as Arc<dyn PurchasesApi>);
    fake.push(
        "stripe",
        FakeResult::subscription("stripe", Some("sub_1"), Status::Completed, Some("pro")),
    );

    purchases().await?.handle("stripe", &ProviderRequest::new()).await?;

    assert_eq!(fake.started().len(), 1);
    Ok(())
}

#[test]
fn f3_fake_results_build_outside_an_application() {
    let result = FakeResult::subscription("stripe", None, Status::Completed, None);
    assert_eq!(result.provider, "stripe");
    let _ = FakeResult::purchase("stripe", None, Status::Completed);
    let _ = FakeResult::refund("stripe", None, false);
}
