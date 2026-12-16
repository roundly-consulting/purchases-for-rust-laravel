//! The Google Play provider: authenticated Real-time Developer Notification pushes, purchase
//! token verification (one-time products and subscriptionsv2) with optional acknowledgement.

mod auth;
pub mod money;
pub mod objects;

use laravel::http::Method;
use laravel::http::client::{self, PendingRequest, Response};
use package_toolkit_for_rust_laravel::async_trait;
use serde_json::Value;

pub use self::auth::{ISSUERS, JWKS_CACHE_KEY, LEEWAY, MIN_REFRESH_SECONDS};
pub use self::money::from_money;
pub use self::objects::*;

use self::auth::ServiceAccountCredentials;
use super::{Provider, ProviderRequest, store};
use crate::config::{PurchasesConfig, filled, filled_secret};
use crate::enums::{ResultType, Status};
use crate::error::{PurchasesError, Result};
use crate::result::{ConnectivityResult, ProviderResult};
use crate::time;

/// `voidedPurchaseNotification.refundType` `REFUND_TYPE_QUANTITY_BASED_PARTIAL_REFUND`.
const PARTIAL_REFUND: i64 = 2;

/// Play Developer API error reasons about the host's own setup (no client input can cause
/// them): a callback lookup never blames them on the client's token.
const APP_SETUP_REASONS: [&str; 1] = ["applicationNotFound"];

/// What a purchase token verified as.
#[derive(Debug, Clone, PartialEq)]
pub enum GooglePurchase {
    /// A one-time product.
    Product(ProductPurchase),
    /// A subscription.
    Subscription(SubscriptionPurchase),
}

/// The Google Play provider (`google`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Google;

impl Google {
    /// The provider.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Verifies a one-time product purchase, acknowledging it when `acknowledge` is on.
    ///
    /// # Errors
    ///
    /// Not configured, not purchased, or Google refused or was unreachable.
    pub async fn product(&self, product_id: &str, token: &str) -> Result<ProductPurchase> {
        let purchase = self.read_product(product_id, token, None).await?;
        self.accept_product(product_id, token, purchase).await
    }

    async fn read_product(&self, product_id: &str, token: &str, rejected: Option<&str>) -> Result<ProductPurchase> {
        let path = product_path(product_id, token)?;
        Ok(ProductPurchase::from_raw(object(self.get(&path, rejected).await?)))
    }

    async fn accept_product(
        &self,
        product_id: &str,
        token: &str,
        purchase: ProductPurchase,
    ) -> Result<ProductPurchase> {
        if !purchase.is_purchased() {
            return Err(PurchasesError::verification(
                "Google product purchase is not in a purchased state.",
            ));
        }
        if PurchasesConfig::current().google_acknowledge && !purchase.is_acknowledged() {
            self.acknowledge(&format!("{}:acknowledge", product_path(product_id, token)?))
                .await?;
        }
        Ok(purchase)
    }

    /// Verifies a subscriptionsv2 purchase, acknowledging it when `acknowledge` is on.
    ///
    /// # Errors
    ///
    /// Not configured, expired, or Google refused or was unreachable.
    pub async fn subscription(&self, token: &str) -> Result<SubscriptionPurchase> {
        let purchase = self.read_subscription(token, None).await?;
        self.accept_subscription(token, purchase).await
    }

    async fn accept_subscription(&self, token: &str, purchase: SubscriptionPurchase) -> Result<SubscriptionPurchase> {
        let over = match purchase.subscription_state {
            None => true,
            Some(state) => state.is_terminal() || (state == SubscriptionState::Canceled && !purchase.is_entitled()),
        };
        if over {
            return Err(PurchasesError::verification("Google subscription has expired."));
        }
        if PurchasesConfig::current().google_acknowledge && !purchase.is_acknowledged() {
            let product = purchase
                .product_id()
                .ok_or_else(|| PurchasesError::verification("Google subscription names no product to acknowledge."))?;
            self.acknowledge_subscription(token, &product).await?;
        }
        Ok(purchase)
    }

    async fn read_subscription(&self, token: &str, rejected: Option<&str>) -> Result<SubscriptionPurchase> {
        let path = path(&["purchases", "subscriptionsv2", "tokens", token])?;
        Ok(SubscriptionPurchase::from_raw(object(self.get(&path, rejected).await?)))
    }

    /// Acknowledges a subscription (through `purchases.subscriptions.acknowledge`, which takes the
    /// subscription's product id).
    ///
    /// # Errors
    ///
    /// Not configured, or Google refused or was unreachable.
    pub async fn acknowledge_subscription(&self, token: &str, subscription_id: &str) -> Result<()> {
        let path = path(&["purchases", "subscriptions", subscription_id, "tokens", token])?;
        self.acknowledge(&format!("{path}:acknowledge")).await
    }

    /// An acknowledgement is a message: the body is `{}`, never `[]`.
    async fn acknowledge(&self, path: &str) -> Result<()> {
        request(Method::POST, path)
            .await?
            .body("{}", "application/json")
            .send()
            .await
            .map_err(|error| store::store_error(&error))?;
        Ok(())
    }

    /// The access token is fetched first, so a refused service account is never reported as a
    /// rejected token; only Google's answer to the GET is judged.
    async fn get(&self, path: &str, rejected: Option<&str>) -> Result<Value> {
        let pending = request(Method::GET, path).await?;
        let response = pending.send().await;
        let response = match rejected {
            None => response.map_err(|error| store::store_error(&error))?,
            Some(rejected) => store::look_up(response, rejected, Some(about_the_app))?,
        };
        Ok(response.json::<Value>().unwrap_or(Value::Null))
    }

    /// Decodes a Real-time Developer Notification pushed through Cloud Pub/Sub, after proving
    /// the push came from Google.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for a push that fails authentication or carries no
    /// readable notification.
    pub async fn notification(&self, request: &ProviderRequest) -> Result<DeveloperNotification> {
        auth::authenticate(request, &PurchasesConfig::current()).await?;
        let data = match request.input("message.data") {
            Some(Value::String(data)) if !data.is_empty() => data.clone(),
            _ => return Err(PurchasesError::verification("Missing Google Pub/Sub message data.")),
        };
        let decoded = decode_message_data(&data)?;
        match serde_json::from_slice::<Value>(&decoded) {
            Ok(Value::Object(decoded)) => Ok(DeveloperNotification::from_raw(decoded)),
            _ => Err(PurchasesError::verification(
                "Malformed Google developer notification payload.",
            )),
        }
    }

    /// Verifies a purchase token your app sent up: `productId` for a one-time product, none for
    /// a subscription. Nothing about the request is authenticated: call it from your own
    /// (authenticated) route, never the webhook.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::Verification`] for malformed input, a token Google rejects, or a
    /// purchase that isn't (or no longer is) the customer's; a store error otherwise.
    pub async fn callback(&self, request: &ProviderRequest) -> Result<GooglePurchase> {
        let token = purchase_token(request)?;
        let product = product_id(request)?;
        if let Some(product) = product {
            let rejected = Some("Google rejected the purchase token or product id.");
            let purchase = self.read_product(&product, &token, rejected).await?;
            return Ok(GooglePurchase::Product(
                self.accept_product(&product, &token, purchase).await?,
            ));
        }
        let purchase = self
            .read_subscription(&token, Some("Google rejected the purchase token."))
            .await?;
        Ok(GooglePurchase::Subscription(
            self.accept_subscription(&token, purchase).await?,
        ))
    }

    /// Verifies a purchase token (see [`callback`](Self::callback)) and maps it into a result;
    /// record it with `purchases().sync_with_owner(result, user)`, which links it to that owner.
    ///
    /// # Errors
    ///
    /// As [`callback`](Self::callback).
    pub async fn callback_result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        let purchase = self.callback(request).await?;
        let token = purchase_token(request)?;
        Ok(match purchase {
            GooglePurchase::Product(purchase) => {
                let mut result = ProviderResult::new(
                    "google",
                    ResultType::Purchase,
                    purchase.order_id.clone().unwrap_or(token),
                    Status::Completed,
                );
                result.transaction_id.clone_from(&purchase.order_id);
                result.name.clone_from(&purchase.product_id);
                result.product_id.clone_from(&purchase.product_id);
                result.active_from = purchase.purchase_time;
                result.raw = purchase.raw;
                result.occurred_at = Some(time::now());
                result
            }
            GooglePurchase::Subscription(purchase) => subscription_result(&token, purchase, None),
        })
    }

    // One PHP method (`Google::notificationResult()`), kept whole so the two read side by side.
    #[allow(clippy::too_many_lines)]
    async fn notification_result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        let notification = self.notification(request).await?;
        let event_id = message_id(request);
        let package = package_name()?;
        if notification.package_name.as_deref() != Some(package.as_str()) {
            let provider_id = notification
                .subscription_notification
                .as_ref()
                .and_then(|n| n.purchase_token.clone())
                .or_else(|| {
                    notification
                        .voided_purchase_notification
                        .as_ref()
                        .and_then(|n| n.order_id.clone())
                })
                .or_else(|| {
                    notification
                        .voided_purchase_notification
                        .as_ref()
                        .and_then(|n| n.purchase_token.clone())
                })
                .or_else(|| {
                    notification
                        .one_time_product_notification
                        .as_ref()
                        .and_then(|n| n.purchase_token.clone())
                })
                .unwrap_or_default();
            let mut result = ProviderResult::new("google", ResultType::Notification, provider_id, Status::Processing);
            result.raw = notification.raw;
            result.occurred_at = notification.event_time;
            result.event_id = event_id;
            return Ok(result);
        }
        if let Some(voided) = &notification.voided_purchase_notification {
            let provider_id = voided
                .order_id
                .clone()
                .or_else(|| voided.purchase_token.clone())
                .unwrap_or_default();
            let status = if voided.refund_type == Some(PARTIAL_REFUND) {
                Status::Completed
            } else {
                Status::Refunded
            };
            let mut result = ProviderResult::new("google", ResultType::Refund, provider_id, status);
            result.transaction_id.clone_from(&voided.order_id);
            result.refund_reason = voided.refund_type.map(|kind| kind.to_string());
            result.raw.clone_from(&notification.raw);
            result.occurred_at = notification.event_time;
            result.event_id = event_id;
            return Ok(result);
        }
        let subscription = notification.subscription_notification.as_ref();
        let kind = subscription.and_then(|n| n.notification_type);
        let token = subscription.and_then(|n| n.purchase_token.clone());
        let subscription_id = subscription.and_then(|n| n.subscription_id.clone());
        let result_type = match kind {
            None => ResultType::Notification,
            Some(kind) if kind.is_informational() => ResultType::Notification,
            Some(kind) if kind.is_refund() => ResultType::Refund,
            Some(_) => ResultType::Subscription,
        };
        if result_type == ResultType::Subscription
            && let Some(token) = token.as_deref().filter(|token| !token.is_empty())
        {
            let path = path(&["purchases", "subscriptionsv2", "tokens", token])?;
            let response = self::request(Method::GET, &path).await?.send().await;
            match response {
                Ok(response) => {
                    let purchase =
                        SubscriptionPurchase::from_raw(object(response.json::<Value>().unwrap_or(Value::Null)));
                    let mut result = subscription_result(
                        token,
                        purchase,
                        Some((notification.raw.clone(), notification.event_time)),
                    );
                    result.event_id = event_id;
                    return Ok(result);
                }
                // 410 Gone: expired too long ago for Google to keep; the RTDN is all there is.
                Err(error)
                    if error
                        .response()
                        .is_some_and(|response| response.status().as_u16() == 410) => {}
                Err(error) => return Err(store::store_error(&error)),
            }
        }
        let mut result = ProviderResult::new(
            "google",
            result_type,
            token.unwrap_or_default(),
            kind.map_or(Status::Processing, NotificationType::status),
        );
        result.name.clone_from(&subscription_id);
        result.product_id = subscription_id;
        result.raw = notification.raw;
        result.refund_reason = kind.filter(|kind| kind.is_refund()).map(|kind| kind.name().to_owned());
        result.occurred_at = notification.event_time;
        result.event_id = event_id;
        Ok(result)
    }
}

#[async_trait]
impl Provider for Google {
    fn id(&self) -> String {
        "google".to_owned()
    }

    /// Only an authenticated Pub/Sub push: a client's purchase token goes through
    /// [`Google::callback_result`] instead.
    async fn result(&self, request: &ProviderRequest) -> Result<ProviderResult> {
        self.notification_result(request).await
    }

    /// Exchanges the service-account credentials for a fresh access token.
    async fn verify_connectivity(&self) -> Option<ConnectivityResult> {
        let outcome = match ServiceAccountCredentials::from_config(&PurchasesConfig::current()) {
            Ok(credentials) => credentials.fresh().await.map(|_| ()),
            Err(error) => Err(error),
        };
        Some(match outcome {
            Ok(()) => ConnectivityResult::ok("Google service-account credentials are valid."),
            Err(error) => ConnectivityResult::failed(error.to_string()),
        })
    }

    fn is_configured(&self) -> bool {
        let config = PurchasesConfig::current();
        let push_authenticated = !config.google_push_authenticate
            || filled_secret(config.google_push_token.as_ref()).is_some()
            || (filled(config.google_push_audience.as_deref()).is_some()
                && filled(config.google_push_service_account.as_deref()).is_some());
        filled(config.google_package_name.as_deref()).is_some()
            && filled(config.google_client_email.as_deref()).is_some()
            && push_authenticated
    }
}

/// A subscription as subscriptionsv2 reports it now. For an RTDN the raw payload keeps the
/// notification, with the subscription under `subscriptionPurchase`, ordered by the RTDN's
/// event time.
fn subscription_result(
    token: &str,
    purchase: SubscriptionPurchase,
    notification: Option<(serde_json::Map<String, Value>, Option<laravel::time::Timestamp>)>,
) -> ProviderResult {
    let mut result = ProviderResult::new("google", ResultType::Subscription, token, purchase.status());
    result.transaction_id.clone_from(&purchase.latest_order_id);
    result.name = purchase.product_id();
    result.product_id = purchase.product_id();
    result.price = purchase.price();
    result.active_from = purchase.start_time;
    result.ends_at = purchase.expiry_time();
    match notification {
        None => {
            result.raw = purchase.raw;
            result.occurred_at = Some(time::now());
        }
        Some((mut raw, event_time)) => {
            if !raw.contains_key("subscriptionPurchase") {
                raw.insert("subscriptionPurchase".to_owned(), Value::Object(purchase.raw));
            }
            result.raw = raw;
            result.occurred_at = Some(event_time.unwrap_or_else(time::now));
        }
    }
    result
}

/// A Play Developer API request with the base URL and a bearer access token.
async fn request(method: Method, path: &str) -> Result<PendingRequest> {
    let config = PurchasesConfig::current();
    let credentials = ServiceAccountCredentials::from_config(&config)?;
    let base = filled(Some(&config.google_base_url)).unwrap_or("https://androidpublisher.googleapis.com");
    let token = credentials.token().await?;
    Ok(client::request(method, format!("{}{path}", base.trim_end_matches('/')))
        .token(token)
        .header("Accept", "application/json")
        .ensure_successful())
}

fn package_name() -> Result<String> {
    filled(PurchasesConfig::current().google_package_name.as_deref())
        .map(str::to_owned)
        .ok_or_else(|| PurchasesError::verification("Google package name is not configured."))
}

/// A path under this app; every segment percent-encoded, an empty, `.` or `..` one refused.
fn path(segments: &[&str]) -> Result<String> {
    let package = package_name()?;
    let mut all = vec![package.as_str()];
    all.extend_from_slice(segments);
    Ok(format!(
        "/androidpublisher/v3/applications/{}",
        store::segments("Malformed Google id.", &all)?
    ))
}

fn product_path(product_id: &str, token: &str) -> Result<String> {
    path(&["purchases", "products", product_id, "tokens", token])
}

fn object(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    }
}

/// Whether Google's error answer names one of [`APP_SETUP_REASONS`].
fn about_the_app(response: &Response) -> bool {
    let Ok(body) = response.json::<Value>() else {
        return false;
    };
    let Some(Value::Array(errors)) =
        crate::data_set::get(body.as_object().unwrap_or(&serde_json::Map::new()), "error.errors").cloned()
    else {
        return false;
    };
    errors.iter().any(|error| {
        error
            .get("reason")
            .and_then(Value::as_str)
            .is_some_and(|reason| APP_SETUP_REASONS.contains(&reason))
    })
}

/// Pub/Sub's padded standard base64 first, then (strict) base64url.
fn decode_message_data(data: &str) -> Result<Vec<u8>> {
    use crypto_for_rust_laravel::codec::{base64, base64url};
    base64::decode(data).or_else(|_| {
        base64url::decode(data)
            .map_err(|_| PurchasesError::verification("Malformed Google developer notification payload."))
    })
}

fn message_id(request: &ProviderRequest) -> Option<String> {
    ["message.messageId", "message.message_id"]
        .into_iter()
        .find_map(|key| match request.input(key) {
            Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
            _ => None,
        })
}

fn product_id(request: &ProviderRequest) -> Result<Option<String>> {
    match request.input("productId") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) if id.is_empty() => Ok(None),
        Some(Value::String(id)) => Ok(Some(id.clone())),
        Some(_) => Err(PurchasesError::verification("Malformed Google product id.")),
    }
}

fn purchase_token(request: &ProviderRequest) -> Result<String> {
    match request.input("purchaseToken") {
        Some(Value::String(token)) if !token.is_empty() => Ok(token.clone()),
        _ => Err(PurchasesError::verification(
            "Missing or malformed Google purchase token.",
        )),
    }
}
