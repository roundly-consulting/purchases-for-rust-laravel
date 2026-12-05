//! The console commands: `purchases:install`, `purchases:providers`, `purchases:verify` and
//! `purchases:replay`.

mod common;

use laravel::testing::prelude::*;
use purchases_for_rust_laravel::testing::FakeResult;
use purchases_for_rust_laravel::{Purchase, PurchaseNotification, Status, purchases};

fn create_configured() -> Application {
    common::configure_with(&[
        ("PURCHASES_PROVIDERS", "stripe"),
        ("PURCHASES_STRIPE_SECRET", "sk_test_x"),
    ])
    .create()
}

#[laravel::test(app = common::create)]
async fn install_explains_that_nothing_is_published(app: Application) -> laravel::Result<()> {
    app.command("purchases:install")
        .await
        .assert_successful()
        .assert_error_output_contains("Purchases needs nothing published");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn install_with_no_provider_chosen_writes_nothing(app: Application) -> laravel::Result<()> {
    // Choosing providers appends to the working directory's `.env` (unit-tested on the append
    // itself); an empty choice stops before touching it.
    app.command("purchases:install --providers")
        .expects_multiselect("Which providers would you like to enable?", Vec::<String>::new())
        .await
        .assert_successful();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn providers_lists_each_provider_and_its_settings(app: Application) -> laravel::Result<()> {
    app.command("purchases:providers")
        .await
        .assert_successful()
        .assert_output_contains("stripe")
        .assert_output_contains("missing config")
        .assert_output_contains("google");
    Ok(())
}

#[laravel::test(app = create_configured)]
async fn verify_reports_each_provider(app: Application) -> laravel::Result<()> {
    let _http = laravel::http::client::fake().with("api.stripe.com/*", serde_json::json!({"object": "balance"}));
    app.command("purchases:verify")
        .await
        .assert_successful()
        .assert_output_contains("stripe");
    app.command("purchases:verify apple")
        .await
        .assert_successful()
        .assert_error_output_contains("No matching providers to verify.");
    Ok(())
}

#[laravel::test(app = create_configured)]
async fn verify_fails_when_the_store_refuses(app: Application) -> laravel::Result<()> {
    let _http = laravel::http::client::fake().with(
        "api.stripe.com/*",
        laravel::http::client::response()
            .status(401)
            .json(serde_json::json!({"error": {"message": "Invalid API Key provided"}})),
    );
    app.command("purchases:verify stripe")
        .await
        .assert_exit_code(1)
        .assert_output_contains("failed");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn replay_reruns_stored_notifications(app: Application) -> laravel::Result<()> {
    let api = purchases().await?;
    api.sync(FakeResult::purchase("stripe", Some("pi_1"), Status::Completed))
        .await?;
    api.sync(FakeResult::purchase("apple", Some("1000"), Status::Completed))
        .await?;
    app.command("purchases:replay")
        .await
        .assert_successful()
        .assert_error_output_contains("Replayed 2 notification(s).");
    app.command("purchases:replay --provider=apple")
        .await
        .assert_successful()
        .assert_error_output_contains("Replayed 1 notification(s).");
    let first = PurchaseNotification::query().first().await?.expect("a row");
    app.command(&format!("purchases:replay {}", first.id))
        .await
        .assert_successful()
        .assert_error_output_contains("Replayed 1 notification(s).");
    // Canonical keys only: `05` and `+5` never name notification 5.
    for spelling in [format!("0{}", first.id), format!("+{}", first.id)] {
        app.command(&format!("purchases:replay {spelling}"))
            .await
            .assert_successful()
            .assert_error_output_contains("No notifications matched the given filters.");
    }
    app.command("purchases:replay abc")
        .await
        .assert_successful()
        .assert_error_output_contains("No notifications matched the given filters.");
    app.command("purchases:replay --since=2999-01-01")
        .await
        .assert_successful()
        .assert_error_output_contains("No notifications matched the given filters.");
    app.command("purchases:replay --since=never").await.assert_exit_code(1);
    assert_eq!(Purchase::query().count().await?, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn replay_skips_a_row_it_cannot_rebuild(app: Application) -> laravel::Result<()> {
    PurchaseNotification::create()
        .provider("stripe".to_owned())
        .kind(Some("purchase".to_owned()))
        .signature_verified(false)
        .payload(serde_json::json!({"origin": "provider"}))
        .await?;
    app.command("purchases:replay")
        .await
        .assert_successful()
        .assert_error_output_contains("Skipped:")
        .assert_error_output_contains("Replayed 0 notification(s).");
    Ok(())
}
