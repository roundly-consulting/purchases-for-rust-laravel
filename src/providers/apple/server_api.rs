//! The App Store Server API (the PHP `AppStoreServerApi` + `AppStoreJwtFactory`): an ES256 JWT
//! per call, the transaction lookup, and the test notification that proves the credentials.

use crypto_for_rust_laravel::jose::Jws;
use crypto_for_rust_laravel::signature::Es;
use crypto_for_rust_laravel::signature::keys::EcKey;
use laravel::http::Method;
use laravel::http::client::{self, PendingRequest};
use serde_json::{Value, json};

use super::identity::AppIdentity;
use super::jws::AppleJwsVerifier;
use super::objects::TransactionInfo;
use crate::config::{PurchasesConfig, filled, filled_secret};
use crate::error::{PurchasesError, Result};
use crate::providers::store;
use crate::time;

const AUDIENCE: &str = "appstoreconnect-v1";
const LIFETIME: i64 = 1200;

/// The JWT the App Store Server API takes: `kid` in the header, `iss`, `iat`, `exp` (+1200 s),
/// `aud` and `bid` in the payload.
pub(crate) fn token(key_id: &str, issuer_id: &str, bundle_id: &str, private_key: &str) -> Result<String> {
    let invalid = || PurchasesError::verification("Invalid App Store Server API private key.");
    let issued_at = time::now().as_second();
    let key = EcKey::private(private_key.as_bytes()).map_err(|_| invalid())?;
    Jws.sign(
        &json!({"kid": key_id}),
        &json!({
            "iss": issuer_id,
            "iat": issued_at,
            "exp": issued_at + LIFETIME,
            "aud": AUDIENCE,
            "bid": bundle_id,
        }),
        &Es::new(key),
    )
    .map_err(|_| invalid())
}

fn request(method: Method, path: &str) -> Result<PendingRequest> {
    let config = PurchasesConfig::current();
    let credentials = (
        filled(config.apple_key_id.as_deref()),
        filled(config.apple_issuer_id.as_deref()),
        filled(config.apple_bundle_id.as_deref()),
        filled_secret(config.apple_private_key.as_ref()),
    );
    let (Some(key_id), Some(issuer_id), Some(bundle_id), Some(private_key)) = credentials else {
        return Err(PurchasesError::verification(
            "App Store Server API credentials are not configured.",
        ));
    };
    let token = token(key_id, issuer_id, bundle_id, private_key)?;
    let base = if config.apple_sandbox {
        filled(Some(&config.apple_api_sandbox_url)).unwrap_or("https://api.storekit-sandbox.itunes.apple.com")
    } else {
        filled(Some(&config.apple_api_live_url)).unwrap_or("https://api.storekit.itunes.apple.com")
    };
    Ok(client::request(method, format!("{}{path}", base.trim_end_matches('/')))
        .token(token)
        .ensure_successful())
}

/// Asks Apple for a test notification; its token proves the credentials work.
pub(crate) async fn request_test_notification() -> Result<String> {
    let response = request(Method::POST, "/inApps/v1/notifications/test")?
        .send()
        .await
        .map_err(|error| store::store_error(&error))?;
    match response
        .json::<Value>()
        .ok()
        .and_then(|body| body.get("testNotificationToken").cloned())
    {
        Some(Value::String(token)) if !token.is_empty() => Ok(token),
        _ => Err(PurchasesError::verification(
            "App Store Server API returned no test notification token.",
        )),
    }
}

/// Looks a transaction up, verifies Apple's signature on it, and checks it is this app's.
pub(crate) async fn transaction(verifier: &AppleJwsVerifier, transaction_id: &str) -> Result<TransactionInfo> {
    let path = format!(
        "/inApps/v1/transactions/{}",
        store::segments("Malformed Apple transaction id.", &[transaction_id])?
    );
    let response = request(Method::GET, &path)?
        .send()
        .await
        .map_err(|error| store::store_error(&error))?;
    let signed = match response
        .json::<Value>()
        .ok()
        .and_then(|body| body.get("signedTransactionInfo").cloned())
    {
        Some(Value::String(signed)) if !signed.is_empty() => signed,
        _ => {
            return Err(PurchasesError::verification(
                "App Store Server API returned no signed transaction info.",
            ));
        }
    };
    let token = verifier.verify_compact(&signed)?;
    let transaction = TransactionInfo::from_raw(token.claims);
    AppIdentity::from_config()?.assert_transaction(&transaction)?;
    Ok(transaction)
}
