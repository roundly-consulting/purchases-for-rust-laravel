//! Stripe: when a scheduled cancellation takes effect (`cancel_at`).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subscriptions", |table| {
            table.timestamp("cancels_at").nullable();
        })
        .await
}
