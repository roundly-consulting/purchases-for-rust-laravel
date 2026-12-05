//! The line items of a purchase.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("purchase_items", |table| {
            table.id();
            table.foreign_id("purchase_id").constrained().cascade_on_delete();
            table.string("provider_id").nullable();
            table.string("name");
            // Amount first, then its currency: the PHP macro's column order.
            table.money("price", CurrencyColumn::None, true);
            table.currency_code("price_currency", true);
            table.integer("quantity").default("1");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
