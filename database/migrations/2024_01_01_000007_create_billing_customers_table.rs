//! Each owner's provider customer: one per owner and provider, and one owner per customer.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("billing_customers", |table| {
            table.id();
            table.morphs("owner");
            table.string("provider");
            table.string("provider_id");
            table.timestamps();
            table.soft_deletes();

            table.unique(["owner_type", "owner_id", "provider"]);
            table.unique(["provider", "provider_id"]);
        })
        .await
}
