//! Owners keyed by UUID or ULID (`PURCHASES_KEY_TYPE`, the `uuid-keys` / `ulid-keys` features):
//! `cargo test --features sqlite,uuid-keys --test string_keys`. The rest of the suite runs on these
//! builds too (its `User` is keyed by `OwnerKey`); these pin what only they can show.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use laravel::testing::prelude::*;
use purchases_for_rust_laravel::{
    BillingCustomer, BillingCustomers, DatabaseBillingCustomers, HasPurchases, ModelRef, Purchase, PurchasesError,
    RefKey, Subscription, owner_key_type, parse_owner_key, purchases,
};

/// `id` in the other case: a lower-case ULID (what PHP's `HasUlids` stores) or an upper-case UUID.
fn other_case(id: &RefKey) -> String {
    let id = id.to_string();
    if id.len() == 26 {
        id.to_lowercase()
    } else {
        id.to_uppercase()
    }
}

#[laravel::test(app = common::create)]
async fn string_keyed_owners_own_purchases_subscriptions_and_customers(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada").await?;
    let owner = common::owner(&ada);
    let purchase = Purchase::factory().owned_by(&owner).create().await?;
    Subscription::factory().owned_by(&owner).create().await?;
    assert_eq!(purchase.owner(), Some(owner.clone()));
    assert_eq!(purchase.owner_id, Some(ada.id));
    assert_eq!(ada.purchases()?.count().await?, 1);
    assert_eq!(ada.subscriptions()?.count().await?, 1);
    assert_eq!(
        purchases().await?.for_owner(owner.clone()).purchases()?.count().await?,
        1
    );

    let customers = DatabaseBillingCustomers;
    customers.remember(&owner, "stripe", "cus_ada").await?;
    assert_eq!(
        customers.customer_id(&owner, "stripe").await?.as_deref(),
        Some("cus_ada")
    );
    assert_eq!(customers.owner("stripe", "cus_ada").await?, Some(owner.clone()));
    assert_eq!(BillingCustomer::query().count().await?, 1);

    // A ULID owner reads in lower case too (PHP's spelling) and names the same rows; another
    // spelling of a UUID names none, and is refused rather than read as another owner.
    let respelled = ModelRef::new("User", other_case(&owner.id));
    match owner_key_type() {
        "ulid" => {
            assert_eq!(parse_owner_key(&respelled.id), Some(ada.id));
            assert_eq!(Purchase::of(&respelled)?.count().await?, 1);
            assert_eq!(
                customers.customer_id(&respelled, "stripe").await?.as_deref(),
                Some("cus_ada")
            );
        }
        _ => assert!(matches!(
            Purchase::of(&respelled),
            Err(PurchasesError::UnsupportedKey(_))
        )),
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_owner_key_the_build_does_not_store_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let stranger = ModelRef::new("User", 5_i64);
    let refused = Purchase::of(&stranger);
    let message = refused.as_ref().err().map_or_else(String::new, ToString::to_string);
    assert!(matches!(refused, Err(PurchasesError::UnsupportedKey(_))), "{message}");
    assert!(
        message.starts_with(&format!("Only {} model keys", owner_key_type().to_uppercase())),
        "{message}"
    );
    assert!(matches!(
        DatabaseBillingCustomers.remember(&stranger, "stripe", "cus_x").await,
        Err(PurchasesError::UnsupportedKey(_))
    ));
    assert_eq!(BillingCustomer::query().count().await?, 0);
    // A factory given a foreign key keeps its own random owner of the build's type.
    let purchase = Purchase::factory().owned_by(&stranger).create().await?;
    assert_ne!(purchase.owner_type.as_deref(), Some("User"));
    Ok(())
}

#[test]
fn a_key_type_other_than_the_build_stores_stops_the_boot() {
    for (value, boots) in [
        ("bigint", false),
        ("", false),
        (owner_key_type(), true),
        (&*format!(" {} ", owner_key_type().to_uppercase()), true),
    ] {
        let booted = std::panic::catch_unwind(|| {
            let app = common::configure_with(&[("PURCHASES_KEY_TYPE", value)]).create();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            runtime.map(|runtime| runtime.block_on(app.boot()))
        });
        let error = match booted {
            Ok(Ok(Ok(()))) => None,
            Ok(Ok(Err(error))) => Some(error.to_string()),
            _ => Some("panicked".to_owned()),
        };
        if boots {
            assert_eq!(error, None, "{value:?}");
        } else {
            let error = error.unwrap_or_default();
            assert!(
                error.contains("purchases.key_type") && error.contains("feature"),
                "{value:?}: {error}"
            );
        }
    }
}

// Q28: ULID owners are bound and stored lower case, as PHP's `HasUlids` writes them, so the rows
// PHP wrote are found and the rows Rust writes read the same in PHP.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = common::create)]
async fn ulid_owners_are_stored_and_found_lower_case(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada").await?;
    let lower = ada.id.to_string().to_ascii_lowercase();
    let users: Vec<String> = laravel::db::table("users").select(["id"]).pluck("id").await?;
    assert_eq!(users, vec![lower.clone()]);

    let owner = common::owner(&ada);
    Purchase::factory().owned_by(&owner).create().await?;
    DatabaseBillingCustomers.remember(&owner, "stripe", "cus_ada").await?;
    for table in ["purchases", "billing_customers"] {
        let stored: Vec<String> = laravel::db::table(table).select(["owner_id"]).pluck("owner_id").await?;
        assert_eq!(stored, vec![lower.clone()], "{table}");
    }

    // A subscription PHP wrote, under the lower-case key, belongs to the owner however it is spelled.
    Subscription::factory().owned_by(&owner).create().await?;
    laravel::db::table("subscriptions")
        .update(laravel::db::values! { owner_id: lower.clone() })
        .await?;
    let upper = ModelRef::new("User", lower.to_ascii_uppercase());
    assert_eq!(Subscription::of(&upper)?.count().await?, 1);
    assert_eq!(ada.subscriptions()?.count().await?, 1);
    Ok(())
}
