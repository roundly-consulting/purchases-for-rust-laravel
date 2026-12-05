//! Stripe's REST API over the HTTP client (the PHP `StripeClient` and `BillingApi`): the pinned
//! API version, the secret key as a bearer token, form-encoded bodies, and errors that never
//! carry the key.

use std::fmt;
use std::sync::LazyLock;

use laravel::http::Method;
use laravel::http::client::{self, Error as ClientError, PendingRequest, Response};
use laravel::time::Timestamp;
use regex::Regex;
use serde_json::{Map, Value};

use super::form::{self, Encoding};
use super::{API_VERSION, DEFAULT_BASE_URL};
use crate::config::{PurchasesConfig, filled};
use crate::error::{PurchasesError, Result, StripeError};
use crate::providers::store::{rawurlencode, store_error};

static KEY_SHAPED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(?:sk|rk)_(?:test|live)_[A-Za-z0-9*]+|\bwhsec_[A-Za-z0-9*]+").ok());

/// The secret key, the base URL and the API version one call is sent with. Its `Debug` never
/// shows the key.
#[derive(Clone)]
pub(crate) struct StripeClient {
    secret: String,
    base_url: String,
    api_version: String,
}

impl fmt::Debug for StripeClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StripeClient")
            .field("secret", &"[redacted]")
            .field("base_url", &self.base_url)
            .field("api_version", &self.api_version)
            .finish()
    }
}

impl StripeClient {
    /// The client the settings describe, or `None` without a secret key.
    pub(crate) fn from_config(config: &PurchasesConfig) -> Option<Self> {
        let secret = config.stripe_secret()?.to_owned();
        Some(Self {
            secret,
            base_url: filled(Some(&config.stripe_base_url))
                .unwrap_or(DEFAULT_BASE_URL)
                .to_owned(),
            api_version: filled(Some(&config.stripe_api_version))
                .unwrap_or(API_VERSION)
                .to_owned(),
        })
    }

    /// A request to `path` (already encoded) with the key and the API version.
    pub(crate) fn request(&self, method: Method, path: &str) -> PendingRequest {
        client::request(method, format!("{}{path}", self.base_url.trim_end_matches('/')))
            .token(&self.secret)
            .header("Stripe-Version", &self.api_version)
    }

    /// `text` with the key, and anything shaped like a Stripe key or webhook secret, replaced.
    pub(crate) fn redact(&self, text: &str) -> String {
        let text = text.replace(&self.secret, "[redacted]");
        match KEY_SHAPED.as_ref() {
            Some(pattern) => pattern.replace_all(&text, "[redacted]").into_owned(),
            None => text,
        }
    }

    /// A webhook-time lookup (the PHP `request()->get()`): a refusal or an unreachable Stripe
    /// is a store error, with the key redacted.
    pub(crate) async fn get_json(
        &self,
        path: &str,
        query: Option<&Map<String, Value>>,
    ) -> Result<(Value, Option<String>)> {
        let mut url = path.to_owned();
        if let Some(query) = query.filter(|query| !query.is_empty()) {
            url = format!("{url}?{}", form::build(query, Encoding::Query));
        }
        let response = self
            .request(Method::GET, &url)
            .send()
            .await
            .map_err(|error| self.lookup_error(&error))?;
        if response.failed() {
            let error = ClientError::Status(Box::new(response));
            return Err(self.lookup_error(&error));
        }
        let date = response.header("date").map(str::to_owned);
        Ok((response.json::<Value>().unwrap_or(Value::Null), date))
    }

    fn lookup_error(&self, error: &ClientError) -> PurchasesError {
        match store_error(error) {
            PurchasesError::Store { status, message } => PurchasesError::Store {
                status,
                message: self.redact(&message),
            },
            other => other,
        }
    }
}

/// What a billing call answered: the decoded object and Stripe's `Date`.
#[derive(Debug, Clone, PartialEq)]
pub struct BillingResponse {
    /// The decoded object.
    pub body: Map<String, Value>,
    /// When Stripe answered (its `Date` header).
    pub date: Option<Timestamp>,
}

/// The outbound half of the Stripe provider (the PHP `BillingApi`): every write carries an
/// `Idempotency-Key`, a refusal is a typed [`StripeError`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BillingApi;

impl BillingApi {
    /// `GET path?query`.
    pub(crate) async fn get(path: &str, query: Value) -> Result<BillingResponse> {
        Self::send(Method::GET, path, query, None).await
    }

    /// `POST path` with a form body.
    pub(crate) async fn post(path: &str, params: Value, idempotency_key: Option<&str>) -> Result<BillingResponse> {
        Self::send(Method::POST, path, params, idempotency_key).await
    }

    /// `DELETE path?query`.
    pub(crate) async fn delete(path: &str, query: Value, idempotency_key: &str) -> Result<BillingResponse> {
        Self::send(Method::DELETE, path, query, Some(idempotency_key)).await
    }

    /// A path from ids a caller handed in, each percent-encoded so it stays one segment; an
    /// empty, `.` or `..` id is refused.
    pub(crate) fn path(segments: &[&str]) -> Result<String> {
        if segments.iter().any(|segment| matches!(*segment, "" | "." | "..")) {
            return Err(PurchasesError::billing("Malformed Stripe id."));
        }
        Ok(format!(
            "/{}",
            segments
                .iter()
                .map(|segment| rawurlencode(segment))
                .collect::<Vec<_>>()
                .join("/")
        ))
    }

    async fn send(method: Method, path: &str, params: Value, idempotency_key: Option<&str>) -> Result<BillingResponse> {
        let config = PurchasesConfig::current();
        let Some(client) = StripeClient::from_config(&config) else {
            return Err(PurchasesError::InvalidConfiguration(
                "[purchases.settings.stripe.secret] is not set: Stripe billing calls need the secret key.".to_owned(),
            ));
        };
        let params = match params {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        let key = idempotency_key.map(str::to_owned);
        let request = if method == Method::POST {
            client.request(method, path).body(
                form::build(&params, Encoding::Form),
                "application/x-www-form-urlencoded",
            )
        } else {
            let query = form::build(&params, Encoding::Query);
            let url = if query.is_empty() {
                path.to_owned()
            } else {
                format!("{path}?{query}")
            };
            client.request(method, &url)
        };
        let request = match &key {
            Some(key) => request.header("Idempotency-Key", key),
            None => request,
        };
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                return Err(StripeError::unreachable(&client.redact(&error.to_string()), key).into());
            }
        };
        Self::read(&client, &response, key)
    }

    fn read(client: &StripeClient, response: &Response, key: Option<String>) -> Result<BillingResponse> {
        let status = response.status().as_u16();
        let body = response.json::<Value>().ok();
        if response.failed() {
            let mut error = match body.as_ref().and_then(|body| body.get("error")) {
                Some(Value::Object(error)) => error.clone(),
                _ => Map::new(),
            };
            if let Some(Value::String(message)) = error.get("message").cloned() {
                error.insert("message".to_owned(), Value::String(client.redact(&message)));
            }
            let request_id = response
                .header("request-id")
                .filter(|id| !id.is_empty())
                .map(str::to_owned);
            return Err(StripeError::from_error(status, &error, request_id, key).into());
        }
        let body = match body {
            Some(Value::Object(body)) => body,
            Some(Value::Array(list)) if list.is_empty() => Map::new(),
            _ => return Err(StripeError::unreadable(status, key).into()),
        };
        Ok(BillingResponse {
            body,
            date: response.header("date").and_then(parse_http_date),
        })
    }
}

/// Stripe's `Date` header (`Sun, 15 Nov 2026 10:00:00 GMT`).
pub(crate) fn parse_http_date(date: &str) -> Option<Timestamp> {
    let date = date.trim();
    if date.is_empty() {
        return None;
    }
    laravel::time::fmt::rfc2822::parse(date)
        .ok()
        .map(|zoned| zoned.timestamp())
        .or_else(|| crate::time::parse_loose(date))
}
