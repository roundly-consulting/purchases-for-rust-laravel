//! Stripe: the subscription ends at `ends_at` instead of renewing. Apple and Google never set it.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subscriptions", |table| {
            table.boolean("cancel_at_period_end").default("0");
        })
        .await
}
