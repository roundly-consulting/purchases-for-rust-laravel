//! Stripe: when a scheduled cancellation takes effect (`cancel_at`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subscriptions", |table| {
            table.timestamp("cancels_at").nullable();
        })
        .await
}
