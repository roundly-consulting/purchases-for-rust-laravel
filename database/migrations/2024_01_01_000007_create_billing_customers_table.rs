//! Each owner's provider customer: one per owner and provider, and one owner per customer.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("billing_customers", |table| {
            table.id();
            // `PURCHASES_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the owner columns.
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.morphs("owner");
            #[cfg(feature = "uuid-keys")]
            table.uuid_morphs("owner");
            #[cfg(feature = "ulid-keys")]
            table.ulid_morphs("owner");
            table.string("provider");
            table.string("provider_id");
            table.timestamps();
            table.soft_deletes();

            table.unique(["owner_type", "owner_id", "provider"]);
            table.unique(["provider", "provider_id"]);
        })
        .await
}
