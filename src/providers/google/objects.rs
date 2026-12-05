//! Google Play's objects as the package reads them (the PHP `Providers\Google\ValueObjects` and
//! enums).

use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use serde_json::{Map, Value};

use super::money::from_money;
use crate::data_set::DataSet;
use crate::enums::Status;
use crate::providers::stripe::objects::text;
use crate::time;

fn int_enum(data: &mut DataSet, key: &str) -> Option<i64> {
    data.scalar(key)?.int_case()
}

/// An RTDN subscription notification type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotificationType {
    /// 1.
    Recovered,
    /// 2.
    Renewed,
    /// 3: auto-renew turned off, the paid period still runs.
    Canceled,
    /// 4.
    Purchased,
    /// 5.
    OnHold,
    /// 6.
    InGracePeriod,
    /// 7.
    Restarted,
    /// 8.
    PriceChangeConfirmed,
    /// 9.
    Deferred,
    /// 10.
    Paused,
    /// 11.
    PauseScheduleChanged,
    /// 12.
    Revoked,
    /// 13.
    Expired,
    /// 17.
    ItemsChanged,
    /// 18.
    CancellationScheduled,
    /// 19.
    PriceChangeUpdated,
    /// 20.
    PendingPurchaseCanceled,
    /// 22.
    PriceStepUpConsentUpdated,
}

impl NotificationType {
    /// The type Google's number names.
    #[must_use]
    pub const fn from_int(value: i64) -> Option<Self> {
        Some(match value {
            1 => Self::Recovered,
            2 => Self::Renewed,
            3 => Self::Canceled,
            4 => Self::Purchased,
            5 => Self::OnHold,
            6 => Self::InGracePeriod,
            7 => Self::Restarted,
            8 => Self::PriceChangeConfirmed,
            9 => Self::Deferred,
            10 => Self::Paused,
            11 => Self::PauseScheduleChanged,
            12 => Self::Revoked,
            13 => Self::Expired,
            17 => Self::ItemsChanged,
            18 => Self::CancellationScheduled,
            19 => Self::PriceChangeUpdated,
            20 => Self::PendingPurchaseCanceled,
            22 => Self::PriceStepUpConsentUpdated,
            _ => return None,
        })
    }

    /// The PHP case name (`SUBSCRIPTION_REVOKED`'s is `Revoked`), the refund reason it records.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Recovered => "Recovered",
            Self::Renewed => "Renewed",
            Self::Canceled => "Canceled",
            Self::Purchased => "Purchased",
            Self::OnHold => "OnHold",
            Self::InGracePeriod => "InGracePeriod",
            Self::Restarted => "Restarted",
            Self::PriceChangeConfirmed => "PriceChangeConfirmed",
            Self::Deferred => "Deferred",
            Self::Paused => "Paused",
            Self::PauseScheduleChanged => "PauseScheduleChanged",
            Self::Revoked => "Revoked",
            Self::Expired => "Expired",
            Self::ItemsChanged => "ItemsChanged",
            Self::CancellationScheduled => "CancellationScheduled",
            Self::PriceChangeUpdated => "PriceChangeUpdated",
            Self::PendingPurchaseCanceled => "PendingPurchaseCanceled",
            Self::PriceStepUpConsentUpdated => "PriceStepUpConsentUpdated",
        }
    }

    /// The package status it maps to.
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::Recovered | Self::Renewed | Self::Purchased | Self::Restarted | Self::Canceled => Status::Completed,
            Self::InGracePeriod => Status::InGrace,
            Self::OnHold | Self::Paused => Status::OnHold,
            Self::PendingPurchaseCanceled => Status::Canceled,
            Self::Revoked => Status::Refunded,
            Self::Expired => Status::Failed,
            Self::Deferred
            | Self::PriceChangeConfirmed
            | Self::PauseScheduleChanged
            | Self::ItemsChanged
            | Self::CancellationScheduled
            | Self::PriceChangeUpdated
            | Self::PriceStepUpConsentUpdated => Status::Processing,
        }
    }

    /// Whether it only reports something, without changing what the customer holds.
    #[must_use]
    pub const fn is_informational(self) -> bool {
        matches!(
            self,
            Self::Deferred
                | Self::PriceChangeConfirmed
                | Self::PauseScheduleChanged
                | Self::ItemsChanged
                | Self::CancellationScheduled
                | Self::PriceChangeUpdated
                | Self::PriceStepUpConsentUpdated
        )
    }

    /// Whether it revokes a purchase.
    #[must_use]
    pub const fn is_refund(self) -> bool {
        matches!(self, Self::Revoked)
    }
}

/// A subscriptionsv2 `subscriptionState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SubscriptionState {
    /// `SUBSCRIPTION_STATE_UNSPECIFIED`.
    Unspecified,
    /// `SUBSCRIPTION_STATE_PENDING`.
    Pending,
    /// `SUBSCRIPTION_STATE_ACTIVE`.
    Active,
    /// `SUBSCRIPTION_STATE_PAUSED`.
    Paused,
    /// `SUBSCRIPTION_STATE_IN_GRACE_PERIOD`.
    InGracePeriod,
    /// `SUBSCRIPTION_STATE_ON_HOLD`.
    OnHold,
    /// `SUBSCRIPTION_STATE_CANCELED`: auto-renew off, access until the expiry.
    Canceled,
    /// `SUBSCRIPTION_STATE_EXPIRED`.
    Expired,
}

impl SubscriptionState {
    /// The state Google's value names.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "SUBSCRIPTION_STATE_UNSPECIFIED" => Self::Unspecified,
            "SUBSCRIPTION_STATE_PENDING" => Self::Pending,
            "SUBSCRIPTION_STATE_ACTIVE" => Self::Active,
            "SUBSCRIPTION_STATE_PAUSED" => Self::Paused,
            "SUBSCRIPTION_STATE_IN_GRACE_PERIOD" => Self::InGracePeriod,
            "SUBSCRIPTION_STATE_ON_HOLD" => Self::OnHold,
            "SUBSCRIPTION_STATE_CANCELED" => Self::Canceled,
            "SUBSCRIPTION_STATE_EXPIRED" => Self::Expired,
            _ => return None,
        })
    }

    /// Whether it is active or in grace.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active | Self::InGracePeriod)
    }

    /// Whether the subscription is over for good (only `EXPIRED`).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Expired)
    }

    /// The state on its own (a canceled one with paid time left reads as completed through
    /// [`SubscriptionPurchase::status`]).
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::Active => Status::Completed,
            Self::InGracePeriod => Status::InGrace,
            Self::Pending => Status::Pending,
            Self::OnHold => Status::OnHold,
            Self::Paused | Self::Unspecified => Status::Processing,
            Self::Canceled => Status::Canceled,
            Self::Expired => Status::Failed,
        }
    }
}

/// A one-time product purchase.
#[derive(Debug, Clone, PartialEq)]
pub struct ProductPurchase {
    /// `purchaseTimeMillis`, as PHP's `(int)`.
    pub purchase_time_millis: Option<i64>,
    /// When it was bought.
    pub purchase_time: Option<Timestamp>,
    /// 0 purchased, 1 canceled, 2 pending.
    pub purchase_state: Option<i64>,
    /// 0 yet to be consumed, 1 consumed.
    pub consumption_state: Option<i64>,
    /// 0 yet to be acknowledged, 1 acknowledged.
    pub acknowledgement_state: Option<i64>,
    /// `GPA.…`.
    pub order_id: Option<String>,
    /// The product.
    pub product_id: Option<String>,
    /// The buyer's region.
    pub region_code: Option<String>,
    /// The resource.
    pub raw: Map<String, Value>,
}

impl ProductPurchase {
    /// Reads a purchase.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            purchase_time_millis: data.int("purchaseTimeMillis"),
            purchase_time: data.datetime("purchaseTimeMillis"),
            purchase_state: int_enum(&mut data, "purchaseState").filter(|state| (0..=2).contains(state)),
            consumption_state: int_enum(&mut data, "consumptionState").filter(|state| (0..=1).contains(state)),
            acknowledgement_state: int_enum(&mut data, "acknowledgementState").filter(|state| (0..=1).contains(state)),
            order_id: text(data.value("orderId")),
            product_id: text(data.value("productId")),
            region_code: text(data.value("regionCode")),
            raw,
        }
    }

    /// Whether it is in the purchased state.
    #[must_use]
    pub fn is_purchased(&self) -> bool {
        self.purchase_state == Some(0)
    }

    /// Whether it is acknowledged.
    #[must_use]
    pub fn is_acknowledged(&self) -> bool {
        self.acknowledgement_state == Some(1)
    }
}

/// A line item of a subscriptionsv2 purchase.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionLineItem {
    /// The subscription (product) id.
    pub product_id: Option<String>,
    /// When it expires.
    pub expiry_time: Option<Timestamp>,
    /// The offer.
    pub offer_id: Option<String>,
    /// The base plan.
    pub base_plan_id: Option<String>,
    /// The item.
    pub raw: Map<String, Value>,
    /// The auto-renewing plan's current price; prepaid plans carry none.
    pub recurring_price: Option<Money>,
}

impl SubscriptionLineItem {
    /// Reads an item.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            product_id: text(data.value("productId")),
            expiry_time: data.timestamp("expiryTime"),
            offer_id: text(data.value("offerDetails.offerId")),
            base_plan_id: text(data.value("offerDetails.basePlanId")),
            recurring_price: data
                .value("autoRenewingPlan.recurringPrice")
                .as_ref()
                .and_then(from_money),
            raw,
        }
    }
}

/// A subscriptionsv2 purchase.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionPurchase {
    /// Its state.
    pub subscription_state: Option<SubscriptionState>,
    /// The latest order (changes with every renewal).
    pub latest_order_id: Option<String>,
    /// When it started.
    pub start_time: Option<Timestamp>,
    /// 0 pending, 1 acknowledged.
    pub acknowledgement_state: Option<i64>,
    /// The buyer's region.
    pub region_code: Option<String>,
    /// Its line items.
    pub line_items: Vec<SubscriptionLineItem>,
    /// The resource.
    pub raw: Map<String, Value>,
}

impl SubscriptionPurchase {
    /// Reads a purchase.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let acknowledgement_state = match text(data.value("acknowledgementState")).as_deref() {
            Some("ACKNOWLEDGEMENT_STATE_ACKNOWLEDGED") => Some(1),
            Some("ACKNOWLEDGEMENT_STATE_PENDING") => Some(0),
            _ => None,
        };
        let state = match raw.get("subscriptionState") {
            Some(Value::String(state)) => SubscriptionState::parse(state),
            _ => None,
        };
        let line_items = match data.value("lineItems") {
            Some(Value::Array(list)) => list
                .into_iter()
                .map(|item| SubscriptionLineItem::from_raw(item.as_object().cloned().unwrap_or_default()))
                .collect(),
            Some(Value::Object(map)) => map
                .into_iter()
                .map(|(_, item)| SubscriptionLineItem::from_raw(item.as_object().cloned().unwrap_or_default()))
                .collect(),
            _ => Vec::new(),
        };
        Self {
            subscription_state: state,
            latest_order_id: text(data.value("latestOrderId")),
            start_time: data.timestamp("startTime"),
            acknowledgement_state,
            region_code: text(data.value("regionCode")),
            line_items,
            raw,
        }
    }

    /// Whether the customer is still entitled now: active, in grace, or canceled with paid time
    /// left.
    #[must_use]
    pub fn is_entitled(&self) -> bool {
        match self.subscription_state {
            Some(SubscriptionState::Active | SubscriptionState::InGracePeriod) => true,
            Some(SubscriptionState::Canceled) => self.expiry_time().is_some_and(|expiry| expiry > time::now()),
            _ => false,
        }
    }

    /// The status: the state's own, except a canceled subscription with paid time left stays
    /// completed until it expires.
    #[must_use]
    pub fn status(&self) -> Status {
        if self.subscription_state == Some(SubscriptionState::Canceled) && self.is_entitled() {
            return Status::Completed;
        }
        self.subscription_state
            .map_or(Status::Processing, SubscriptionState::status)
    }

    /// Whether it is acknowledged.
    #[must_use]
    pub fn is_acknowledged(&self) -> bool {
        self.acknowledgement_state == Some(1)
    }

    /// The latest line item expiry.
    #[must_use]
    pub fn expiry_time(&self) -> Option<Timestamp> {
        self.line_items.iter().filter_map(|item| item.expiry_time).max()
    }

    /// The recurring price: the sum of the items' prices, `None` when none carries one or they
    /// disagree on currency.
    #[must_use]
    pub fn price(&self) -> Option<Money> {
        let prices: Vec<&Money> = self
            .line_items
            .iter()
            .filter_map(|item| item.recurring_price.as_ref())
            .collect();
        if prices.is_empty() {
            return None;
        }
        Money::sum(prices, None).ok()
    }

    /// The first line item's product.
    #[must_use]
    pub fn product_id(&self) -> Option<String> {
        self.line_items.first().and_then(|item| item.product_id.clone())
    }
}

/// An RTDN subscription notification.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionNotification {
    /// Its version.
    pub version: Option<String>,
    /// Its type.
    pub notification_type: Option<NotificationType>,
    /// The purchase token (the subscription's identity).
    pub purchase_token: Option<String>,
    /// The subscription (product) id.
    pub subscription_id: Option<String>,
    /// The notification.
    pub raw: Map<String, Value>,
}

impl SubscriptionNotification {
    fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            version: text(data.value("version")),
            notification_type: int_enum(&mut data, "notificationType").and_then(NotificationType::from_int),
            purchase_token: text(data.value("purchaseToken")),
            subscription_id: text(data.value("subscriptionId")),
            raw,
        }
    }
}

/// An RTDN one-time product notification.
#[derive(Debug, Clone, PartialEq)]
pub struct OneTimeProductNotification {
    /// Its version.
    pub version: Option<String>,
    /// Its type.
    pub notification_type: Option<i64>,
    /// The purchase token.
    pub purchase_token: Option<String>,
    /// The product.
    pub sku: Option<String>,
    /// The notification.
    pub raw: Map<String, Value>,
}

impl OneTimeProductNotification {
    fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            version: text(data.value("version")),
            notification_type: data.int("notificationType"),
            purchase_token: text(data.value("purchaseToken")),
            sku: text(data.value("sku")),
            raw,
        }
    }
}

/// An RTDN voided purchase notification.
#[derive(Debug, Clone, PartialEq)]
pub struct VoidedPurchaseNotification {
    /// The purchase token.
    pub purchase_token: Option<String>,
    /// The order.
    pub order_id: Option<String>,
    /// 1 subscription, 2 one-time.
    pub product_type: Option<i64>,
    /// 1 full, 2 quantity-based partial.
    pub refund_type: Option<i64>,
    /// The notification.
    pub raw: Map<String, Value>,
}

impl VoidedPurchaseNotification {
    fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        Self {
            purchase_token: text(data.value("purchaseToken")),
            order_id: text(data.value("orderId")),
            product_type: data.int("productType"),
            refund_type: data.int("refundType"),
            raw,
        }
    }
}

/// A decoded Real-time Developer Notification.
#[derive(Debug, Clone, PartialEq)]
pub struct DeveloperNotification {
    /// Its version.
    pub version: Option<String>,
    /// The app it is about.
    pub package_name: Option<String>,
    /// When it happened.
    pub event_time: Option<Timestamp>,
    /// A subscription notification.
    pub subscription_notification: Option<SubscriptionNotification>,
    /// A one-time product notification.
    pub one_time_product_notification: Option<OneTimeProductNotification>,
    /// A voided purchase notification.
    pub voided_purchase_notification: Option<VoidedPurchaseNotification>,
    /// Whether it is a test notification.
    pub is_test: bool,
    /// The notification.
    pub raw: Map<String, Value>,
}

impl DeveloperNotification {
    /// Reads a notification.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw.clone());
        let object = |data: &mut DataSet, key: &str| -> Option<Map<String, Value>> {
            if !data.has(key) {
                return None;
            }
            Some(data.object(key).unwrap_or_default())
        };
        Self {
            version: text(data.value("version")),
            package_name: text(data.value("packageName")),
            event_time: data.datetime("eventTimeMillis"),
            subscription_notification: object(&mut data, "subscriptionNotification")
                .map(SubscriptionNotification::from_raw),
            one_time_product_notification: object(&mut data, "oneTimeProductNotification")
                .map(OneTimeProductNotification::from_raw),
            voided_purchase_notification: object(&mut data, "voidedPurchaseNotification")
                .map(VoidedPurchaseNotification::from_raw),
            is_test: data.value("testNotification").is_some_and(|value| !value.is_null()),
            raw,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_types_map_as_the_php_enum() {
        let completed = [1, 2, 3, 4, 7];
        let processing = [8, 9, 11, 17, 18, 19, 22];
        for value in 0..=25 {
            let Some(kind) = NotificationType::from_int(value) else {
                assert!([0, 14, 15, 16, 21, 23, 24, 25].contains(&value), "{value}");
                continue;
            };
            assert!(kind.name().starts_with(char::is_uppercase), "{value}");
            let expected = match value {
                value if completed.contains(&value) => Status::Completed,
                value if processing.contains(&value) => Status::Processing,
                6 => Status::InGrace,
                5 | 10 => Status::OnHold,
                20 => Status::Canceled,
                12 => Status::Refunded,
                13 => Status::Failed,
                _ => unreachable!("{value}"),
            };
            assert_eq!(kind.status(), expected, "{value}");
        }
        assert_eq!(
            NotificationType::from_int(12).map(NotificationType::name),
            Some("Revoked")
        );
    }

    #[test]
    fn subscription_states_map_as_the_php_enum() {
        let states = [
            ("SUBSCRIPTION_STATE_UNSPECIFIED", Status::Processing, false),
            ("SUBSCRIPTION_STATE_PENDING", Status::Pending, false),
            ("SUBSCRIPTION_STATE_ACTIVE", Status::Completed, true),
            ("SUBSCRIPTION_STATE_PAUSED", Status::Processing, false),
            ("SUBSCRIPTION_STATE_IN_GRACE_PERIOD", Status::InGrace, true),
            ("SUBSCRIPTION_STATE_ON_HOLD", Status::OnHold, false),
            ("SUBSCRIPTION_STATE_CANCELED", Status::Canceled, false),
            ("SUBSCRIPTION_STATE_EXPIRED", Status::Failed, false),
        ];
        for (value, status, active) in states {
            let state = SubscriptionState::parse(value).unwrap_or_else(|| panic!("{value}"));
            assert_eq!((state.status(), state.is_active()), (status, active), "{value}");
            assert_eq!(state.is_terminal(), value.ends_with("EXPIRED"));
        }
        assert_eq!(SubscriptionState::parse("nope"), None);
    }
}
