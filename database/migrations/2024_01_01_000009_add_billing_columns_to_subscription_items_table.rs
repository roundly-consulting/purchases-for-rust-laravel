//! The provider's price an item bills, and its quantity (null for a metered item).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subscription_items", |table| {
            table.string("price_id").nullable().index();
            table.integer("quantity").unsigned().nullable();
        })
        .await
}
