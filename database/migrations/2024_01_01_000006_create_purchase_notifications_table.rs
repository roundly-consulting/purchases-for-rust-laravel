//! The audit log: every verified notification as a replayable snapshot.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("purchase_notifications", |table| {
            table.id();
            table.string("provider").index();
            table.string("type").nullable().index();
            table.boolean("signature_verified").default("0");
            table.jsonb("payload");
            table.timestamp("processed_at").nullable().index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
