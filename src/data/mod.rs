//! The recording inputs and outputs (the PHP `DataTransferObjects`).

mod stripe;

pub use stripe::*;

use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::enums::Status;
use crate::models::{Purchase, PurchaseNotification, PurchaseRefund, Subscription};
use crate::result::{ProviderResult, ResultItem};

/// A purchase to record. `owner` links a purchase that has no owner yet; an owner already
/// linked is never replaced.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordPurchase {
    /// The provider.
    pub provider: String,
    /// The provider's purchase id.
    pub provider_id: String,
    /// The status.
    pub status: Status,
    /// The transaction.
    pub transaction_id: Option<String>,
    /// The price (a `None` leaves a stored price alone).
    pub price: Option<Money>,
    /// The line items (none leaves stored items alone).
    pub items: Vec<ResultItem>,
    /// The provider's payload.
    pub meta: Map<String, Value>,
    /// The provider time of the event.
    pub occurred_at: Option<Timestamp>,
    /// The owner to link.
    pub owner: Option<ModelRef>,
}

impl RecordPurchase {
    /// The input a result describes.
    #[must_use]
    pub fn from_result(result: &ProviderResult, owner: Option<ModelRef>) -> Self {
        Self {
            provider: result.provider.clone(),
            provider_id: result.provider_id.clone(),
            status: result.status,
            transaction_id: result.transaction_id.clone(),
            price: result.price.clone(),
            items: result.items.clone(),
            meta: result.raw.clone(),
            occurred_at: result.occurred_at,
            owner,
        }
    }
}

/// A refund or chargeback to record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordRefund {
    /// The provider.
    pub provider: String,
    /// The provider's refund id.
    pub provider_id: String,
    /// Whether it is a chargeback.
    pub chargeback: bool,
    /// The refunded transaction.
    pub transaction_id: Option<String>,
    /// Why.
    pub reason: Option<String>,
    /// The amount (a `None` leaves a stored amount alone).
    pub price: Option<Money>,
    /// When it was refunded.
    pub refunded_at: Option<Timestamp>,
    /// The provider's payload.
    pub meta: Map<String, Value>,
    /// `Refunded`, or `Completed` for a reversed chargeback or a partial refund.
    pub status: Status,
    /// The provider time of the event.
    pub occurred_at: Option<Timestamp>,
}

impl RecordRefund {
    /// The input a result describes.
    #[must_use]
    pub fn from_result(result: &ProviderResult) -> Self {
        Self {
            provider: result.provider.clone(),
            provider_id: result.provider_id.clone(),
            chargeback: result.chargeback,
            transaction_id: result.transaction_id.clone(),
            reason: result.refund_reason.clone(),
            price: result.price.clone(),
            refunded_at: result.ends_at.or(result.active_from).or(result.occurred_at),
            meta: result.raw.clone(),
            status: result.status,
            occurred_at: result.occurred_at,
        }
    }
}

/// A subscription to record. `name` renames it when set; a new subscription without one is
/// named after `product_id`, else its provider id. `cancel_at_period_end` is `None` when the
/// provider doesn't say (Apple, Google), which leaves the stored flag and `cancels_at` alone.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordSubscription {
    /// The provider.
    pub provider: String,
    /// The provider's subscription id.
    pub provider_id: String,
    /// The status.
    pub status: Status,
    /// The plan name.
    pub name: Option<String>,
    /// The latest transaction.
    pub transaction_id: Option<String>,
    /// The price (a `None` leaves a stored price alone).
    pub price: Option<Money>,
    /// The period's start.
    pub active_from: Option<Timestamp>,
    /// When the trial ends.
    pub trial_ends_at: Option<Timestamp>,
    /// The period's end.
    pub ends_at: Option<Timestamp>,
    /// The line items (none leaves stored items alone).
    pub items: Vec<ResultItem>,
    /// The provider's payload.
    pub meta: Map<String, Value>,
    /// The provider time of the event.
    pub occurred_at: Option<Timestamp>,
    /// The product.
    pub product_id: Option<String>,
    /// Whether it cancels at the period's end.
    pub cancel_at_period_end: Option<bool>,
    /// The owner to link.
    pub owner: Option<ModelRef>,
    /// When a scheduled cancellation takes effect.
    pub cancels_at: Option<Timestamp>,
}

impl RecordSubscription {
    /// The input a result describes.
    #[must_use]
    pub fn from_result(result: &ProviderResult, owner: Option<ModelRef>) -> Self {
        Self {
            provider: result.provider.clone(),
            provider_id: result.provider_id.clone(),
            status: result.status,
            name: result.name.clone(),
            transaction_id: result.transaction_id.clone(),
            price: result.price.clone(),
            active_from: result.active_from,
            trial_ends_at: result.trial_ends_at,
            ends_at: result.ends_at,
            items: result.items.clone(),
            meta: result.raw.clone(),
            occurred_at: result.occurred_at,
            product_id: result.product_id.clone(),
            cancel_at_period_end: result.cancel_at_period_end,
            owner,
            cancels_at: result.cancels_at,
        }
    }
}

/// What recording a purchase did.
#[derive(Debug, Clone)]
pub struct RecordedPurchase {
    /// The row.
    pub purchase: Purchase,
    /// Whether this recording created it.
    pub created: bool,
    /// Whether its status changed (or it was created).
    pub status_changed: bool,
}

/// What recording a subscription did.
#[derive(Debug, Clone)]
pub struct RecordedSubscription {
    /// The row.
    pub subscription: Subscription,
    /// Whether this recording created it.
    pub created: bool,
    /// The status before, when this recording changed it.
    pub previous_status: Option<Status>,
    /// Whether the period end moved.
    pub ends_at_changed: bool,
    /// Whether an existing set of items changed what it bills.
    pub items_changed: bool,
}

impl RecordedSubscription {
    /// Whether the status changed (or it was created).
    #[must_use]
    pub fn status_changed(&self) -> bool {
        self.created || self.previous_status.is_some()
    }
}

/// What recording a refund did.
#[derive(Debug, Clone)]
pub struct RecordedRefund {
    /// The row.
    pub refund: PurchaseRefund,
    /// Whether this recording created it.
    pub created: bool,
    /// Whether its amount or chargeback flag changed.
    pub amount_changed: bool,
    /// The refunded purchase, when found.
    pub purchase: Option<Purchase>,
    /// Whether this recording moved the purchase's status.
    pub purchase_status_changed: bool,
}

/// What handling, syncing or replaying a result recorded (the PHP twin returns the model).
#[derive(Debug, Clone)]
pub enum Recorded {
    /// A purchase.
    Purchase(Purchase),
    /// A subscription.
    Subscription(Subscription),
    /// A refund or chargeback.
    Refund(PurchaseRefund),
    /// An audited notification (informational, queued, or a repeat).
    Notification(PurchaseNotification),
    /// A result nothing stored: auditing is off and it was queued or informational (the PHP
    /// twin's unsaved transient notification).
    Transient(ProviderResult),
}

impl Recorded {
    /// The purchase, when one was recorded.
    #[must_use]
    pub fn purchase(&self) -> Option<&Purchase> {
        match self {
            Self::Purchase(purchase) => Some(purchase),
            _ => None,
        }
    }

    /// The subscription, when one was recorded.
    #[must_use]
    pub fn subscription(&self) -> Option<&Subscription> {
        match self {
            Self::Subscription(subscription) => Some(subscription),
            _ => None,
        }
    }

    /// The refund, when one was recorded.
    #[must_use]
    pub fn refund(&self) -> Option<&PurchaseRefund> {
        match self {
            Self::Refund(refund) => Some(refund),
            _ => None,
        }
    }

    /// The notification, when the audit row was returned.
    #[must_use]
    pub fn notification(&self) -> Option<&PurchaseNotification> {
        match self {
            Self::Notification(notification) => Some(notification),
            _ => None,
        }
    }
}
