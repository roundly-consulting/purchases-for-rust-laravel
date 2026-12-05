//! The package's events, with the PHP twin's names and payloads. Owners travel as `{type, id}`
//! references ([`ModelRef`]), never as type paths.
//!
//! Every event runs its listeners when it is dispatched, inside the recording transaction's
//! caller, as the PHP twin's plain `Dispatchable` events do.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::models::{Purchase, PurchaseRefund, Subscription};
use crate::result::ProviderResult;

/// A purchase result was recorded (on every recording).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct PurchaseRecorded {
    /// The purchase.
    pub purchase: Purchase,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A purchase became completed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct PurchaseCompleted {
    /// The purchase.
    pub purchase: Purchase,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A purchase failed or was canceled.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct PurchaseFailed {
    /// The purchase.
    pub purchase: Purchase,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A refund was recorded, or its amount changed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct PurchaseRefunded {
    /// The refund.
    pub refund: PurchaseRefund,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A chargeback (a dispute that took the funds) was recorded, or its amount changed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct ChargebackReceived {
    /// The chargeback.
    pub refund: PurchaseRefund,
    /// The result recorded.
    pub result: ProviderResult,
    /// The customer's owner, else the disputed purchase's.
    pub owner: Option<ModelRef>,
}

/// A setup Checkout collected a payment method and it became the customer's default.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct DefaultPaymentMethodUpdated {
    /// The result recorded.
    pub result: ProviderResult,
    /// The Stripe customer.
    pub customer_id: String,
    /// The new default payment method.
    pub payment_method_id: String,
    /// The customer's owner.
    pub owner: Option<ModelRef>,
}

/// A subscription invoice needs the customer to act (3-D Secure, a mandate).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct PaymentActionRequired {
    /// The result recorded.
    pub result: ProviderResult,
    /// The subscription the invoice bills, when recorded.
    pub subscription: Option<Subscription>,
    /// The owner.
    pub owner: Option<ModelRef>,
    /// Where the customer completes the payment (the hosted invoice).
    pub action_url: Option<String>,
}

/// A subscription canceled (a status change).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionCanceled {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription expired or failed for good.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionExpired {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription entered a billing-retry grace period (access kept).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionInGracePeriod {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription went on hold (access stops while the store retries).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionOnHold {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription renewed: its status or period end moved forward.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionRenewed {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription came back from hold.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionResumed {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription started: recorded completed for the first time.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionStarted {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription has a trial ending soon (Stripe's three-day notice).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionTrialWillEnd {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}

/// A subscription changed what it bills: an item, quantity or price.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubscriptionUpdated {
    /// The subscription.
    pub subscription: Subscription,
    /// The result recorded.
    pub result: ProviderResult,
}
