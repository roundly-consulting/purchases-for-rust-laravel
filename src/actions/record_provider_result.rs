//! Records a provider result and fires its lifecycle events (the PHP
//! `RecordProviderResultAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use super::stripe::SetStripeDefaultPaymentMethod;
use super::{RecordPurchaseRow, RecordRefundRow, RecordSubscriptionRow};
use crate::billing;
use crate::contract::PurchasesApi;
use crate::data::{RecordPurchase, RecordRefund, RecordSubscription, Recorded};
use crate::enums::{ResultType, Signal, Status};
use crate::error::Result;
use crate::events::{
    ChargebackReceived, DefaultPaymentMethodUpdated, PaymentActionRequired, PurchaseCompleted, PurchaseFailed,
    PurchaseRecorded, PurchaseRefunded, SubscriptionCanceled, SubscriptionExpired, SubscriptionInGracePeriod,
    SubscriptionOnHold, SubscriptionRenewed, SubscriptionResumed, SubscriptionStarted, SubscriptionTrialWillEnd,
    SubscriptionUpdated,
};
use crate::models::{Purchase, PurchaseRefund, Subscription};
use crate::result::ProviderResult;

/// Routes a result to its recorder and dispatches the events the change warrants. `owner` links
/// an unowned row; without it the owner of the billing customer the result names is used.
/// `signals` off (a replay of an already processed notification) skips the one-time signals.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordProviderResult;

impl RecordProviderResult {
    pub(crate) async fn execute(
        &self,
        result: &ProviderResult,
        owner: Option<ModelRef>,
        signals: bool,
    ) -> Result<Option<Recorded>> {
        Ok(Some(match result.kind {
            ResultType::Refund => Recorded::Refund(Box::pin(refund(result)).await?),
            ResultType::Purchase => Recorded::Purchase(Box::pin(purchase(result, owner)).await?),
            ResultType::Subscription => Recorded::Subscription(Box::pin(subscription(result, owner, signals)).await?),
            ResultType::Notification | ResultType::Unknown => {
                Box::pin(notification(result, owner, signals)).await?;
                return Ok(None);
            }
        }))
    }
}

async fn owner_of(result: &ProviderResult, owner: Option<ModelRef>) -> Result<Option<ModelRef>> {
    if owner.is_some() {
        return Ok(owner);
    }
    match &result.customer_id {
        Some(customer) => billing::customers().await.owner(&result.provider, customer).await,
        None => Ok(None),
    }
}

async fn notification(result: &ProviderResult, owner: Option<ModelRef>, signals: bool) -> Result<()> {
    if !signals {
        return Ok(());
    }
    match result.signal {
        Some(Signal::PaymentMethodCollected) => {
            let payment_method = if result.provider == "stripe" {
                SetStripeDefaultPaymentMethod.execute(result).await?
            } else {
                None
            };
            let (Some(customer), Some(payment_method)) = (result.customer_id.clone(), payment_method) else {
                return Ok(());
            };
            DefaultPaymentMethodUpdated {
                result: result.clone(),
                customer_id: customer,
                payment_method_id: payment_method,
                owner: owner_of(result, owner).await?,
            }
            .dispatch()
            .await?;
        }
        Some(Signal::PaymentActionRequired) => {
            let subscription = match &result.subscription_id {
                Some(id) => {
                    Subscription::query()
                        .filter(Subscription::not_trashed())
                        .filter(Subscription::for_provider(&result.provider))
                        .filter(Subscription::by_provider_id(id))
                        .first()
                        .await?
                }
                None => None,
            };
            let owner = match owner.or_else(|| subscription.as_ref().and_then(Subscription::owner)) {
                Some(owner) => Some(owner),
                None => owner_of(result, None).await?,
            };
            let action_url = match result.raw.get("hosted_invoice_url") {
                Some(Value::String(url)) if !url.is_empty() => Some(url.clone()),
                _ => None,
            };
            PaymentActionRequired {
                result: result.clone(),
                subscription,
                owner,
                action_url,
            }
            .dispatch()
            .await?;
        }
        _ => {}
    }
    Ok(())
}

async fn purchase(result: &ProviderResult, owner: Option<ModelRef>) -> Result<Purchase> {
    let owner = owner_of(result, owner).await?;
    let recorded = RecordPurchaseRow
        .execute(RecordPurchase::from_result(result, owner))
        .await?;
    let purchase = recorded.purchase;
    PurchaseRecorded {
        purchase: purchase.clone(),
        result: result.clone(),
    }
    .dispatch()
    .await?;
    if purchase.is_trashed() || !recorded.status_changed {
        return Ok(purchase);
    }
    match result.status {
        Status::Completed => {
            PurchaseCompleted {
                purchase: purchase.clone(),
                result: result.clone(),
            }
            .dispatch()
            .await?;
        }
        Status::Failed | Status::Canceled => {
            PurchaseFailed {
                purchase: purchase.clone(),
                result: result.clone(),
            }
            .dispatch()
            .await?;
        }
        _ => {}
    }
    Ok(purchase)
}

async fn subscription(result: &ProviderResult, owner: Option<ModelRef>, signals: bool) -> Result<Subscription> {
    let owner = owner_of(result, owner).await?;
    let recorded = RecordSubscriptionRow
        .execute(RecordSubscription::from_result(result, owner))
        .await?;
    let subscription = recorded.subscription.clone();
    if subscription.is_trashed() {
        return Ok(subscription);
    }
    let changed = recorded.status_changed();
    let first = matches!(recorded.previous_status, Some(Status::New | Status::Pending));
    let pair = || (subscription.clone(), result.clone());
    match result.status {
        Status::Completed => {
            if recorded.created || first {
                let (subscription, result) = pair();
                let started = SubscriptionStarted { subscription, result };
                // Straight to the bound API, not through a listener: a faked event dispatcher
                // skips listeners, and the fake must still see the start (PHP reads
                // `Event::fake()`'s dispatched list).
                if let Ok(api) = laravel::resolve::<dyn PurchasesApi>().await {
                    api.observe_started(&started);
                }
                started.dispatch().await?;
            } else if changed || recorded.ends_at_changed {
                let (subscription, result) = pair();
                SubscriptionRenewed { subscription, result }.dispatch().await?;
            }
        }
        Status::InGrace if changed => {
            let (subscription, result) = pair();
            SubscriptionInGracePeriod { subscription, result }.dispatch().await?;
        }
        Status::OnHold if changed => {
            let (subscription, result) = pair();
            SubscriptionOnHold { subscription, result }.dispatch().await?;
        }
        Status::Canceled if changed => {
            let (subscription, result) = pair();
            SubscriptionCanceled { subscription, result }.dispatch().await?;
        }
        Status::Failed if changed => {
            let (subscription, result) = pair();
            SubscriptionExpired { subscription, result }.dispatch().await?;
        }
        _ => {}
    }
    if result.status == Status::Completed && recorded.previous_status == Some(Status::OnHold) {
        let (subscription, result) = pair();
        SubscriptionResumed { subscription, result }.dispatch().await?;
    }
    if signals && result.signal == Some(Signal::TrialWillEnd) {
        let (subscription, result) = pair();
        SubscriptionTrialWillEnd { subscription, result }.dispatch().await?;
    }
    if recorded.items_changed && !recorded.created {
        let (subscription, result) = pair();
        SubscriptionUpdated { subscription, result }.dispatch().await?;
    }
    Ok(subscription)
}

async fn refund(result: &ProviderResult) -> Result<PurchaseRefund> {
    let recorded = RecordRefundRow.execute(RecordRefund::from_result(result)).await?;
    let refund = recorded.refund;
    if refund.is_trashed() {
        return Ok(refund);
    }
    if result.chargeback && result.status == Status::Completed {
        if let Some(purchase) = recorded.purchase
            && !purchase.is_trashed()
            && recorded.purchase_status_changed
        {
            PurchaseCompleted {
                purchase,
                result: result.clone(),
            }
            .dispatch()
            .await?;
        }
        return Ok(refund);
    }
    if !recorded.created && !recorded.amount_changed {
        return Ok(refund);
    }
    if refund.chargeback {
        let owner = match owner_of(result, None).await? {
            Some(owner) => Some(owner),
            None => purchase_owner(&refund, recorded.purchase.as_ref()).await?,
        };
        ChargebackReceived {
            refund: refund.clone(),
            result: result.clone(),
            owner,
        }
        .dispatch()
        .await?;
    } else {
        PurchaseRefunded {
            refund: refund.clone(),
            result: result.clone(),
        }
        .dispatch()
        .await?;
    }
    Ok(refund)
}

/// The owner of the refunded purchase (a live one only).
async fn purchase_owner(refund: &PurchaseRefund, found: Option<&Purchase>) -> Result<Option<ModelRef>> {
    if refund.purchase_id.is_none() {
        return Ok(None);
    }
    let purchase = match found {
        Some(purchase) if Some(purchase.id) == refund.purchase_id => Some(purchase.clone()),
        _ => refund.purchase().await?,
    };
    Ok(purchase
        .filter(|purchase| !purchase.is_trashed())
        .and_then(|purchase| purchase.owner()))
}
