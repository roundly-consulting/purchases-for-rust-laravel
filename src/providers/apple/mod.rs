//! The Apple provider: App Store Server Notifications V2 (Apple-signed JWS, pinned chain, your
//! app only), verifyReceipt callbacks (your app only, the sandbox retry opt-in), and the App
//! Store Server API.

pub mod enums;
mod identity;
mod jws;
pub mod objects;
mod server_api;

use laravel::http::Method;
use laravel::http::client;
use money_for_rust_laravel::{Money, RoundingMode};
use package_toolkit_for_rust_laravel::async_trait;
use serde_json::{Value, json};

pub use self::enums::*;
pub use self::jws::{APPLE_CERTIFICATE_FINGERPRINTS, AppleJwsVerifier};
pub use self::objects::*;

use self::identity::AppIdentity;
use super::{Provider, ProviderRequest, store};
use crate::config::{PurchasesConfig, filled, filled_secret};
use crate::enums::{ResultType, Status};
use crate::error::{PurchasesError, Result};
use crate::result::{ConnectivityResult, ProviderResult};

const PRICE_SCALE: u32 = 3;
const REVOCATION_SCALE: u32 = 5;
const FULL_REVOCATION: i64 = 100_000;
const FAMILY_REVOKE: &str = "FAMILY_REVOKE";
const SANDBOX_RECEIPT: i64 = 21007;

/// The Apple provider (`apple`).
#[derive(Debug, Clone, Default)]
pub struct Apple {
    verifier: AppleJwsVerifier,
}

impl Apple {
    /// The provider, trusting Apple's own certificate chain.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The provider with another JWS verifier (a test chain's fingerprints).
    #[must_use]
    pub fn with_verifier(verifier: AppleJwsVerifier) -> Self {
        Self { verifier }
    }

    /// Verifies and decodes a notification's `signedPayload`, with its signed renewal and
    /// transaction info decoded under `data.renewalInfo` / `data.transactionInfo`, and checks it
    /// is about this app.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for a missing, malformed, untrusted or foreign payload.
    pub fn notification(&self, request: &ProviderRequest) -> Result<ServerNotification> {
        let signed = match request.input("signedPayload") {
            Some(Value::String(signed)) if !signed.is_empty() => signed.clone(),
            _ => {
                return Err(PurchasesError::verification(
                    "Missing or malformed Apple signedPayload.",
                ));
            }
        };
        let mut claims = self.verifier.verify_compact(&signed)?.claims;
        for (signed_key, decoded_key) in [
            ("signedRenewalInfo", "renewalInfo"),
            ("signedTransactionInfo", "transactionInfo"),
        ] {
            let Some(Value::Object(data)) = claims.get_mut("data") else {
                continue;
            };
            let Some(nested) = data.get(signed_key) else {
                continue;
            };
            let nested = jws::parse(nested.as_str().unwrap_or_default())?;
            data.insert(decoded_key.to_owned(), Value::Object(nested.claims));
        }
        let payload = ServerNotification::from_raw(claims);
        AppIdentity::from_config()?.assert_notification(&payload)?;
        Ok(payload)
    }

    /// Verifies a receipt your app sent up (the raw body) with verifyReceipt. The receipt must
    /// name the configured bundle id and environment. When production answers 21007 (a sandbox
    /// receipt), it is retried in the sandbox and accepted only with
    /// `PURCHASES_APPLE_ACCEPT_SANDBOX_RECEIPTS`. Nothing about the request is authenticated:
    /// call it from your own route.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for a receipt Apple rejects, one for another app or
    /// environment, a malformed answer, or no configured bundle id (before Apple is asked); a
    /// store error when Apple can't be asked.
    pub async fn callback(&self, request: &ProviderRequest) -> Result<ReceiptResponse> {
        // Bound before Apple is asked: without a bundle id no receipt can be accepted.
        let identity = AppIdentity::from_config()?;
        let config = PurchasesConfig::current();
        let body = json!({
            "receipt-data": request.content_text(),
            "password": filled_secret(config.apple_password.as_ref()),
            "exclude-old-transactions": false,
        });
        let mut sandbox = config.apple_sandbox;
        let accept_sandbox = config.apple_accept_sandbox_receipts;
        let mut raw = verify_receipt(&receipt_host(&config, sandbox), &body).await?;
        // Apple: production first, then the sandbox on 21007. A production host takes that
        // second answer only when it opts in: a sandbox purchase costs nothing, so otherwise the
        // 21007 stands and the receipt is refused.
        if !sandbox && accept_sandbox && raw.get("status").and_then(Value::as_i64) == Some(SANDBOX_RECEIPT) {
            raw = verify_receipt(&receipt_host(&config, true), &body).await?;
            sandbox = true;
        }
        let response = receipt(raw, sandbox)?;
        identity.assert_receipt(&response, accept_sandbox)?;
        Ok(response)
    }

    /// Looks a transaction up through the App Store Server API, verified as Apple's and this
    /// app's.
    ///
    /// # Errors
    ///
    /// No API credentials, a malformed id, an untrusted answer, or Apple refused.
    pub async fn transaction(&self, transaction_id: &str) -> Result<TransactionInfo> {
        server_api::transaction(&self.verifier, transaction_id).await
    }
}

#[async_trait]
impl Provider for Apple {
    fn id(&self) -> String {
        "apple".to_owned()
    }

    async fn result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        let payload = self.notification(request)?;
        Ok(result(&payload))
    }

    /// Asks the App Store Server API for a test notification.
    async fn verify_connectivity(&self) -> Option<ConnectivityResult> {
        Some(match server_api::request_test_notification().await {
            Ok(_) => ConnectivityResult::ok("App Store Server API credentials are valid."),
            Err(error) => ConnectivityResult::failed(error.to_string()),
        })
    }

    fn is_configured(&self) -> bool {
        let config = PurchasesConfig::current();
        filled(config.apple_bundle_id.as_deref()).is_some()
            && (config.apple_sandbox || filled(config.apple_app_apple_id.as_deref()).is_some())
    }
}

fn receipt_host(config: &PurchasesConfig, sandbox: bool) -> String {
    let url = if sandbox {
        filled(Some(&config.apple_sandbox_url)).unwrap_or("https://sandbox.itunes.apple.com")
    } else {
        filled(Some(&config.apple_live_url)).unwrap_or("https://buy.itunes.apple.com")
    };
    url.trim_end_matches('/').to_owned()
}

async fn verify_receipt(host: &str, body: &Value) -> Result<Value> {
    let response = client::request(Method::POST, format!("{host}/verifyReceipt"))
        .json(body)
        .ensure_successful()
        .send()
        .await;
    let response = store::look_up(response, "Apple rejected the receipt.", None)?;
    Ok(response.json::<Value>().unwrap_or(Value::Null))
}

fn receipt(raw: Value, sandbox: bool) -> Result<ReceiptResponse> {
    let Value::Object(mut raw) = raw else {
        return Err(malformed_receipt());
    };
    let Some(status) = raw
        .get("status")
        .filter(|status| status.is_i64())
        .and_then(Value::as_i64)
    else {
        return Err(malformed_receipt());
    };
    if status != 0 && status != 21006 {
        return Err(PurchasesError::verification(objects::receipt_status_message(status)));
    }
    let known = raw
        .get("environment")
        .and_then(Value::as_str)
        .and_then(Environment::parse);
    if known.is_none() {
        let environment = if sandbox {
            Environment::Sandbox
        } else {
            Environment::Production
        };
        raw.insert("environment".to_owned(), Value::String(environment.as_str().to_owned()));
    }
    Ok(ReceiptResponse::from_raw(raw))
}

fn malformed_receipt() -> PurchasesError {
    PurchasesError::verification("Malformed App Store verifyReceipt response.")
}

/// The provider result a verified notification maps to.
pub(crate) fn result(payload: &ServerNotification) -> ProviderResult {
    let transaction = payload.transaction_info.as_ref();
    let status = status(payload.kind, payload.sub_type);
    let kind = result_type(payload.kind, payload.sub_type, transaction);
    let uuid = payload.uuid.clone().unwrap_or_default();
    let transaction_id = transaction.and_then(|t| t.transaction_id.clone());
    let original = transaction.and_then(|t| t.original_transaction_id.clone());
    let provider_id = if kind == ResultType::Refund {
        transaction_id
            .clone()
            .or_else(|| original.clone())
            .unwrap_or(uuid.clone())
    } else {
        original
            .clone()
            .or_else(|| transaction_id.clone())
            .unwrap_or(uuid.clone())
    };
    let mut result = ProviderResult::new("apple", kind, provider_id, status);
    result.transaction_id = transaction_id;
    result.name = transaction.and_then(|t| t.product_id.clone());
    result.product_id = transaction.and_then(|t| t.product_id.clone());
    result.price = price(transaction, payload.kind);
    result.active_from = transaction.and_then(|t| t.purchase_date);
    result.ends_at = if kind == ResultType::Refund {
        transaction.and_then(|t| t.revocation_date.or(t.expires_date))
    } else {
        transaction.and_then(|t| t.expires_date)
    };
    result.raw.clone_from(&payload.raw);
    result.refund_reason = payload.kind.is_refund().then(|| payload.kind.as_str().to_owned());
    result.occurred_at = payload.signed_date;
    result.event_id.clone_from(&payload.uuid);
    result
}

/// The price a notification of `kind` carries for `transaction` (the PHP `Apple::price()`), for
/// the money contract fixture.
#[doc(hidden)]
#[must_use]
pub fn notification_price(transaction: &TransactionInfo, kind: NotificationType) -> Option<Money> {
    price(Some(transaction), kind)
}

/// The price in milli-units; a refund's revoked share (milli-percent) on top. None for a family
/// revocation or a revoke.
fn price(transaction: Option<&TransactionInfo>, kind: NotificationType) -> Option<Money> {
    let transaction = transaction?;
    let (Some(price), Some(currency)) = (transaction.price, transaction.currency.as_deref()) else {
        return None;
    };
    if kind == NotificationType::Revoke
        || transaction.revocation_type.as_deref() == Some(FAMILY_REVOKE)
        || transaction.in_app_ownership_type == Some(Ownership::FamilyShared)
    {
        return None;
    }
    let mut amount = i128::from(price);
    let mut scale = PRICE_SCALE;
    if kind.is_refund()
        && let Some(percentage) = transaction.revocation_percentage
    {
        if !(0..=FULL_REVOCATION).contains(&percentage) {
            return None;
        }
        amount *= i128::from(percentage);
        scale += REVOCATION_SCALE;
    }
    Money::of_scaled(
        amount.to_string().as_str(),
        scale,
        currency,
        Some(RoundingMode::HalfAwayFromZero),
    )
    .ok()
}

fn result_type(
    kind: NotificationType,
    sub_type: Option<NotificationSubType>,
    transaction: Option<&TransactionInfo>,
) -> ResultType {
    if kind.is_refund() {
        return ResultType::Refund;
    }
    let Some(transaction) = transaction else {
        return ResultType::Notification;
    };
    if (kind.is_informational() && !is_immediate_upgrade(kind, sub_type))
        || (kind == NotificationType::OfferRedeemed && sub_type == Some(NotificationSubType::Downgrade))
    {
        return ResultType::Notification;
    }
    match kind {
        NotificationType::OneTimeCharge => ResultType::Purchase,
        NotificationType::RefundReversed => {
            if transaction.kind == Some(ProductType::AutoRenewableSubscription) {
                ResultType::Subscription
            } else {
                ResultType::Purchase
            }
        }
        _ => ResultType::Subscription,
    }
}

fn status(kind: NotificationType, sub_type: Option<NotificationSubType>) -> Status {
    if kind == NotificationType::DidFailToRenew {
        return if sub_type == Some(NotificationSubType::GracePeriod) {
            Status::InGrace
        } else {
            Status::OnHold
        };
    }
    if is_immediate_upgrade(kind, sub_type) {
        return Status::Completed;
    }
    kind.status()
}

fn is_immediate_upgrade(kind: NotificationType, sub_type: Option<NotificationSubType>) -> bool {
    kind == NotificationType::DidChangeRenewalPref && sub_type == Some(NotificationSubType::Upgrade)
}
