//! App Store closed sets, with the PHP twin's wire values.

use serde::{Deserialize, Serialize};

use crate::enums::Status;
use crate::providers::stripe::enums::wire_enum;

wire_enum! {
    /// An App Store environment.
    Environment {
        /// `Production`.
        Production = "Production",
        /// `Sandbox`.
        Sandbox = "Sandbox",
    }
}

wire_enum! {
    /// App Store Server Notifications V2 `notificationType`; a type this version doesn't know
    /// parses as `Unknown` (Apple never sends that value itself).
    NotificationType {
        /// `CONSUMPTION_REQUEST`.
        ConsumptionRequest = "CONSUMPTION_REQUEST",
        /// `DID_CHANGE_RENEWAL_PREF`.
        DidChangeRenewalPref = "DID_CHANGE_RENEWAL_PREF",
        /// `DID_CHANGE_RENEWAL_STATUS`.
        DidChangeRenewalStatus = "DID_CHANGE_RENEWAL_STATUS",
        /// `DID_FAIL_TO_RENEW`.
        DidFailToRenew = "DID_FAIL_TO_RENEW",
        /// `DID_RENEW`.
        DidRenew = "DID_RENEW",
        /// `EXPIRED`.
        Expired = "EXPIRED",
        /// `EXTERNAL_PURCHASE_TOKEN`.
        ExternalPurchaseToken = "EXTERNAL_PURCHASE_TOKEN",
        /// `GRACE_PERIOD_EXPIRED`.
        GracePeriodExpired = "GRACE_PERIOD_EXPIRED",
        /// `METADATA_UPDATE`.
        MetadataUpdate = "METADATA_UPDATE",
        /// `MIGRATION`.
        Migration = "MIGRATION",
        /// `OFFER_REDEEMED`.
        OfferRedeemed = "OFFER_REDEEMED",
        /// `ONE_TIME_CHARGE`.
        OneTimeCharge = "ONE_TIME_CHARGE",
        /// `PRICE_CHANGE`.
        PriceChange = "PRICE_CHANGE",
        /// `PRICE_INCREASE`.
        PriceIncrease = "PRICE_INCREASE",
        /// `REFUND`.
        Refund = "REFUND",
        /// `REFUND_DECLINED`.
        RefundDeclined = "REFUND_DECLINED",
        /// `REFUND_REVERSED`.
        RefundReversed = "REFUND_REVERSED",
        /// `RENEWAL_EXTENDED`.
        RenewalExtended = "RENEWAL_EXTENDED",
        /// `RENEWAL_EXTENSION`.
        RenewalExtension = "RENEWAL_EXTENSION",
        /// `RESCIND_CONSENT`.
        RescindConsent = "RESCIND_CONSENT",
        /// `REVOKE`.
        Revoke = "REVOKE",
        /// `SUBSCRIBED`.
        Subscribed = "SUBSCRIBED",
        /// `TEST`.
        Test = "TEST",
        /// A type Apple added after this version.
        Unknown = "UNKNOWN",
    }
}

impl NotificationType {
    /// The package status the type maps to.
    #[must_use]
    pub const fn status(self) -> Status {
        match self {
            Self::Subscribed
            | Self::DidRenew
            | Self::OfferRedeemed
            | Self::OneTimeCharge
            | Self::RefundReversed
            | Self::RenewalExtended => Status::Completed,
            Self::DidFailToRenew => Status::InGrace,
            // Billing retry: access stops, but Apple keeps retrying for 60 days.
            Self::GracePeriodExpired => Status::OnHold,
            Self::Expired => Status::Failed,
            Self::Refund | Self::Revoke => Status::Refunded,
            _ => Status::Processing,
        }
    }

    /// Whether it only reports something without changing what the customer is entitled to.
    #[must_use]
    pub const fn is_informational(self) -> bool {
        matches!(
            self,
            Self::ConsumptionRequest
                | Self::DidChangeRenewalPref
                | Self::DidChangeRenewalStatus
                | Self::ExternalPurchaseToken
                | Self::MetadataUpdate
                | Self::Migration
                | Self::PriceChange
                | Self::PriceIncrease
                | Self::RefundDeclined
                | Self::RenewalExtension
                | Self::RescindConsent
                | Self::Test
                | Self::Unknown
        )
    }

    /// Whether it is a refund or revocation.
    #[must_use]
    pub const fn is_refund(self) -> bool {
        matches!(self, Self::Refund | Self::Revoke)
    }
}

wire_enum! {
    /// App Store Server Notifications V2 `subtype`.
    NotificationSubType {
        /// `INITIAL_BUY`.
        InitialBuy = "INITIAL_BUY",
        /// `RESUBSCRIBE`.
        Resubscribe = "RESUBSCRIBE",
        /// `DOWNGRADE`.
        Downgrade = "DOWNGRADE",
        /// `UPGRADE`.
        Upgrade = "UPGRADE",
        /// `AUTO_RENEW_ENABLED`.
        AutoRenewEnabled = "AUTO_RENEW_ENABLED",
        /// `AUTO_RENEW_DISABLED`.
        AutoRenewDisabled = "AUTO_RENEW_DISABLED",
        /// `VOLUNTARY`.
        Voluntary = "VOLUNTARY",
        /// `BILLING_RETRY`.
        BillingRetry = "BILLING_RETRY",
        /// `PRICE_INCREASE`.
        PriceIncrease = "PRICE_INCREASE",
        /// `GRACE_PERIOD`.
        GracePeriod = "GRACE_PERIOD",
        /// `BILLING_RECOVERY`.
        BillingRecovery = "BILLING_RECOVERY",
        /// `PENDING`.
        Pending = "PENDING",
        /// `ACCEPTED`.
        Accepted = "ACCEPTED",
        /// `PRODUCT_NOT_FOR_SALE`.
        ProductNotForSale = "PRODUCT_NOT_FOR_SALE",
        /// `SUMMARY`.
        Summary = "SUMMARY",
        /// `FAILURE`.
        Failure = "FAILURE",
        /// `CREATED`.
        Created = "CREATED",
        /// `ACTIVE_TOKEN_REMINDER`.
        ActiveTokenReminder = "ACTIVE_TOKEN_REMINDER",
        /// `UNREPORTED`.
        Unreported = "UNREPORTED",
    }
}

wire_enum! {
    /// Who owns a transaction.
    Ownership {
        /// `FAMILY_SHARED`.
        FamilyShared = "FAMILY_SHARED",
        /// `PURCHASED`.
        Purchased = "PURCHASED",
    }
}

wire_enum! {
    /// A transaction's product type.
    ProductType {
        /// `Auto-Renewable Subscription`.
        AutoRenewableSubscription = "Auto-Renewable Subscription",
        /// `Non-Renewing Subscription`.
        NonRenewingSubscription = "Non-Renewing Subscription",
        /// `Non-Consumable`.
        NonConsumable = "Non-Consumable",
        /// `Consumable`.
        Consumable = "Consumable",
    }
}

wire_enum! {
    /// A verifyReceipt receipt type.
    ReceiptType {
        /// `Production`.
        Production = "Production",
        /// `ProductionVPP`.
        ProductionVpp = "ProductionVPP",
        /// `ProductionSandbox`.
        ProductionSandbox = "ProductionSandbox",
        /// `ProductionVPPSandbox`.
        ProductionVppSandbox = "ProductionVPPSandbox",
    }
}
