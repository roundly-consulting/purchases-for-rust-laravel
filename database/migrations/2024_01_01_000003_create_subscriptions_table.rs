//! Subscriptions, one row per provider subscription (`unique(provider, provider_id)`).

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("subscriptions", |table| {
            table.id();
            // `PURCHASES_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the owner columns.
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.nullable_morphs("owner");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("owner");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("owner");
            table.string("provider").nullable();
            table.string("provider_id").nullable();
            table.string("transaction_id").nullable().index();
            table.string("name");
            table.string("status").default("new").index();
            // Amount first, then its currency: the PHP macro's column order.
            table.money("price", CurrencyColumn::None, true);
            table.currency_code("price_currency", true);
            table.timestamp("active_from").nullable();
            table.timestamp("trial_ends_at").nullable();
            table.timestamp("ends_at").nullable();
            table.jsonb("meta").nullable();
            // The provider time of the latest event applied to this row.
            table.timestamp("last_event_at").nullable();
            table.timestamps();
            table.soft_deletes();

            table.unique(["provider", "provider_id"]);
        })
        .await
}
