//! Google's two trust paths (the PHP `Providers\Google\Auth`): service-account access tokens for
//! the Play Developer API (the JWT-bearer grant), and the proof that a Real-time Developer
//! Notification push came from Cloud Pub/Sub (OIDC and/or a URL token).

use std::fmt;
use std::time::Duration;

use crypto_for_rust_laravel::codec::base64url;
use crypto_for_rust_laravel::hash::{Digest, HashAlgorithm, constant_time_equals};
use crypto_for_rust_laravel::jose::{Claims, Json, JsonObject, Jwk, JwkKeyType, Jws};
use crypto_for_rust_laravel::signature::keys::RsaKey;
use crypto_for_rust_laravel::signature::{Algorithm, Rs};
use laravel::http::client;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::config::{PurchasesConfig, filled, filled_secret};
use crate::error::{PurchasesError, Result};
use crate::providers::ProviderRequest;
use crate::time;

const SCOPE: &str = "https://www.googleapis.com/auth/androidpublisher";
const TOKEN_CACHE_KEY: &str = "purchases:google:token";
/// Refresh a minute before Google's hour-long expiry.
const TOKEN_TTL_SECONDS: i64 = 3540;

/// Service-account credentials. Its `Debug` never shows the private key.
#[derive(Clone)]
pub(crate) struct ServiceAccountCredentials {
    pub client_email: String,
    private_key: String,
    pub token_uri: String,
}

impl fmt::Debug for ServiceAccountCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceAccountCredentials")
            .field("client_email", &self.client_email)
            .field("private_key", &"[redacted]")
            .field("token_uri", &self.token_uri)
            .finish()
    }
}

impl ServiceAccountCredentials {
    /// The configured credentials.
    pub(crate) fn from_config(config: &PurchasesConfig) -> Result<Self> {
        let email = filled(config.google_client_email.as_deref());
        let key = filled_secret(config.google_private_key.as_ref());
        let (Some(email), Some(key)) = (email, key) else {
            return Err(PurchasesError::verification(
                "Google service-account credentials are not configured.",
            ));
        };
        Ok(Self {
            client_email: email.to_owned(),
            private_key: key.to_owned(),
            token_uri: filled(Some(&config.google_token_uri))
                .unwrap_or("https://oauth2.googleapis.com/token")
                .to_owned(),
        })
    }

    fn cache_key(&self) -> String {
        format!(
            "{TOKEN_CACHE_KEY}:{}",
            Digest::new(HashAlgorithm::Sha1).hex(self.client_email.as_bytes())
        )
    }

    /// The RS256 JWT-bearer assertion.
    pub(crate) fn assertion(&self) -> Result<String> {
        let issued_at = time::now().as_second();
        let key = RsaKey::private(self.private_key.as_bytes())
            .map_err(|_| PurchasesError::verification("Invalid Google service-account private key."))?;
        let payload = json!({
            "iss": self.client_email,
            "scope": SCOPE,
            "aud": self.token_uri,
            "iat": issued_at,
            "exp": issued_at + 3600,
        });
        Jws.sign(&Map::new(), &payload, &Rs::with_key(key))
            .map_err(|_| PurchasesError::verification("Invalid Google service-account private key."))
    }

    /// A cached access token, minted when none is cached.
    pub(crate) async fn token(&self) -> Result<String> {
        if let Some(token) = laravel::cache::get::<String>(&self.cache_key())
            .await
            .map_err(PurchasesError::lift)?
        {
            return Ok(token);
        }
        self.fresh().await
    }

    /// A new access token now, bypassing (and refreshing) the cache.
    pub(crate) async fn fresh(&self) -> Result<String> {
        let token = self.request().await?;
        laravel::cache::put(&self.cache_key(), &token, TOKEN_TTL_SECONDS.seconds())
            .await
            .map_err(PurchasesError::lift)?;
        Ok(token)
    }

    async fn request(&self) -> Result<String> {
        let assertion = self.assertion()?;
        let response = client::post(&self.token_uri)
            .form([
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .ensure_successful()
            .send()
            .await
            .map_err(|error| crate::providers::store::store_error(&error))?;
        match response
            .json::<Value>()
            .ok()
            .and_then(|body| body.get("access_token").cloned())
        {
            Some(Value::String(token)) if !token.is_empty() => Ok(token),
            _ => Err(PurchasesError::verification(
                "Google token endpoint did not return an access token.",
            )),
        }
    }
}

/// Clock skew tolerated on `exp` / `iat`, in seconds.
pub const LEEWAY: u64 = 60;
/// The shortest interval between two JWKS fetches forced by an unknown `kid`.
pub const MIN_REFRESH_SECONDS: i64 = 60;
/// The two issuer spellings Google uses in its ID tokens.
pub const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
/// Where Google's signing keys are cached.
pub const JWKS_CACHE_KEY: &str = "purchases:google:push:jwks";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedKeys {
    fetched_at: i64,
    keys: Map<String, Value>,
}

/// Proves a push came from Google Cloud Pub/Sub. Fail-closed: with authentication on (the
/// default) and nothing configured, every push is refused.
pub(crate) async fn authenticate(request: &ProviderRequest, config: &PurchasesConfig) -> Result<()> {
    if !config.google_push_authenticate {
        return Ok(());
    }
    let audience = filled(config.google_push_audience.as_deref());
    let service_account = filled(config.google_push_service_account.as_deref());
    let token = filled_secret(config.google_push_token.as_ref());
    if audience.is_none() && service_account.is_none() && token.is_none() {
        return Err(PurchasesError::verification(
            "Google push authentication is not configured: set purchases.settings.google.push.audience and service_account_email (and/or token).",
        ));
    }
    if audience.is_none() != service_account.is_none() {
        return Err(PurchasesError::verification(
            "Google push OIDC authentication needs both purchases.settings.google.push.audience and service_account_email.",
        ));
    }
    if let Some(expected) = token {
        let given = request.query("token");
        let matches = matches!(given, Some(Value::String(given)) if constant_time_equals(expected, given));
        if !matches {
            return Err(PurchasesError::verification(
                "Google push token is missing or does not match.",
            ));
        }
    }
    if let (Some(audience), Some(service_account)) = (audience, service_account) {
        assert_oidc(request, config, audience, service_account).await?;
    }
    Ok(())
}

async fn assert_oidc(request: &ProviderRequest, config: &PurchasesConfig, audience: &str, account: &str) -> Result<()> {
    let bearer = request
        .bearer_token()
        .filter(|bearer| !bearer.is_empty())
        .ok_or_else(|| PurchasesError::verification("Google push request carries no OIDC bearer token."))?;
    let key = key(bearer, config).await?;
    let invalid = || PurchasesError::verification("Google push OIDC token is invalid.");
    let public = key.public_key().map_err(|_| invalid())?;
    let claims = Jws
        .verify(bearer, public.verifier().as_ref(), Algorithm::RS256)
        .map_err(|_| invalid())?;
    claims
        .assert_temporal_at(Duration::from_secs(LEEWAY), time::now())
        .map_err(|_| invalid())?;
    assert_claims(&claims, audience, account)
}

fn assert_claims(claims: &Claims, audience: &str, account: &str) -> Result<()> {
    let string = |name: &str| match claims.get(name) {
        Some(Json::String(value)) => Some(value.as_str()),
        _ => None,
    };
    if !string("iss").is_some_and(|issuer| ISSUERS.contains(&issuer)) {
        return Err(PurchasesError::verification(
            "Google push OIDC token was not issued by Google.",
        ));
    }
    if !string("aud").is_some_and(|aud| constant_time_equals(audience, aud)) {
        return Err(PurchasesError::verification(
            "Google push OIDC token has an unexpected audience.",
        ));
    }
    if string("email").is_none_or(|email| email.to_lowercase() != account.to_lowercase()) {
        return Err(PurchasesError::verification(
            "Google push OIDC token was not issued to the configured service account.",
        ));
    }
    if claims.get("email_verified") != Some(&Json::Bool(true)) {
        return Err(PurchasesError::verification(
            "Google push OIDC token carries an unverified email.",
        ));
    }
    Ok(())
}

async fn key(token: &str, config: &PurchasesConfig) -> Result<Jwk> {
    let kid = kid(token)?;
    let mut keys = keys(config, false).await?;
    if !keys.contains_key(&kid) {
        keys = keys_refreshed(config).await?;
    }
    let Some(Value::Object(members)) = keys.get(&kid) else {
        return Err(PurchasesError::verification(
            "Google push OIDC token is signed by an unknown key.",
        ));
    };
    let jwk = Jwk::from_members(&match Json::from_value(&Value::Object(members.clone())) {
        Json::Object(object) => object,
        _ => JsonObject::new(),
    })
    .map_err(|_| PurchasesError::verification("Google published a malformed signing key."))?;
    if jwk.key_type() != JwkKeyType::Rsa {
        return Err(PurchasesError::verification(
            "Google push OIDC token is signed by a non-RSA key.",
        ));
    }
    Ok(jwk)
}

/// The `kid` of the (not yet verified) header: it only picks the key.
fn kid(token: &str) -> Result<String> {
    let malformed = || PurchasesError::verification("Google push OIDC token is malformed.");
    let header = token.split('.').next().unwrap_or_default();
    let decoded = base64url::decode(header).map_err(|_| malformed())?;
    let decoded: Value = serde_json::from_slice(&decoded).map_err(|_| malformed())?;
    if depth(&decoded) > 4 {
        return Err(malformed());
    }
    match decoded.get("kid") {
        Some(Value::String(kid)) if !kid.is_empty() => Ok(kid.clone()),
        _ => Err(PurchasesError::verification(
            "Google push OIDC token names no signing key.",
        )),
    }
}

/// The nesting depth PHP's `json_decode` counts (a scalar is 1, `{}` is 1, `{"a":{}}` is 2… as
/// PHP: an array or object adds one to its deepest member).
fn depth(value: &Value) -> usize {
    match value {
        Value::Array(list) => 1 + list.iter().map(depth).max().unwrap_or(0),
        Value::Object(map) => 1 + map.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

async fn keys(config: &PurchasesConfig, refresh: bool) -> Result<Map<String, Value>> {
    let cached = laravel::cache::get::<CachedKeys>(JWKS_CACHE_KEY).await.ok().flatten();
    let now = time::now().as_second();
    if let Some(cached) = cached
        && (!refresh || now - cached.fetched_at < MIN_REFRESH_SECONDS)
    {
        return Ok(cached.keys);
    }
    let keys = fetch(config).await?;
    let ttl = config.google_push_jwks_cache_ttl.get();
    laravel::cache::put(
        JWKS_CACHE_KEY,
        CachedKeys {
            fetched_at: now,
            keys: keys.clone(),
        },
        time::seconds(ttl),
    )
    .await
    .map_err(PurchasesError::lift)?;
    Ok(keys)
}

async fn keys_refreshed(config: &PurchasesConfig) -> Result<Map<String, Value>> {
    keys(config, true).await
}

async fn fetch(config: &PurchasesConfig) -> Result<Map<String, Value>> {
    let url = filled(Some(&config.google_push_jwks_url)).unwrap_or("https://www.googleapis.com/oauth2/v3/certs");
    let failed = || PurchasesError::verification("Could not fetch Google's signing keys.");
    let response = client::get(url)
        .timeout(Duration::from_secs(10))
        .ensure_successful()
        .send()
        .await
        .map_err(|_| failed())?;
    let body = response.json::<Value>().map_err(|_| failed())?;
    let mut keys = Map::new();
    if let Some(Value::Array(list)) = body.get("keys") {
        for key in list {
            if let Some(Value::String(kid)) = key.get("kid")
                && !kid.is_empty()
                && key.is_object()
            {
                keys.insert(kid.clone(), key.clone());
            }
        }
    }
    if keys.is_empty() {
        return Err(PurchasesError::verification(
            "Google's signing-key set is empty or malformed.",
        ));
    }
    Ok(keys)
}
