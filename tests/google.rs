//! The Google Play provider: authenticated Pub/Sub pushes (shared token, OIDC), the Android
//! Publisher API with a service-account token, purchase token callbacks and connectivity.

mod common;

use std::sync::LazyLock;

use crypto_for_rust_laravel::jose::{Jwk, Jws};
use crypto_for_rust_laravel::signature::Rs;
use crypto_for_rust_laravel::signature::keys::{PublicKey, RsaKey};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use purchases_for_rust_laravel::providers::google::Google;
use purchases_for_rust_laravel::testing::PayloadFactory;
use purchases_for_rust_laravel::{Provider, ProviderRequest, PurchasesError, ResultType, Status};
use serde_json::{Value, json};

/// One RSA key per test binary: the service account's, and the push OIDC signer's.
static KEY: LazyLock<RsaKey> = LazyLock::new(|| RsaKey::generate(2048).unwrap_or_else(|error| panic!("{error}")));

fn pem() -> String {
    KEY.private_pem().map_or_else(|_| String::new(), |pem| pem.to_string())
}

fn api_app(extra: &[(&str, &str)]) -> Application {
    let pem = pem();
    let mut envs: Vec<(&str, &str)> = vec![
        ("PURCHASES_GOOGLE_CLIENT_EMAIL", "svc@app.iam.gserviceaccount.com"),
        ("PURCHASES_GOOGLE_PRIVATE_KEY", pem.as_str()),
    ];
    envs.extend_from_slice(extra);
    common::configure_with(&envs).create()
}

fn create_api() -> Application {
    api_app(&[])
}

fn create_oidc() -> Application {
    api_app(&[
        ("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", "true"),
        (
            "PURCHASES_GOOGLE_PUSH_AUDIENCE",
            "https://app.test/purchases/webhooks/google",
        ),
        (
            "PURCHASES_GOOGLE_PUSH_SERVICE_ACCOUNT",
            "Pusher@app.iam.gserviceaccount.com",
        ),
    ])
}

fn create_shared_token() -> Application {
    api_app(&[
        ("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", "true"),
        ("PURCHASES_GOOGLE_PUSH_TOKEN", "s3cret"),
    ])
}

fn create_half_oidc() -> Application {
    api_app(&[
        ("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", "true"),
        ("PURCHASES_GOOGLE_PUSH_AUDIENCE", "aud"),
    ])
}

fn create_unauthenticated_push() -> Application {
    api_app(&[("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", "true")])
}

fn subscription_v2(state: &str, acknowledged: bool) -> Value {
    json!({
        "kind": "androidpublisher#subscriptionPurchaseV2",
        "subscriptionState": state,
        "latestOrderId": "GPA.1",
        "startTime": "2026-11-01T00:00:00Z",
        "acknowledgementState": if acknowledged { "ACKNOWLEDGEMENT_STATE_ACKNOWLEDGED" } else { "ACKNOWLEDGEMENT_STATE_PENDING" },
        "lineItems": [{
            "productId": "gold",
            "expiryTime": "2099-12-01T00:00:00Z",
            "autoRenewingPlan": {"recurringPrice": {"units": "4", "nanos": 990_000_000, "currencyCode": "EUR"}},
        }],
    })
}

fn push(notification: &Value) -> ProviderRequest {
    let mut envelope = PayloadFactory::google_envelope(notification);
    envelope["message"]["messageId"] = json!("msg-7");
    ProviderRequest::json(&envelope)
}

fn renewed() -> Value {
    PayloadFactory::google_subscription_notification(2, "tok-1")
}

fn token_endpoint(request: &Request) -> bool {
    request
        .url()
        .to_string()
        .starts_with("https://oauth2.googleapis.com/token")
}

#[laravel::test(app = create_api)]
async fn a_subscription_push_reads_the_subscription_with_a_cached_token(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake()
        .with(
            "oauth2.googleapis.com/*",
            json!({"access_token": "ya29.token", "expires_in": 3599}),
        )
        .with(
            "androidpublisher.googleapis.com/*",
            subscription_v2("SUBSCRIPTION_STATE_ACTIVE", true),
        );
    let google = Google::new();
    let result = google.result(&push(&renewed())).await?;
    assert_eq!(result.kind, ResultType::Subscription);
    assert_eq!(result.provider_id, "tok-1");
    assert_eq!(result.status, Status::Completed);
    assert_eq!(result.event_id.as_deref(), Some("msg-7"));
    assert_eq!(
        result.price.as_ref().map(ToString::to_string).as_deref(),
        Some("4.99 EUR")
    );
    assert!(result.raw.contains_key("subscriptionPurchase"));
    google.result(&push(&renewed())).await?;
    let tokens = http.sent().iter().filter(|request| token_endpoint(request)).count();
    assert_eq!(tokens, 1, "the access token is cached");
    http.assert_sent(|request| {
        request
            .url()
            .to_string()
            .contains("/applications/com.example.app/purchases/subscriptionsv2/tokens/tok-1")
            && request.has_header("authorization", "Bearer ya29.token")
    });
    Ok(())
}

#[laravel::test(app = create_api)]
async fn a_subscription_google_forgot_falls_back_to_the_notification(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake()
        .with("oauth2.googleapis.com/*", json!({"access_token": "ya29.token"}))
        .with("androidpublisher.googleapis.com/*", 410);
    let result = Google::new()
        .result(&push(&PayloadFactory::google_subscription_notification(13, "tok-2")))
        .await?;
    assert_eq!(result.kind, ResultType::Subscription);
    assert_eq!(result.provider_id, "tok-2");

    let _http = client::fake()
        .with("oauth2.googleapis.com/*", json!({"access_token": "ya29.token"}))
        .with("androidpublisher.googleapis.com/*", 500);
    assert!(Google::new().result(&push(&renewed())).await.is_err());
    Ok(())
}

#[laravel::test(app = create_api)]
async fn a_token_endpoint_without_a_token_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("oauth2.googleapis.com/*", json!({"error": "invalid_grant"}));
    let error = Google::new().result(&push(&renewed())).await.expect_err("no token");
    assert_eq!(
        error.to_string(),
        "Google token endpoint did not return an access token."
    );
    let connectivity = Google::new().verify_connectivity().await.expect("a check");
    assert!(!connectivity.ok);
    let _http = client::fake().with("oauth2.googleapis.com/*", json!({"access_token": "ya29"}));
    assert!(Google::new().verify_connectivity().await.expect("a check").ok);
    Ok(())
}

#[laravel::test(app = create_api)]
async fn a_voided_purchase_and_a_test_need_no_api(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake();
    let refund = Google::new()
        .result(&push(&PayloadFactory::google_voided_notification("GPA.9", "tok-9")))
        .await?;
    assert_eq!(refund.kind, ResultType::Refund);
    assert_eq!(refund.provider_id, "GPA.9");
    let test = json!({"version": "1.0", "packageName": "com.example.app", "eventTimeMillis": "1763200000000", "testNotification": {"version": "1.0"}});
    assert_eq!(Google::new().result(&push(&test)).await?.kind, ResultType::Notification);
    http.assert_nothing_sent();
    for body in [
        json!({}),
        json!({"message": {"data": "%%%"}}),
        json!({"message": {"data": "WzFd"}}),
    ] {
        assert!(
            matches!(
                Google::new().result(&ProviderRequest::json(&body)).await,
                Err(PurchasesError::Verification(_))
            ),
            "{body}"
        );
    }
    Ok(())
}

#[laravel::test(app = create_api)]
async fn a_purchase_token_callback_verifies_and_acknowledges(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake()
        .with("oauth2.googleapis.com/*", json!({"access_token": "ya29.token"}))
        .with("*:acknowledge", json!({}))
        .with(
            "androidpublisher.googleapis.com/*/products/*",
            json!({"purchaseState": 0, "consumptionState": 0, "orderId": "GPA.2", "purchaseTimeMillis": "1763200000000", "acknowledgementState": 0, "productId": "coins"}),
        )
        .with("androidpublisher.googleapis.com/*/subscriptionsv2/*", subscription_v2("SUBSCRIPTION_STATE_ACTIVE", false));
    let google = Google::new();
    let product = google
        .callback_result(&ProviderRequest::json(
            &json!({"purchaseToken": "tok-p", "productId": "coins"}),
        ))
        .await?;
    assert_eq!(product.kind, ResultType::Purchase);
    assert_eq!(product.provider_id, "GPA.2");
    let subscription = google
        .callback_result(&ProviderRequest::json(&json!({"purchaseToken": "tok-s"})))
        .await?;
    assert_eq!(subscription.kind, ResultType::Subscription);
    let acknowledged = http
        .sent()
        .iter()
        .filter(|request| request.url().to_string().ends_with(":acknowledge"))
        .count();
    assert_eq!(acknowledged, 2);
    for body in [
        json!({}),
        json!({"purchaseToken": ""}),
        json!({"purchaseToken": "t", "productId": 5}),
    ] {
        assert!(google.callback(&ProviderRequest::json(&body)).await.is_err(), "{body}");
    }
    let _http = client::fake()
        .with("oauth2.googleapis.com/*", json!({"access_token": "ya29.token"}))
        .with(
            "androidpublisher.googleapis.com/*",
            subscription_v2("SUBSCRIPTION_STATE_EXPIRED", true),
        );
    let error = google
        .callback(&ProviderRequest::json(&json!({"purchaseToken": "tok-s"})))
        .await
        .expect_err("expired");
    assert_eq!(error.to_string(), "Google subscription has expired.");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_api_needs_service_account_credentials(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error = Google::new().result(&push(&renewed())).await.expect_err("unconfigured");
    assert_eq!(
        error.to_string(),
        "Google service-account credentials are not configured."
    );
    assert!(!Google::new().is_configured());
    Ok(())
}

/// A Google-shaped OIDC token signed with the test key.
fn oidc(claims: &Value, kid: &str) -> String {
    Jws.sign(&json!({"kid": kid}), claims, &Rs::with_key(KEY.clone()))
        .unwrap_or_default()
}

fn jwks(kid: &str) -> Value {
    let jwk = Jwk::from_public_key(&PublicKey::Rsa(KEY.clone()));
    let mut members: serde_json::Map<String, Value> = jwk
        .members()
        .iter()
        .map(|(key, value)| (key.clone(), json!(value)))
        .collect();
    members.insert("kid".to_owned(), json!(kid));
    json!({"keys": [Value::Object(members)]})
}

fn claims(now: i64) -> Value {
    json!({
        "iss": "https://accounts.google.com", "aud": "https://app.test/purchases/webhooks/google",
        "email": "pusher@app.iam.gserviceaccount.com", "email_verified": true,
        "iat": now, "exp": now + 3600,
    })
}

fn bearer(token: &str) -> ProviderRequest {
    let mut envelope = PayloadFactory::google_envelope(&PayloadFactory::google_voided_notification("GPA.1", "t"));
    envelope["message"]["messageId"] = json!("m");
    ProviderRequest::json(&envelope).header("Authorization", format!("Bearer {token}"))
}

#[laravel::test(app = create_oidc)]
async fn an_oidc_push_is_verified_against_googles_keys(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake().with("www.googleapis.com/oauth2/v3/certs", jwks("k1"));
    let now = laravel::now().timestamp().as_second();
    let google = Google::new();
    assert_eq!(
        google.result(&bearer(&oidc(&claims(now), "k1"))).await?.kind,
        ResultType::Refund
    );
    // The key set is cached.
    google.result(&bearer(&oidc(&claims(now), "k1"))).await?;
    http.assert_sent_count(1);

    let refusals = [
        (
            json!({"aud": "https://evil.test"}),
            "Google push OIDC token has an unexpected audience.",
        ),
        (
            json!({"iss": "https://evil.test"}),
            "Google push OIDC token was not issued by Google.",
        ),
        (
            json!({"email": "other@x.test"}),
            "Google push OIDC token was not issued to the configured service account.",
        ),
        (
            json!({"email_verified": false}),
            "Google push OIDC token carries an unverified email.",
        ),
        (json!({"exp": now - 3600}), "Google push OIDC token is invalid."),
    ];
    for (change, message) in refusals {
        let mut token = claims(now);
        if let (Some(token), Some(change)) = (token.as_object_mut(), change.as_object()) {
            token.extend(change.clone());
        }
        let error = google.result(&bearer(&oidc(&token, "k1"))).await.expect_err(message);
        assert_eq!(error.to_string(), message);
    }
    let error = google
        .result(&bearer(&oidc(&claims(now), "k-unknown")))
        .await
        .expect_err("unknown key");
    assert_eq!(error.to_string(), "Google push OIDC token is signed by an unknown key.");
    let error = google.result(&bearer("not-a-token")).await.expect_err("malformed");
    assert_eq!(error.to_string(), "Google push OIDC token is malformed.");
    let error = google.result(&bearer("")).await.expect_err("no bearer");
    assert_eq!(error.to_string(), "Google push request carries no OIDC bearer token.");
    Ok(())
}

#[laravel::test(app = create_oidc)]
async fn an_unreadable_key_set_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("www.googleapis.com/*", json!({"keys": []}));
    let now = laravel::now().timestamp().as_second();
    let error = Google::new()
        .result(&bearer(&oidc(&claims(now), "k1")))
        .await
        .expect_err("empty");
    assert_eq!(error.to_string(), "Google's signing-key set is empty or malformed.");
    let _http = client::fake().with("www.googleapis.com/*", 503);
    let error = Google::new()
        .result(&bearer(&oidc(&claims(now), "k1")))
        .await
        .expect_err("down");
    assert_eq!(error.to_string(), "Could not fetch Google's signing keys.");
    Ok(())
}

#[laravel::test(app = create_shared_token)]
async fn a_shared_push_token_must_match(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let notification = PayloadFactory::google_voided_notification("GPA.1", "t");
    let request = push(&notification).query_string("token=s3cret");
    assert_eq!(Google::new().result(&request).await?.kind, ResultType::Refund);
    let error = Google::new()
        .result(&push(&notification).query_string("token=nope"))
        .await
        .expect_err("wrong");
    assert_eq!(error.to_string(), "Google push token is missing or does not match.");
    assert!(Google::new().is_configured());
    Ok(())
}

#[laravel::test(app = create_half_oidc)]
async fn half_an_oidc_setup_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error = Google::new().result(&push(&renewed())).await.expect_err("half");
    assert_eq!(
        error.to_string(),
        "Google push OIDC authentication needs both purchases.settings.google.push.audience and service_account_email."
    );
    Ok(())
}

#[laravel::test(app = create_unauthenticated_push)]
async fn push_authentication_must_be_configured(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error = Google::new().result(&push(&renewed())).await.expect_err("unconfigured");
    assert!(
        error
            .to_string()
            .starts_with("Google push authentication is not configured"),
        "{error}"
    );
    assert!(!Google::new().is_configured());
    Ok(())
}

fn create_oidc_with_a_huge_key_ttl() -> Application {
    api_app(&[
        ("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", "true"),
        (
            "PURCHASES_GOOGLE_PUSH_AUDIENCE",
            "https://app.test/purchases/webhooks/google",
        ),
        (
            "PURCHASES_GOOGLE_PUSH_SERVICE_ACCOUNT",
            "Pusher@app.iam.gserviceaccount.com",
        ),
        ("PURCHASES_GOOGLE_PUSH_JWKS_CACHE_TTL", "999999999999999"),
    ])
}

/// A key-set cache TTL past jiff's span range passes boot validation: the keys are cached as
/// long as jiff can express, never a panic on the first push.
#[laravel::test(app = create_oidc_with_a_huge_key_ttl)]
async fn a_huge_key_set_ttl_never_panics(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("www.googleapis.com/oauth2/v3/certs", jwks("k1"));
    let now = laravel::now().timestamp().as_second();
    assert_eq!(
        Google::new().result(&bearer(&oidc(&claims(now), "k1"))).await?.kind,
        ResultType::Refund
    );
    Ok(())
}
