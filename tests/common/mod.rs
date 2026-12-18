//! The host fixture (a `User` with the morph name the PHP contract scenario maps) and the test
//! application.

#![allow(dead_code)]

use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use purchases_for_rust_laravel::{HasPurchases, PurchasesServiceProvider};

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "users", morph = "User")]
pub struct User {
    pub id: purchases_for_rust_laravel::OwnerKey,
    #[default]
    pub name: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl HasPurchases for User {}

/// A stored user.
pub async fn user(name: &str) -> laravel::Result<User> {
    User::create().name(name.to_owned()).await
}

/// The user as an owner reference.
pub fn owner(user: &User) -> ModelRef {
    ModelRef::of(user)
}

/// The database the tests run on: `DB_CONNECTION` / `DATABASE_URL`, in-memory SQLite otherwise.
pub fn database() -> Vec<(String, String)> {
    vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
    ]
}

/// Whether the tests run on a database server (PostgreSQL or MySQL) rather than SQLite.
pub fn on_server() -> bool {
    std::env::var("DB_CONNECTION").is_ok_and(|driver| driver != "sqlite")
}

/// The test application with extra environment.
pub fn configure_with(envs: &[(&str, &str)]) -> ApplicationBuilder {
    let mut all = database();
    all.extend([
        ("PURCHASES_STRIPE_WEBHOOK_SECRET".to_owned(), "whsec_test".to_owned()),
        ("PURCHASES_GOOGLE_PACKAGE_NAME".to_owned(), "com.example.app".to_owned()),
        ("PURCHASES_GOOGLE_PUSH_AUTHENTICATE".to_owned(), "false".to_owned()),
        ("PURCHASES_APPLE_BUNDLE_ID".to_owned(), "com.example.app".to_owned()),
        // The owner key type this build stores (`uuid-keys` / `ulid-keys`).
        (
            "PURCHASES_KEY_TYPE".to_owned(),
            purchases_for_rust_laravel::owner_key_type().to_owned(),
        ),
    ]);
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    testing_for_rust_laravel::app::configure(DIR, PurchasesServiceProvider::new())
        .with_envs(all)
        .with_migrations(fixture_migrations())
        .refresh_database()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(&[])
}

pub fn create() -> Application {
    configure().create()
}

/// Stripe billing on (a secret and the default currency, as the PHP contract scenario sets).
pub fn create_billing() -> Application {
    configure_with(&[
        ("PURCHASES_STRIPE_SECRET", "sk_test_contract"),
        ("PURCHASES_STRIPE_CURRENCY", "EUR"),
    ])
    .create()
}

/// The audit log deduplicating events.
pub fn create_deduplicating() -> Application {
    configure_with(&[("PURCHASES_AUDIT_DEDUPLICATE", "true")]).create()
}

/// The webhook route on.
pub fn create_routed() -> Application {
    configure_with(&[("PURCHASES_ROUTES_ENABLED", "true")]).create()
}

/// The audit log off.
pub fn create_unaudited() -> Application {
    configure_with(&[("PURCHASES_AUDIT_ENABLED", "false")]).create()
}

/// A Stripe request signed with `secret` at `timestamp`, as the PHP `stripeSignedRequest()`.
pub fn stripe_signed(event: &serde_json::Value, timestamp: i64) -> purchases_for_rust_laravel::ProviderRequest {
    let body = event.to_string();
    let signature = crypto_for_rust_laravel::hash::Hmac::new(crypto_for_rust_laravel::hash::HashAlgorithm::Sha256)
        .sign_hex(format!("{timestamp}.{body}"), "whsec_test")
        .unwrap_or_default();
    purchases_for_rust_laravel::ProviderRequest::new()
        .body(body, "application/json")
        .header("Stripe-Signature", format!("t={timestamp},v1={signature}"))
}
