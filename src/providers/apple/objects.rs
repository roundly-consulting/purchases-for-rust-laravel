//! App Store objects as the package reads them (the PHP `Providers\Apple\ValueObjects`). Each
//! keeps the top-level keys it read in `raw`, in the payload's order. Apple's integer-backed
//! enums (offer type, revocation reason, …) are kept as their numbers, limited to the values
//! Apple documents.

use laravel::time::Timestamp;
use serde_json::{Map, Value};

use super::enums::{Environment, NotificationSubType, NotificationType, Ownership, ProductType, ReceiptType};
use crate::data_set::DataSet;
use crate::providers::stripe::objects::text;

/// A string enum's `tryFrom` on a top-level key.
fn string_enum<T>(data: &mut DataSet, key: &str, parse: fn(&str) -> Option<T>) -> Option<T> {
    parse(&data.scalar(key)?.string_case())
}

/// An int enum's `tryFrom` on a top-level key, limited to `known`.
fn int_enum(data: &mut DataSet, key: &str, known: &[i64]) -> Option<i64> {
    data.scalar(key)?.int_case().filter(|value| known.contains(value))
}

/// A string, or an integer as text (an int64 id is never cast).
fn id_text(value: Option<Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => Some(number.to_string()),
        _ => None,
    }
}

fn map(value: Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn list<T>(data: &mut DataSet, key: &str, read: fn(Map<String, Value>) -> T) -> Vec<T> {
    match data.value(key) {
        Some(Value::Array(items)) => items.into_iter().map(|item| read(map(Some(item)))).collect(),
        Some(Value::Object(items)) => items.into_iter().map(|(_, item)| read(map(Some(item)))).collect(),
        _ => Vec::new(),
    }
}

/// The app a notification's `data` is about.
#[derive(Debug, Clone, PartialEq)]
pub struct AppMetadata {
    /// The app's Apple id (absent in the sandbox), as text.
    pub app_apple_id: Option<String>,
    /// The bundle id.
    pub bundle_id: Option<String>,
    /// The bundle version.
    pub bundle_version: Option<String>,
    /// The environment.
    pub environment: Option<Environment>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl AppMetadata {
    /// Reads the metadata.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        Self {
            app_apple_id: id_text(data.value("appAppleId")),
            bundle_id: text(data.value("bundleId")),
            bundle_version: text(data.value("bundleVersion")),
            environment: string_enum(&mut data, "environment", Environment::parse),
            raw: data.retrieved(),
        }
    }
}

/// Decoded `signedRenewalInfo`.
#[derive(Debug, Clone, PartialEq)]
pub struct RenewalInfo {
    /// The product that renews next.
    pub auto_renew_product_id: Option<String>,
    /// 1 on, 0 off.
    pub auto_renew_status: Option<i64>,
    /// The environment.
    pub environment: Option<Environment>,
    /// Why it expired (1–5).
    pub expiration_intent: Option<i64>,
    /// When the grace period ends.
    pub grace_period_expires_date: Option<Timestamp>,
    /// When the most recent run of renewals started.
    pub recent_subscription_start_date: Option<Timestamp>,
    /// Whether Apple is retrying the billing.
    pub is_in_billing_retry_period: bool,
    /// The offer.
    pub offer_identifier: Option<String>,
    /// 1 introductory, 2 promotional, 3 offer code.
    pub offer_type: Option<i64>,
    /// The original transaction.
    pub original_transaction_id: Option<String>,
    /// The product.
    pub product_id: Option<String>,
    /// 1 accepted, 0 no response.
    pub price_increase_status: Option<i64>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl RenewalInfo {
    /// Reads renewal info.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        Self {
            auto_renew_product_id: text(data.value("autoRenewProductId")),
            auto_renew_status: int_enum(&mut data, "autoRenewStatus", &[0, 1]),
            environment: string_enum(&mut data, "environment", Environment::parse),
            expiration_intent: int_enum(&mut data, "expirationIntent", &[1, 2, 3, 4, 5]),
            grace_period_expires_date: data.datetime("gracePeriodExpiresDate"),
            recent_subscription_start_date: data.datetime("recentSubscriptionStartDate"),
            is_in_billing_retry_period: data.bool("isInBillingRetryPeriod"),
            offer_identifier: text(data.value("offerIdentifier")),
            offer_type: int_enum(&mut data, "offerType", &[1, 2, 3]),
            original_transaction_id: text(data.value("originalTransactionId")),
            product_id: text(data.value("productId")),
            price_increase_status: int_enum(&mut data, "priceIncreaseStatus", &[0, 1]),
            raw: data.retrieved(),
        }
    }
}

/// Decoded `signedTransactionInfo`. `price` is in milli-units of `currency` (USD 1.99 arrives
/// as `1990`); a refund's `revocation_percentage` is in milli-percent.
#[derive(Debug, Clone, PartialEq)]
pub struct TransactionInfo {
    /// The app's account token.
    pub app_account_token: Option<String>,
    /// The bundle id.
    pub bundle_id: Option<String>,
    /// The environment.
    pub environment: Option<Environment>,
    /// When it expires.
    pub expires_date: Option<Timestamp>,
    /// When it was bought.
    pub purchase_date: Option<Timestamp>,
    /// When the original transaction was bought.
    pub original_purchase_date: Option<Timestamp>,
    /// When Apple revoked it.
    pub revocation_date: Option<Timestamp>,
    /// 0 other, 1 app issue.
    pub revocation_reason: Option<i64>,
    /// Who owns it.
    pub in_app_ownership_type: Option<Ownership>,
    /// Whether it was upgraded.
    pub is_upgraded: bool,
    /// The transaction.
    pub transaction_id: Option<String>,
    /// The original transaction.
    pub original_transaction_id: Option<String>,
    /// The product.
    pub product_id: Option<String>,
    /// The quantity, as PHP's `(int)` when present.
    pub quantity: Option<i64>,
    /// The web order line item.
    pub web_order_line_item_id: Option<String>,
    /// The subscription group.
    pub subscription_group_identifier: Option<String>,
    /// The offer.
    pub offer_identifier: Option<String>,
    /// 1 introductory, 2 promotional, 3 offer code.
    pub offer_type: Option<i64>,
    /// The product type.
    pub kind: Option<ProductType>,
    /// The keys read.
    pub raw: Map<String, Value>,
    /// The price in milli-units.
    pub price: Option<i64>,
    /// The currency.
    pub currency: Option<String>,
    /// `REFUND_FULL`, `REFUND_PRORATED`, `FAMILY_REVOKE`.
    pub revocation_type: Option<String>,
    /// The refunded share, in milli-percent.
    pub revocation_percentage: Option<i64>,
}

impl TransactionInfo {
    /// Reads transaction info.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        let app_account_token = text(data.value("appAccountToken"));
        let bundle_id = text(data.value("bundleId"));
        let environment = string_enum(&mut data, "environment", Environment::parse);
        let expires_date = data.datetime("expiresDate");
        let purchase_date = data.datetime("purchaseDate");
        let original_purchase_date = data.datetime("originalPurchaseDate");
        let revocation_date = data.datetime("revocationDate");
        let revocation_reason = int_enum(&mut data, "revocationReason", &[0, 1]);
        let in_app_ownership_type = string_enum(&mut data, "inAppOwnershipType", Ownership::parse);
        let is_upgraded = data.bool("isUpgraded");
        let transaction_id = text(data.value("transactionId"));
        let original_transaction_id = text(data.value("originalTransactionId"));
        let product_id = text(data.value("productId"));
        let quantity = data.int("quantity");
        let web_order_line_item_id = text(data.value("webOrderLineItemId"));
        let subscription_group_identifier = text(data.value("subscriptionGroupIdentifier"));
        let offer_identifier = text(data.value("offerIdentifier"));
        let offer_type = int_enum(&mut data, "offerType", &[1, 2, 3]);
        let kind = string_enum(&mut data, "type", ProductType::parse);
        let price = data.value("price").as_ref().and_then(Value::as_i64);
        let currency = text(data.value("currency")).filter(|currency| !currency.is_empty());
        let revocation_type = text(data.value("revocationType")).filter(|kind| !kind.is_empty());
        let revocation_percentage = data.value("revocationPercentage").as_ref().and_then(Value::as_i64);
        Self {
            app_account_token,
            bundle_id,
            environment,
            expires_date,
            purchase_date,
            original_purchase_date,
            revocation_date,
            revocation_reason,
            in_app_ownership_type,
            is_upgraded,
            transaction_id,
            original_transaction_id,
            product_id,
            quantity,
            web_order_line_item_id,
            subscription_group_identifier,
            offer_identifier,
            offer_type,
            kind,
            raw: data.retrieved(),
            price,
            currency,
            revocation_type,
            revocation_percentage,
        }
    }
}

/// A decoded App Store Server Notification V2. `data`, `summary`, `externalPurchaseToken` and
/// `appData` are mutually exclusive: `app_metadata` is `None` for the three that carry no `data`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerNotification {
    /// `notificationUUID`.
    pub uuid: Option<String>,
    /// The type.
    pub kind: NotificationType,
    /// The subtype (absent on some types).
    pub sub_type: Option<NotificationSubType>,
    /// `data`'s app.
    pub app_metadata: Option<AppMetadata>,
    /// `data.renewalInfo` (decoded `signedRenewalInfo`).
    pub renewal_info: Option<RenewalInfo>,
    /// `data.transactionInfo` (decoded `signedTransactionInfo`).
    pub transaction_info: Option<TransactionInfo>,
    /// The keys read.
    pub raw: Map<String, Value>,
    /// `summary` (`RENEWAL_EXTENSION` / `SUMMARY`).
    pub summary: Option<Map<String, Value>>,
    /// `externalPurchaseToken`.
    pub external_purchase_token: Option<Map<String, Value>>,
    /// `appData` (`RESCIND_CONSENT`).
    pub app_data: Option<Map<String, Value>>,
    /// When Apple signed it.
    pub signed_date: Option<Timestamp>,
}

impl ServerNotification {
    /// Reads a notification.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        let uuid = text(data.value("notificationUUID"));
        let kind =
            string_enum(&mut data, "notificationType", NotificationType::parse).unwrap_or(NotificationType::Unknown);
        let sub_type = string_enum(&mut data, "subtype", NotificationSubType::parse);
        let app_metadata = data.has("data").then(|| AppMetadata::from_raw(map(data.value("data"))));
        let renewal_info = data
            .has("data.renewalInfo")
            .then(|| RenewalInfo::from_raw(map(data.value("data.renewalInfo"))));
        let transaction_info = data
            .has("data.transactionInfo")
            .then(|| TransactionInfo::from_raw(map(data.value("data.transactionInfo"))));
        let object = |value: Option<Value>| match value {
            Some(Value::Object(map)) => Some(map),
            _ => None,
        };
        let summary = object(data.value("summary"));
        let external_purchase_token = object(data.value("externalPurchaseToken"));
        let app_data = object(data.value("appData"));
        let signed_date = data.datetime("signedDate");
        Self {
            uuid,
            kind,
            sub_type,
            app_metadata,
            renewal_info,
            transaction_info,
            raw: data.retrieved(),
            summary,
            external_purchase_token,
            app_data,
            signed_date,
        }
    }
}

/// One `in_app` / `latest_receipt_info` entry of a verifyReceipt answer.
#[derive(Debug, Clone, PartialEq)]
pub struct LatestReceiptInfo {
    /// The original transaction.
    pub original_transaction_id: Option<String>,
    /// The transaction.
    pub transaction_id: Option<String>,
    /// The product.
    pub product_id: Option<String>,
    /// The quantity (1 when absent).
    pub quantity: i64,
    /// When it expires.
    pub expires_date: Option<Timestamp>,
    /// When it was canceled.
    pub cancellation_date: Option<Timestamp>,
    /// When the original transaction was bought.
    pub original_purchase_date: Option<Timestamp>,
    /// When it was bought.
    pub purchase_date: Option<Timestamp>,
    /// 0 other, 1 app issue.
    pub cancellation_reason: Option<i64>,
    /// Who owns it.
    pub in_app_ownership_type: Option<Ownership>,
    /// In an introductory offer.
    pub is_in_intro_offer_period: bool,
    /// In a free trial.
    pub is_trial_period: bool,
    /// Upgraded.
    pub is_upgraded: bool,
    /// The offer code.
    pub offer_code_ref_name: Option<String>,
    /// The promotional offer.
    pub promotional_offer_id: Option<String>,
    /// The subscription group.
    pub subscription_group_identifier: Option<String>,
    /// The web order line item.
    pub web_order_line_item_id: Option<String>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl LatestReceiptInfo {
    /// Reads an entry.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        Self {
            original_transaction_id: text(data.value("original_transaction_id")),
            transaction_id: text(data.value("transaction_id")),
            product_id: text(data.value("product_id")),
            quantity: data.int("quantity").unwrap_or(1),
            expires_date: data.datetime("expires_date_ms"),
            cancellation_date: data.datetime("cancellation_date_ms"),
            original_purchase_date: data.datetime("original_purchase_date_ms"),
            purchase_date: data.datetime("purchase_date_ms"),
            cancellation_reason: int_enum(&mut data, "cancellation_reason", &[0, 1]),
            in_app_ownership_type: string_enum(&mut data, "in_app_ownership_type", Ownership::parse),
            is_in_intro_offer_period: data.bool("is_in_intro_offer_period"),
            is_trial_period: data.bool("is_trial_period"),
            is_upgraded: data.bool("is_upgraded"),
            offer_code_ref_name: text(data.value("offer_code_ref_name")),
            promotional_offer_id: text(data.value("promotional_offer_id")),
            subscription_group_identifier: text(data.value("subscription_group_identifier")),
            web_order_line_item_id: text(data.value("web_order_line_item_id")),
            raw: data.retrieved(),
        }
    }
}

/// A `pending_renewal_info` entry of a verifyReceipt answer.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingRenewal {
    /// The product that renews next.
    pub auto_renew_product_id: Option<String>,
    /// The original transaction.
    pub original_transaction_id: Option<String>,
    /// The product.
    pub product_id: Option<String>,
    /// 1 on, 0 off.
    pub auto_renew_status: Option<i64>,
    /// Why it expired (1–5).
    pub expiration_intent: Option<i64>,
    /// When the grace period ends.
    pub grace_period_expires_date: Option<Timestamp>,
    /// 1 retrying, 0 stopped.
    pub retry_period: Option<i64>,
    /// The offer code.
    pub offer_code_ref_name: Option<String>,
    /// The promotional offer.
    pub promotional_offer_id: Option<String>,
    /// 1 accepted, 0 no response.
    pub price_consent: Option<i64>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl PendingRenewal {
    /// Reads an entry.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        Self {
            auto_renew_product_id: text(data.value("auto_renew_product_id")),
            original_transaction_id: text(data.value("original_transaction_id")),
            product_id: text(data.value("product_id")),
            auto_renew_status: int_enum(&mut data, "auto_renew_status", &[0, 1]),
            expiration_intent: int_enum(&mut data, "expiration_intent", &[1, 2, 3, 4, 5]),
            grace_period_expires_date: data.datetime("grace_period_expires_date_ms"),
            retry_period: int_enum(&mut data, "is_in_billing_retry_period", &[0, 1]),
            offer_code_ref_name: text(data.value("offer_code_ref_name")),
            promotional_offer_id: text(data.value("promotional_offer_id")),
            price_consent: int_enum(&mut data, "price_consent_status", &[0, 1]),
            raw: data.retrieved(),
        }
    }
}

/// The `receipt` of a verifyReceipt answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Receipt {
    /// The app's Apple id, as text.
    pub adam_id: Option<String>,
    /// The app item id, as text.
    pub app_item_id: Option<String>,
    /// The app version.
    pub application_version: Option<String>,
    /// The bundle id.
    pub bundle_id: Option<String>,
    /// The download id, as text.
    pub download_id: Option<String>,
    /// When a volume-purchase receipt expires.
    pub expiration_date: Option<Timestamp>,
    /// The in-app purchases.
    pub latest_receipt_info: Vec<LatestReceiptInfo>,
    /// When the app was first bought.
    pub original_purchase_date: Option<Timestamp>,
    /// When the receipt was created.
    pub receipt_creation_date: Option<Timestamp>,
    /// The receipt type.
    pub receipt_type: Option<ReceiptType>,
    /// When the request was made.
    pub request_date: Option<Timestamp>,
    /// The version identifier.
    pub version_external_identifier: Option<i64>,
    /// The originally bought version.
    pub original_application_version: Option<String>,
    /// When a pre-order was placed.
    pub pre_order_date: Option<Timestamp>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl Receipt {
    /// Reads a receipt.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        Self {
            adam_id: id_text(data.value("adam_id")),
            app_item_id: id_text(data.value("app_item_id")),
            application_version: text(data.value("application_version")),
            bundle_id: text(data.value("bundle_id")),
            download_id: id_text(data.value("download_id")),
            expiration_date: data.datetime("expiration_date_ms"),
            latest_receipt_info: list(&mut data, "in_app", LatestReceiptInfo::from_raw),
            original_purchase_date: data.datetime("original_purchase_date_ms"),
            receipt_creation_date: data.datetime("receipt_creation_date_ms"),
            receipt_type: string_enum(&mut data, "receipt_type", ReceiptType::parse),
            request_date: data.datetime("request_date_ms"),
            version_external_identifier: data.int("version_external_identifier"),
            original_application_version: text(data.value("original_application_version")),
            pre_order_date: data.datetime("preorder_date_ms"),
            raw: data.retrieved(),
        }
    }
}

/// A valid verifyReceipt answer.
#[derive(Debug, Clone, PartialEq)]
pub struct ReceiptResponse {
    /// The status (0, or 21006 for an expired subscription).
    pub status: i64,
    /// The environment (filled in from where it was verified when Apple named none).
    pub environment: Option<Environment>,
    /// Whether a retry may succeed.
    pub is_retryable: bool,
    /// The latest base64 receipt.
    pub latest_receipt: Option<String>,
    /// The latest transactions.
    pub latest_receipt_info: Vec<LatestReceiptInfo>,
    /// The pending renewals.
    pub pending_renewal_info: Vec<PendingRenewal>,
    /// The receipt.
    pub receipt: Option<Receipt>,
    /// The keys read.
    pub raw: Map<String, Value>,
}

impl ReceiptResponse {
    /// Reads an answer.
    #[must_use]
    pub fn from_raw(raw: Map<String, Value>) -> Self {
        let mut data = DataSet::new(raw);
        let status = data
            .value("status")
            .as_ref()
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let environment = string_enum(&mut data, "environment", Environment::parse);
        let is_retryable = data.bool("is-retryable");
        let latest_receipt = text(data.value("latest_receipt"));
        let latest_receipt_info = list(&mut data, "latest_receipt_info", LatestReceiptInfo::from_raw);
        let pending_renewal_info = list(&mut data, "pending_renewal_info", PendingRenewal::from_raw);
        let receipt = data
            .has("receipt")
            .then(|| Receipt::from_raw(map(data.value("receipt"))));
        Self {
            status,
            environment,
            is_retryable,
            latest_receipt,
            latest_receipt_info,
            pending_renewal_info,
            receipt,
            raw: data.retrieved(),
        }
    }
}

/// A verifyReceipt status's message (Apple's documented texts).
#[must_use]
pub fn receipt_status_message(status: i64) -> String {
    let text = match status {
        21000 => "The request to the App Store didn’t use the HTTP POST request method.",
        21001 => "The App Store no longer sends this status code.",
        21002 => {
            "The data in the receipt-data property is malformed or the service experienced a temporary issue. Try again."
        }
        21003 => "The system couldn’t authenticate the receipt.",
        21004 => "The shared secret you provided doesn’t match the shared secret on file for your account.",
        21005 => "The receipt server was temporarily unable to provide the receipt. Try again.",
        21006 => {
            "This receipt is valid, but the subscription is in an expired state. When your server receives this status code, the system also decodes and returns receipt data as part of the response. This status only returns for iOS 6-style transaction receipts for auto-renewable subscriptions."
        }
        21007 => {
            "This receipt is from the test environment, but you sent it to the production environment for verification."
        }
        21008 => {
            "This receipt is from the production environment, but you sent it to the test environment for verification."
        }
        21009 => "Internal data access error. Try again later.",
        21010 => "The system can’t find the user account or the user account has been deleted.",
        _ => "Unknown receipt status",
    };
    format!("[{status}]{text}")
}
