//! Records a purchase result (the PHP `RecordPurchaseAction`).

use serde_json::Value;

use super::{create_or_first, transaction};
use crate::data::{RecordPurchase, RecordedPurchase};
use crate::error::Result;
use crate::event_order;
use crate::models::{Purchase, PurchaseItem, owner_key, write_money};

/// Upserts the purchase by `(provider, provider_id)` under a row lock: an older event never
/// overwrites a newer one, a refund is final unless something newer reverses it, and an owner
/// already linked is never replaced.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordPurchaseRow;

impl RecordPurchaseRow {
    pub(crate) async fn execute(&self, data: RecordPurchase) -> Result<RecordedPurchase> {
        Box::pin(transaction(async move || Box::pin(record(&data)).await)).await
    }
}

fn keys(data: &RecordPurchase) -> laravel::db::Condition {
    Purchase::provider.eq(Some(data.provider.clone())) & Purchase::provider_id.eq(Some(data.provider_id.clone()))
}

async fn record(data: &RecordPurchase) -> Result<RecordedPurchase> {
    let locked = Purchase::query().filter(keys(data)).lock_for_update().first().await?;
    let (mut purchase, created) = if let Some(purchase) = locked {
        (purchase, false)
    } else {
        let (amount, currency) = write_money("price", data.price.as_ref())?;
        let owner = match &data.owner {
            Some(owner) => Some((owner.kind.clone(), owner_key(owner)?)),
            None => None,
        };
        let insert = async || {
            Purchase::create()
                .provider(Some(data.provider.clone()))
                .provider_id(Some(data.provider_id.clone()))
                .status(data.status)
                .transaction_id(data.transaction_id.clone())
                .meta(Some(Value::Object(data.meta.clone())))
                .last_event_at(event_order::latest(None, data.occurred_at))
                .price(amount)
                .price_currency(currency)
                .owner_type(owner.as_ref().map(|(kind, _)| kind.clone()))
                .owner_id(owner.map(|(_, id)| id))
                .await
        };
        create_or_first(insert, || {
            Purchase::query().filter(keys(data)).lock_for_update().first()
        })
        .await?
    };
    let mut status_changed = created;
    if !created {
        if !event_order::permits(
            purchase.last_event_at,
            Some(purchase.status),
            data.occurred_at,
            data.status,
        ) {
            return Ok(RecordedPurchase {
                purchase,
                created,
                status_changed: false,
            });
        }
        status_changed = purchase.status != data.status;
        let applied = purchase.last_event_at;
        let unowned = purchase.owner_type.is_none();
        let mut update = purchase
            .update()
            .status(data.status)
            .transaction_id(data.transaction_id.clone())
            .meta(Some(Value::Object(data.meta.clone())))
            .last_event_at(event_order::latest(applied, data.occurred_at));
        if data.price.is_some() {
            let (amount, currency) = write_money("price", data.price.as_ref())?;
            update = update.price(amount).price_currency(currency);
        }
        if let Some(owner) = &data.owner
            && unowned
        {
            update = update
                .owner_type(Some(owner.kind.clone()))
                .owner_id(Some(owner_key(owner)?));
        }
        update.await?;
    }
    sync_items(&purchase, data).await?;
    purchase.refresh().await?;
    Ok(RecordedPurchase {
        purchase,
        created,
        status_changed,
    })
}

/// A result with items replaces the stored ones (soft-deleted); one without leaves them.
async fn sync_items(purchase: &Purchase, data: &RecordPurchase) -> Result<()> {
    if data.items.is_empty() {
        return Ok(());
    }
    PurchaseItem::query()
        .filter(PurchaseItem::not_trashed())
        .filter(PurchaseItem::purchase_id.eq(purchase.id))
        .update()
        .deleted_at(Some(crate::time::now()))
        .await?;
    for item in &data.items {
        let (amount, currency) = write_money("price", item.price.as_ref())?;
        PurchaseItem::create()
            .purchase_id(purchase.id)
            .provider_id(item.provider_id.clone())
            .name(item.name.clone())
            .quantity(item.quantity)
            .price(amount)
            .price_currency(currency)
            .await?;
    }
    Ok(())
}
