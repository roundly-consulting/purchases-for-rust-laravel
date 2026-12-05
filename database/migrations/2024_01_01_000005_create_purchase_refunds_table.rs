//! Refunds and chargebacks, one row per provider refund (`unique(provider, provider_id)`).

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("purchase_refunds", |table| {
            table.id();
            table.big_integer("purchase_id").unsigned().nullable().index();
            table.string("provider").nullable();
            table.string("provider_id").nullable();
            table.string("transaction_id").nullable();
            table.string("reason").nullable();
            table.boolean("chargeback").default("0").index();
            // Amount first, then its currency: the PHP macro's column order.
            table.money("price", CurrencyColumn::None, true);
            table.currency_code("price_currency", true);
            table.timestamp("refunded_at").nullable();
            table.jsonb("meta").nullable();
            // The provider time of the latest event applied to this row.
            table.timestamp("last_event_at").nullable();
            table.timestamps();
            table.soft_deletes();

            table.unique(["provider", "provider_id"]);
        })
        .await
}
