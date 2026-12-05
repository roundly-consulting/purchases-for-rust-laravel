//! Records a subscription result (the PHP `RecordSubscriptionAction`).

use std::collections::HashSet;

use serde_json::Value;

use super::{create_or_first, transaction};
use crate::data::{RecordSubscription, RecordedSubscription};
use crate::error::Result;
use crate::event_order;
use crate::models::{Subscription, SubscriptionItem, owner_key, write_money};
use crate::result::ResultItem;

/// Upserts the subscription by `(provider, provider_id)` under a row lock, with the event-order
/// rules of [`RecordPurchaseRow`](super::RecordPurchaseRow), and syncs its items by their
/// provider ids.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordSubscriptionRow;

impl RecordSubscriptionRow {
    pub(crate) async fn execute(&self, data: RecordSubscription) -> Result<RecordedSubscription> {
        Box::pin(transaction(async move || Box::pin(record(&data)).await)).await
    }
}

fn keys(data: &RecordSubscription) -> laravel::db::Condition {
    Subscription::provider.eq(Some(data.provider.clone()))
        & Subscription::provider_id.eq(Some(data.provider_id.clone()))
}

// One PHP method (`RecordSubscriptionAction::execute()`), kept whole so the two read side by side.
#[allow(clippy::too_many_lines)]
async fn record(data: &RecordSubscription) -> Result<RecordedSubscription> {
    let locked = Subscription::query()
        .filter(keys(data))
        .lock_for_update()
        .first()
        .await?;
    let (mut subscription, created) = if let Some(subscription) = locked {
        (subscription, false)
    } else {
        let (amount, currency) = write_money("price", data.price.as_ref())?;
        let owner = match &data.owner {
            Some(owner) => Some((owner.kind.clone(), owner_key(owner)?)),
            None => None,
        };
        let name = data
            .name
            .clone()
            .or_else(|| data.product_id.clone())
            .unwrap_or_else(|| data.provider_id.clone());
        let insert = async || {
            let mut create = Subscription::create()
                .provider(Some(data.provider.clone()))
                .provider_id(Some(data.provider_id.clone()))
                .name(name)
                .status(data.status)
                .meta(Some(Value::Object(data.meta.clone())))
                .last_event_at(event_order::latest(None, data.occurred_at))
                .price(amount)
                .price_currency(currency)
                .owner_type(owner.as_ref().map(|(kind, _)| kind.clone()))
                .owner_id(owner.map(|(_, id)| id));
            if let Some(id) = &data.transaction_id {
                create = create.transaction_id(Some(id.clone()));
            }
            if let Some(at) = data.active_from {
                create = create.active_from(Some(at));
            }
            if let Some(at) = data.trial_ends_at {
                create = create.trial_ends_at(Some(at));
            }
            if let Some(at) = data.ends_at {
                create = create.ends_at(Some(at));
            }
            if let Some(flag) = data.cancel_at_period_end {
                create = create.cancel_at_period_end(flag).cancels_at(data.cancels_at);
            }
            create.await
        };
        create_or_first(insert, || {
            Subscription::query().filter(keys(data)).lock_for_update().first()
        })
        .await?
    };
    let mut previous_status = None;
    let mut ends_at_changed = false;
    if !created {
        if !event_order::permits(
            subscription.last_event_at,
            Some(subscription.status),
            data.occurred_at,
            data.status,
        ) {
            return Ok(RecordedSubscription {
                subscription,
                created,
                previous_status: None,
                ends_at_changed: false,
                items_changed: false,
            });
        }
        if subscription.status != data.status {
            previous_status = Some(subscription.status);
        }
        ends_at_changed = data
            .ends_at
            .is_some_and(|at| subscription.ends_at.map(crate::time::second) != Some(crate::time::second(at)));
        let applied = subscription.last_event_at;
        let unnamed = subscription.owner_type.is_none();
        let mut update = subscription
            .update()
            .status(data.status)
            .meta(Some(Value::Object(data.meta.clone())))
            .last_event_at(event_order::latest(applied, data.occurred_at));
        if let Some(id) = &data.transaction_id {
            update = update.transaction_id(Some(id.clone()));
        }
        if let Some(name) = &data.name {
            update = update.name(name.clone());
        }
        if let Some(at) = data.active_from {
            update = update.active_from(Some(at));
        }
        if let Some(at) = data.trial_ends_at {
            update = update.trial_ends_at(Some(at));
        }
        if let Some(at) = data.ends_at {
            update = update.ends_at(Some(at));
        }
        if let Some(flag) = data.cancel_at_period_end {
            update = update.cancel_at_period_end(flag).cancels_at(data.cancels_at);
        }
        if data.price.is_some() {
            let (amount, currency) = write_money("price", data.price.as_ref())?;
            update = update.price(amount).price_currency(currency);
        }
        if let Some(owner) = &data.owner
            && unnamed
        {
            update = update
                .owner_type(Some(owner.kind.clone()))
                .owner_id(Some(owner_key(owner)?));
        }
        update.await?;
    }
    let items_changed = sync_items(&subscription, &data.items).await?;
    subscription.refresh().await?;
    Ok(RecordedSubscription {
        subscription,
        created,
        previous_status,
        ends_at_changed,
        items_changed,
    })
}

async fn live_items(subscription: &Subscription) -> Result<Vec<SubscriptionItem>> {
    Ok(SubscriptionItem::query()
        .filter(SubscriptionItem::not_trashed())
        .filter(SubscriptionItem::subscription_id.eq(subscription.id))
        .order_by(SubscriptionItem::id.asc())
        .get()
        .await?)
}

/// Whether an existing set of items changed what it bills.
async fn sync_items(subscription: &Subscription, items: &[ResultItem]) -> Result<bool> {
    if items.is_empty() {
        return Ok(false);
    }
    let existing = live_items(subscription).await?;
    let before = billing(&existing)?;
    let mut kept: HashSet<i64> = HashSet::new();
    for item in items {
        let stored = item.provider_id.as_ref().and_then(|id| {
            existing
                .iter()
                .find(|stored| stored.provider_id.as_ref() == Some(id))
                .filter(|stored| !kept.contains(&stored.id))
        });
        let (amount, currency) = write_money("price", item.price.as_ref())?;
        let quantity = if item.metered { None } else { Some(item.quantity) };
        let id = match stored {
            Some(stored) => {
                let mut stored = stored.clone();
                let mut update = stored
                    .update()
                    .provider_id(item.provider_id.clone())
                    .name(item.name.clone())
                    .price_id(item.price_id.clone())
                    .quantity(quantity);
                if item.price.is_some() {
                    update = update.price(amount).price_currency(currency);
                }
                update.await?;
                stored.id
            }
            None => {
                SubscriptionItem::create()
                    .subscription_id(subscription.id)
                    .provider_id(item.provider_id.clone())
                    .name(item.name.clone())
                    .price_id(item.price_id.clone())
                    .quantity(quantity)
                    .price(amount)
                    .price_currency(currency)
                    .await?
                    .id
            }
        };
        kept.insert(id);
    }
    for item in &existing {
        if !kept.contains(&item.id) {
            SubscriptionItem::query()
                .filter(SubscriptionItem::id.eq(item.id))
                .update()
                .deleted_at(Some(crate::time::now()))
                .await?;
        }
    }
    Ok(!existing.is_empty() && before != billing(&live_items(subscription).await?)?)
}

/// What a set of items bills: `price_id|quantity|minor|currency` per item, sorted.
fn billing(items: &[SubscriptionItem]) -> Result<Vec<String>> {
    let mut lines = Vec::with_capacity(items.len());
    for item in items {
        let price = item.price_money()?;
        lines.push(
            [
                item.price_id.clone().unwrap_or_default(),
                item.quantity.map_or_default(|quantity| quantity.to_string()),
                price.as_ref().map_or_default(money_for_rust_laravel::Money::minor),
                price
                    .as_ref()
                    .map_or_default(|price| price.currency().code().to_owned()),
            ]
            .join("|"),
        );
    }
    lines.sort();
    Ok(lines)
}
