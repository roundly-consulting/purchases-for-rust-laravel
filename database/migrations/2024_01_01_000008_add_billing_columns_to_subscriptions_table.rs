//! Stripe: the subscription ends at `ends_at` instead of renewing. Apple and Google never set it.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("subscriptions", |table| {
            table.boolean("cancel_at_period_end").default("0");
        })
        .await
}
