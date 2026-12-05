//! The package's closed sets, with the PHP twin's stored values.

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where a purchase, subscription or refund stands (the `status` column).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Not yet seen by the provider.
    #[default]
    New,
    /// Waiting on the customer or the provider.
    Pending,
    /// In progress, or an informational notification.
    Processing,
    /// Paid, active.
    Completed,
    /// The payment failed, or the subscription expired.
    Failed,
    /// Canceled.
    Canceled,
    /// A billing-retry grace period: access continues while the store retries (`in_grace`).
    InGrace,
    /// An account hold: access stops while the store retries.
    OnHold,
    /// Refunded or revoked.
    Refunded,
}

impl Status {
    /// Every status, in the PHP declaration order.
    pub const ALL: [Self; 9] = [
        Self::New,
        Self::Pending,
        Self::Processing,
        Self::Completed,
        Self::Failed,
        Self::Canceled,
        Self::InGrace,
        Self::OnHold,
        Self::Refunded,
    ];

    /// The stored value (`new`, …, `in_grace`, `on_hold`, `refunded`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Pending => "pending",
            Self::Processing => "processing",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::InGrace => "in_grace",
            Self::OnHold => "on_hold",
            Self::Refunded => "refunded",
        }
    }

    /// The status a stored value names (PHP `tryFrom`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == value)
    }

    /// Whether the customer should still hold the entitlement: completed, or in a grace
    /// period.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Completed | Self::InGrace)
    }
}

/// What kind of thing a provider result records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultType {
    /// A one-off purchase.
    Purchase,
    /// A subscription.
    Subscription,
    /// A refund or chargeback.
    Refund,
    /// An informational notification: audited, never applied.
    Notification,
    /// An event the provider maps to nothing.
    Unknown,
}

impl ResultType {
    /// Every type, in the PHP declaration order.
    pub const ALL: [Self; 5] = [
        Self::Purchase,
        Self::Subscription,
        Self::Refund,
        Self::Notification,
        Self::Unknown,
    ];

    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "purchase",
            Self::Subscription => "subscription",
            Self::Refund => "refund",
            Self::Notification => "notification",
            Self::Unknown => "unknown",
        }
    }

    /// The type a stored value names (PHP `tryFrom`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

/// Where an audited notification came from (the snapshot's `origin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationOrigin {
    /// A store notification the package verified itself.
    #[default]
    Provider,
    /// A result the host handed to `sync()`; nothing was verified.
    Host,
}

impl NotificationOrigin {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Host => "host",
        }
    }

    /// The origin a stored value names.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "provider" => Some(Self::Provider),
            "host" => Some(Self::Host),
            _ => None,
        }
    }
}

/// What an event announces beyond the state it records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    /// A trial ends soon (Stripe `customer.subscription.trial_will_end`).
    TrialWillEnd,
    /// A payment waits for the customer (Stripe `invoice.payment_action_required`).
    PaymentActionRequired,
    /// A setup Checkout collected a payment method.
    PaymentMethodCollected,
}

impl Signal {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TrialWillEnd => "trial_will_end",
            Self::PaymentActionRequired => "payment_action_required",
            Self::PaymentMethodCollected => "payment_method_collected",
        }
    }

    /// The signal a stored value names.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::TrialWillEnd,
            Self::PaymentActionRequired,
            Self::PaymentMethodCollected,
        ]
        .into_iter()
        .find(|signal| signal.as_str() == value)
    }
}
