//! Test helpers (the PHP `Testing\FakeResult` and `Testing\PayloadFactory`): ready-made results
//! and store payloads for a host's tests.

use money_for_rust_laravel::Money;
use serde_json::{Map, Value, json};

use crate::config::PurchasesConfig;
use crate::config::filled;
use crate::enums::{ResultType, Status};
use crate::result::ProviderResult;
use crate::time;

fn unique(prefix: &str) -> String {
    format!("{prefix}{}", laravel::str::uuid().simple())
}

/// Ready-made results, priced in USD and stamped now.
#[derive(Debug, Clone, Copy, Default)]
pub struct FakeResult;

impl FakeResult {
    /// A 9.99 USD purchase (`pi_…`).
    #[must_use]
    pub fn purchase(provider: &str, provider_id: Option<&str>, status: Status) -> ProviderResult {
        let id = provider_id.map_or_else(|| unique("pi_"), str::to_owned);
        priced(
            ProviderResult::new(provider, ResultType::Purchase, id.clone(), status).transaction_id(id),
            999,
        )
        .occurred_at(time::now())
    }

    /// A 19.99 USD subscription named `name` (`sub_…`), active from now for a month.
    #[must_use]
    pub fn subscription(
        provider: &str,
        provider_id: Option<&str>,
        status: Status,
        name: Option<&str>,
    ) -> ProviderResult {
        let id = provider_id.map_or_else(|| unique("sub_"), str::to_owned);
        let now = time::now();
        let mut result = priced(
            ProviderResult::new(provider, ResultType::Subscription, id.clone(), status).transaction_id(id),
            1999,
        )
        .active_from(now)
        .ends_at(time::plus_month(now))
        .occurred_at(now);
        if let Some(name) = name {
            result = result.name(name).product_id(name);
        }
        result
    }

    /// A 9.99 USD refund, or a chargeback (`re_…`).
    #[must_use]
    pub fn refund(provider: &str, provider_id: Option<&str>, chargeback: bool) -> ProviderResult {
        let id = provider_id.map_or_else(|| unique("re_"), str::to_owned);
        priced(
            ProviderResult::new(provider, ResultType::Refund, id.clone(), Status::Refunded).transaction_id(id),
            999,
        )
        .refund_reason(if chargeback {
            "fraudulent"
        } else {
            "requested_by_customer"
        })
        .chargeback(chargeback)
        .occurred_at(time::now())
    }
}

fn priced(result: ProviderResult, minor: i64) -> ProviderResult {
    match Money::of_minor(minor, "USD") {
        Ok(price) => result.price(price),
        Err(_) => result,
    }
}

/// Store payloads shaped like the real notifications.
#[derive(Debug, Clone, Copy, Default)]
pub struct PayloadFactory;

impl PayloadFactory {
    /// A decoded App Store Server Notification V2 payload.
    #[must_use]
    pub fn apple_notification(kind: &str, sub_type: Option<&str>, transaction_id: &str) -> Value {
        let mut payload = Map::new();
        payload.insert("notificationUUID".to_owned(), json!(format!("uuid-{transaction_id}")));
        payload.insert("notificationType".to_owned(), json!(kind));
        payload.insert("signedDate".to_owned(), json!(time::now().as_millisecond()));
        if let Some(sub_type) = sub_type {
            payload.insert("subtype".to_owned(), json!(sub_type));
        }
        payload.insert("version".to_owned(), json!("2.0"));
        payload.insert(
            "data".to_owned(),
            json!({
                "bundleId": "com.example.app",
                "bundleVersion": "1.0",
                "environment": "Sandbox",
                "transactionInfo": {
                    "bundleId": "com.example.app",
                    "environment": "Sandbox",
                    "transactionId": transaction_id,
                    "originalTransactionId": transaction_id,
                    "productId": "com.example.pro",
                    "type": "Auto-Renewable Subscription",
                    "inAppOwnershipType": "PURCHASED",
                    "price": 9990,
                    "currency": "USD",
                },
            }),
        );
        Value::Object(payload)
    }

    /// A Pub/Sub push envelope around a developer notification.
    #[must_use]
    pub fn google_envelope(notification: &Value) -> Value {
        json!({"message": {"data": crypto_for_rust_laravel::codec::base64url::encode(notification.to_string())}})
    }

    /// A subscription developer notification of `kind` for `token`.
    #[must_use]
    pub fn google_subscription_notification(kind: i64, token: &str) -> Value {
        json!({
            "version": "1.0",
            "packageName": google_package_name(),
            "eventTimeMillis": "1700000000000",
            "subscriptionNotification": {
                "version": "1.0",
                "notificationType": kind,
                "purchaseToken": token,
                "subscriptionId": "com.example.pro",
            },
        })
    }

    /// A voided-purchase developer notification.
    #[must_use]
    pub fn google_voided_notification(order_id: &str, token: &str) -> Value {
        json!({
            "version": "1.0",
            "packageName": google_package_name(),
            "eventTimeMillis": "1700000000000",
            "voidedPurchaseNotification": {
                "purchaseToken": token,
                "orderId": order_id,
                "productType": 1,
                "refundType": 1,
            },
        })
    }

    /// A Stripe event of `kind` around `object` (`evt_…`, created now).
    #[must_use]
    pub fn stripe_event(kind: &str, object: &Value) -> Value {
        json!({
            "id": unique("evt_"),
            "type": kind,
            "created": time::now().as_second(),
            "data": {"object": object},
        })
    }
}

fn google_package_name() -> String {
    let config = PurchasesConfig::current();
    filled(config.google_package_name.as_deref())
        .filter(|name| !crate::data::blank(name))
        .unwrap_or("com.example.app")
        .to_owned()
}
