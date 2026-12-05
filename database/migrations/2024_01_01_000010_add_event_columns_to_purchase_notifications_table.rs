//! The provider's event id, unique per provider so two racing deliveries store it once, and when
//! a delivery last took the event on.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("purchase_notifications", |table| {
            table.string("event_id").nullable();
            table.timestamp("claimed_at").nullable();

            table.unique(["provider", "event_id"]);
        })
        .await
}
