//! Stripe's closed sets, with the PHP twin's wire values.

use serde::{Deserialize, Serialize};

use crate::enums::{ResultType, Status};

macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$variant_meta:meta])* $variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$variant_meta])* #[serde(rename = $value)] $variant),+
        }

        impl $name {
            /// Every value, in the PHP declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The wire value.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }

            /// The value `value` names (PHP `tryFrom`).
            #[must_use]
            pub fn parse(value: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|known| known.as_str() == value)
            }
        }
    };
}

pub(crate) use wire_enum;

wire_enum! {
    /// The Stripe webhook event types the package understands; any other is `Unknown`.
    EventType {
        /// `payment_intent.succeeded`.
        PaymentIntentSucceeded = "payment_intent.succeeded",
        /// `payment_intent.payment_failed`.
        PaymentIntentFailed = "payment_intent.payment_failed",
        /// `checkout.session.completed`.
        CheckoutSessionCompleted = "checkout.session.completed",
        /// `customer.subscription.created`.
        SubscriptionCreated = "customer.subscription.created",
        /// `customer.subscription.updated`.
        SubscriptionUpdated = "customer.subscription.updated",
        /// `customer.subscription.deleted`.
        SubscriptionDeleted = "customer.subscription.deleted",
        /// `customer.subscription.paused`.
        SubscriptionPaused = "customer.subscription.paused",
        /// `customer.subscription.resumed`.
        SubscriptionResumed = "customer.subscription.resumed",
        /// `customer.subscription.trial_will_end`.
        SubscriptionTrialWillEnd = "customer.subscription.trial_will_end",
        /// `invoice.paid`.
        InvoicePaid = "invoice.paid",
        /// `invoice.payment_failed`.
        InvoicePaymentFailed = "invoice.payment_failed",
        /// `invoice.payment_action_required`.
        InvoicePaymentActionRequired = "invoice.payment_action_required",
        /// `charge.refunded`.
        ChargeRefunded = "charge.refunded",
        /// `charge.dispute.created`.
        ChargeDisputeCreated = "charge.dispute.created",
        /// `charge.dispute.closed`.
        ChargeDisputeClosed = "charge.dispute.closed",
        /// `charge.dispute.updated`.
        ChargeDisputeUpdated = "charge.dispute.updated",
        /// Any other event.
        Unknown = "unknown",
    }
}

impl EventType {
    /// The type `name` names, `Unknown` for any other.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        Self::parse(name).unwrap_or(Self::Unknown)
    }

    /// What the event records.
    #[must_use]
    pub const fn result_type(self) -> ResultType {
        match self {
            Self::SubscriptionCreated
            | Self::SubscriptionUpdated
            | Self::SubscriptionDeleted
            | Self::SubscriptionPaused
            | Self::SubscriptionResumed
            | Self::SubscriptionTrialWillEnd => ResultType::Subscription,
            Self::ChargeRefunded
            | Self::ChargeDisputeCreated
            | Self::ChargeDisputeClosed
            | Self::ChargeDisputeUpdated => ResultType::Refund,
            Self::PaymentIntentSucceeded
            | Self::PaymentIntentFailed
            | Self::CheckoutSessionCompleted
            | Self::InvoicePaid
            | Self::InvoicePaymentFailed => ResultType::Purchase,
            Self::InvoicePaymentActionRequired => ResultType::Notification,
            Self::Unknown => ResultType::Unknown,
        }
    }

    /// Whether it is a dispute (a chargeback) rather than a voluntary refund.
    #[must_use]
    pub const fn is_chargeback(self) -> bool {
        matches!(
            self,
            Self::ChargeDisputeCreated | Self::ChargeDisputeClosed | Self::ChargeDisputeUpdated
        )
    }
}

wire_enum! {
    /// A Stripe subscription's `status`.
    SubscriptionStatus {
        /// `trialing`.
        Trialing = "trialing",
        /// `active`.
        Active = "active",
        /// `incomplete`.
        Incomplete = "incomplete",
        /// `incomplete_expired`.
        IncompleteExpired = "incomplete_expired",
        /// `past_due`.
        PastDue = "past_due",
        /// `canceled`.
        Canceled = "canceled",
        /// `unpaid`.
        Unpaid = "unpaid",
        /// `paused`.
        Paused = "paused",
    }
}

impl SubscriptionStatus {
    /// The package status it maps to.
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::Trialing | Self::Active => Status::Completed,
            Self::PastDue => Status::InGrace,
            Self::Incomplete => Status::Pending,
            Self::Paused | Self::Unpaid => Status::OnHold,
            Self::Canceled | Self::IncompleteExpired => Status::Canceled,
        }
    }
}

wire_enum! {
    /// A Stripe payment intent's `status`.
    PaymentIntentStatus {
        /// `requires_payment_method`.
        RequiresPaymentMethod = "requires_payment_method",
        /// `requires_confirmation`.
        RequiresConfirmation = "requires_confirmation",
        /// `requires_action`.
        RequiresAction = "requires_action",
        /// `processing`.
        Processing = "processing",
        /// `requires_capture`.
        RequiresCapture = "requires_capture",
        /// `canceled`.
        Canceled = "canceled",
        /// `succeeded`.
        Succeeded = "succeeded",
    }
}

impl PaymentIntentStatus {
    /// The package status it maps to.
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::Succeeded => Status::Completed,
            Self::Canceled => Status::Canceled,
            Self::Processing | Self::RequiresCapture => Status::Processing,
            Self::RequiresPaymentMethod | Self::RequiresConfirmation | Self::RequiresAction => Status::Pending,
        }
    }
}

wire_enum! {
    /// How Stripe bills a subscription (`billing_mode[type]`).
    BillingMode {
        /// `classic`.
        Classic = "classic",
        /// `flexible`.
        Flexible = "flexible",
    }
}

impl BillingMode {
    /// The first API version that knows `billing_mode`.
    pub const MINIMUM_API_VERSION: &'static str = "2025-06-30.basil";
}

wire_enum! {
    /// What a trial that ends without a payment method does
    /// (`trial_settings[end_behavior][missing_payment_method]`).
    MissingPaymentMethod {
        /// `cancel`.
        Cancel = "cancel",
        /// `pause`.
        Pause = "pause",
        /// `create_invoice`.
        CreateInvoice = "create_invoice",
    }
}

wire_enum! {
    /// How a subscription is paid (`collection_method`).
    CollectionMethod {
        /// `charge_automatically`.
        ChargeAutomatically = "charge_automatically",
        /// `send_invoice`.
        SendInvoice = "send_invoice",
    }
}

wire_enum! {
    /// How a usage meter aggregates its events (`default_aggregation[formula]`).
    MeterAggregation {
        /// `count`.
        Count = "count",
        /// `sum`.
        Sum = "sum",
        /// `last`.
        Last = "last",
    }
}

wire_enum! {
    /// A scheduled cancellation at a period end (`cancel_at`).
    CancelAt {
        /// `max_period_end`.
        MaxPeriodEnd = "max_period_end",
        /// `min_period_end`.
        MinPeriodEnd = "min_period_end",
    }
}

wire_enum! {
    /// How a subscription change is prorated (`proration_behavior`).
    #[derive(Default)]
    ProrationBehavior {
        /// `create_prorations` (the default).
        #[default]
        CreateProrations = "create_prorations",
        /// `always_invoice`.
        AlwaysInvoice = "always_invoice",
        /// `none`.
        None = "none",
    }
}

wire_enum! {
    /// When Checkout collects a payment method (`payment_method_collection`).
    PaymentMethodCollection {
        /// `always`.
        Always = "always",
        /// `if_required`.
        IfRequired = "if_required",
    }
}

wire_enum! {
    /// Whether a subscription's first payment method becomes the default
    /// (`payment_settings[save_default_payment_method]`).
    SaveDefaultPaymentMethod {
        /// `on_subscription`.
        OnSubscription = "on_subscription",
        /// `off`.
        Off = "off",
    }
}

wire_enum! {
    /// What a subscription create or change does with a payment that needs action
    /// (`payment_behavior`).
    PaymentBehavior {
        /// `allow_incomplete`.
        AllowIncomplete = "allow_incomplete",
        /// `default_incomplete`.
        DefaultIncomplete = "default_incomplete",
        /// `error_if_incomplete`.
        ErrorIfIncomplete = "error_if_incomplete",
        /// `pending_if_incomplete`.
        PendingIfIncomplete = "pending_if_incomplete",
    }
}
