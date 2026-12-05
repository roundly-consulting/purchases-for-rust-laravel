//! Records a refund or chargeback result (the PHP `RecordRefundAction`).

use laravel::time::Timestamp;
use serde_json::Value;

use super::{create_or_first, transaction};
use crate::data::{RecordRefund, RecordedRefund};
use crate::enums::Status;
use crate::error::Result;
use crate::event_order;
use crate::models::{Purchase, PurchaseRefund, Subscription, write_money};

/// Upserts the refund by `(provider, provider_id)` under a row lock (an older event never
/// overwrites it), then moves the refunded purchase and subscription to `refunded`, or a
/// reversed chargeback's purchase back to `completed`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordRefundRow;

impl RecordRefundRow {
    pub(crate) async fn execute(&self, data: RecordRefund) -> Result<RecordedRefund> {
        Box::pin(transaction(async move || Box::pin(record(&data)).await)).await
    }
}

fn keys(data: &RecordRefund) -> laravel::db::Condition {
    PurchaseRefund::provider.eq(Some(data.provider.clone()))
        & PurchaseRefund::provider_id.eq(Some(data.provider_id.clone()))
}

async fn record(data: &RecordRefund) -> Result<RecordedRefund> {
    let mut purchase = related_purchase(data).await?;
    let locked = PurchaseRefund::query()
        .filter(keys(data))
        .lock_for_update()
        .first()
        .await?;
    let (mut refund, created) = if let Some(refund) = locked {
        (refund, false)
    } else {
        let (amount, currency) = write_money("price", data.price.as_ref())?;
        let purchase_id = purchase.as_ref().map(|purchase| purchase.id);
        let insert = async || {
            PurchaseRefund::create()
                .provider(Some(data.provider.clone()))
                .provider_id(Some(data.provider_id.clone()))
                .purchase_id(purchase_id)
                .transaction_id(data.transaction_id.clone())
                .reason(data.reason.clone())
                .chargeback(data.chargeback)
                .refunded_at(data.refunded_at)
                .meta(Some(Value::Object(data.meta.clone())))
                .last_event_at(event_order::latest(None, data.occurred_at))
                .price(amount)
                .price_currency(currency)
                .await
        };
        create_or_first(insert, || {
            PurchaseRefund::query().filter(keys(data)).lock_for_update().first()
        })
        .await?
    };
    let mut amount_changed = false;
    if !created {
        if event_order::is_stale(refund.last_event_at, data.occurred_at) {
            return Ok(RecordedRefund {
                refund,
                created,
                amount_changed: false,
                purchase,
                purchase_status_changed: false,
            });
        }
        let (amount, currency) = write_money("price", data.price.as_ref())?;
        amount_changed = refund.chargeback != data.chargeback
            || (data.price.is_some() && !same_amount(refund.price.as_ref(), amount.as_ref()));
        let applied = refund.last_event_at;
        let mut update = refund
            .update()
            .transaction_id(data.transaction_id.clone())
            .reason(data.reason.clone())
            .chargeback(data.chargeback)
            .refunded_at(data.refunded_at)
            .meta(Some(Value::Object(data.meta.clone())))
            .last_event_at(event_order::latest(applied, data.occurred_at));
        if let Some(purchase) = &purchase {
            update = update.purchase_id(Some(purchase.id));
        }
        if data.price.is_some() {
            update = update.price(amount).price_currency(currency);
        }
        update.await?;
    }
    let mut purchase_status_changed = false;
    if data.status == Status::Refunded {
        if let Some(purchase) = purchase.as_mut() {
            purchase_status_changed = move_purchase(purchase, Status::Refunded, data.occurred_at).await?;
        }
        if let Some(mut subscription) = related_subscription(data).await? {
            move_subscription(&mut subscription, Status::Refunded, data.occurred_at).await?;
        }
    } else if data.chargeback
        && data.status == Status::Completed
        && let Some(purchase) = purchase.as_mut()
        && purchase.status == Status::Refunded
    {
        purchase_status_changed = move_purchase(purchase, Status::Completed, data.occurred_at).await?;
    }
    refund.refresh().await?;
    Ok(RecordedRefund {
        refund,
        created,
        amount_changed,
        purchase,
        purchase_status_changed,
    })
}

/// Stored amounts compared as numbers (`1999` and `1999.00` are the same).
fn same_amount(stored: Option<&laravel::numeric::Decimal>, next: Option<&laravel::numeric::Decimal>) -> bool {
    match (stored, next) {
        (Some(stored), Some(next)) => stored.normalized() == next.normalized(),
        (None, None) => true,
        _ => false,
    }
}

async fn move_purchase(purchase: &mut Purchase, status: Status, at: Option<Timestamp>) -> Result<bool> {
    if !event_order::permits(purchase.last_event_at, Some(purchase.status), at, status) {
        return Ok(false);
    }
    let changed = purchase.status != status;
    let applied = purchase.last_event_at;
    purchase
        .update()
        .status(status)
        .last_event_at(event_order::latest(applied, at))
        .await?;
    Ok(changed)
}

async fn move_subscription(subscription: &mut Subscription, status: Status, at: Option<Timestamp>) -> Result<()> {
    if !event_order::permits(subscription.last_event_at, Some(subscription.status), at, status) {
        return Ok(());
    }
    let applied = subscription.last_event_at;
    subscription
        .update()
        .status(status)
        .last_event_at(event_order::latest(applied, at))
        .await?;
    Ok(())
}

/// The subscription a refund is about: the one whose current transaction it names, else the one
/// it names by id unless that has moved to another transaction.
async fn related_subscription(data: &RecordRefund) -> Result<Option<Subscription>> {
    let provider = Subscription::provider.eq(Some(data.provider.clone()));
    if let Some(transaction) = &data.transaction_id {
        let current = Subscription::query()
            .filter(provider.clone() & Subscription::transaction_id.eq(Some(transaction.clone())))
            .lock_for_update()
            .first()
            .await?;
        if current.is_some() {
            return Ok(current);
        }
    }
    let Some(subscription) = Subscription::query()
        .filter(provider & Subscription::provider_id.eq(Some(data.provider_id.clone())))
        .lock_for_update()
        .first()
        .await?
    else {
        return Ok(None);
    };
    let same = match (&data.transaction_id, &subscription.transaction_id) {
        (Some(wanted), Some(current)) => wanted == current,
        _ => true,
    };
    Ok(same.then_some(subscription))
}

/// The refunded purchase: by transaction (its `transaction_id` or `provider_id`), else by the
/// refund's own provider id.
async fn related_purchase(data: &RecordRefund) -> Result<Option<Purchase>> {
    let provider = Purchase::provider.eq(Some(data.provider.clone()));
    if let Some(transaction) = &data.transaction_id {
        let matched = Purchase::query()
            .filter(
                provider.clone()
                    & (Purchase::transaction_id.eq(Some(transaction.clone()))
                        | Purchase::provider_id.eq(Some(transaction.clone()))),
            )
            .lock_for_update()
            .first()
            .await?;
        if matched.is_some() {
            return Ok(matched);
        }
    }
    Ok(Purchase::query()
        .filter(provider & Purchase::provider_id.eq(Some(data.provider_id.clone())))
        .lock_for_update()
        .first()
        .await?)
}
