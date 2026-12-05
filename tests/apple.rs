//! The App Store provider: signed notifications against a test chain, the trust checks, the
//! mapping into results, verifyReceipt and the App Store Server API.

mod common;

use std::sync::LazyLock;

use crypto_for_rust_laravel::hash::HashAlgorithm;
use crypto_for_rust_laravel::jose::Jws;
use crypto_for_rust_laravel::signature::Es;
use crypto_for_rust_laravel::signature::keys::EcKeys;
use crypto_for_rust_laravel::x509::{Certificate, Chain};
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use purchases_for_rust_laravel::providers::apple::{self, Apple, AppleJwsVerifier};
use purchases_for_rust_laravel::{Provider, ProviderRequest, PurchasesError, ResultType, Status};
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, CustomExtension, DnType, IsCa, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use serde_json::{Value, json};

/// An Apple-shaped chain minted once per test binary (root → intermediate → leaf, P-256, the
/// intermediate and leaf carrying Apple's marker OIDs, valid 2026-09-28 to 2036-09-28), and a rogue
/// one of the same shape no test pins. Minted rather than committed: no private key is checked in.
struct Minted {
    chain: Vec<String>,
    leaf_key: String,
    rogue: Vec<String>,
    rogue_key: String,
    pins: Vec<String>,
}

static MINTED: LazyLock<Minted> = LazyLock::new(|| {
    let (chain, leaf_key) = mint("Test");
    let (rogue, rogue_key) = mint("Rogue");
    let pins = Chain::from_x5c(&chain)
        .unwrap_or_else(|error| panic!("{error}"))
        .fingerprints(HashAlgorithm::Sha1)
        .into_iter()
        .skip(1)
        .collect();
    Minted {
        chain,
        leaf_key,
        rogue,
        rogue_key,
        pins,
    }
});

/// A chain as `x5c` (leaf first) and the leaf's PKCS#8 key.
fn mint(name: &str) -> (Vec<String>, String) {
    let params = |common_name: &str, ca: bool, marker: Option<&[u64]>| {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap_or_else(|error| panic!("{error}"));
        params.distinguished_name.push(DnType::CommonName, common_name);
        params.not_before = rcgen::date_time_ymd(2026, 9, 28);
        params.not_after = rcgen::date_time_ymd(2036, 9, 28);
        if ca {
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        }
        if let Some(oid) = marker {
            params
                .custom_extensions
                .push(CustomExtension::from_oid_content(oid, vec![0x05, 0x00]));
        }
        params
    };
    let key = || KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap_or_else(|error| panic!("{error}"));
    let root = CertifiedIssuer::self_signed(params(&format!("{name} Apple Root"), true, None), key())
        .unwrap_or_else(|error| panic!("{error}"));
    let intermediate = CertifiedIssuer::signed_by(
        params(
            &format!("{name} Apple WWDR"),
            true,
            Some(&[1, 2, 840, 113_635, 100, 6, 2, 1]),
        ),
        key(),
        &root,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let leaf_key = key();
    let leaf = params(
        &format!("{name} Apple Leaf"),
        false,
        Some(&[1, 2, 840, 113_635, 100, 6, 11, 1]),
    )
    .signed_by(&leaf_key, &intermediate)
    .unwrap_or_else(|error| panic!("{error}"));
    let x5c = [leaf.der().to_vec(), intermediate.der().to_vec(), root.der().to_vec()]
        .iter()
        .map(|der| {
            Certificate::from_der(der)
                .unwrap_or_else(|error| panic!("{error}"))
                .base64()
        })
        .collect();
    (x5c, leaf_key.serialize_pem())
}

fn chain() -> Vec<String> {
    MINTED.chain.clone()
}

/// The leaf's key (`leaf-key.pem`) or the rogue leaf's (`rogue-leaf-key.pem`).
fn fixture(name: &str) -> String {
    match name {
        "leaf-key.pem" => MINTED.leaf_key.clone(),
        "rogue-leaf-key.pem" => MINTED.rogue_key.clone(),
        other => panic!("no minted {other}"),
    }
}

fn sign(claims: &Value, x5c: &[String], key: &str) -> String {
    let key = EcKeys.private(fixture(key)).unwrap_or_else(|error| panic!("{error}"));
    Jws.sign(&json!({"x5c": x5c}), claims, &Es::new(key))
        .unwrap_or_else(|error| panic!("{error}"))
}

fn apple() -> Apple {
    Apple::with_verifier(AppleJwsVerifier::with_fingerprints(MINTED.pins.clone()))
}

fn transaction(extra: &Value) -> Value {
    let mut base = json!({
        "bundleId": "com.example.app", "environment": "Production", "transactionId": "1001",
        "originalTransactionId": "1000", "productId": "pro.monthly", "type": "Auto-Renewable Subscription",
        "inAppOwnershipType": "PURCHASED", "price": 9990, "currency": "EUR",
        "purchaseDate": 1_789_000_000_000_i64, "expiresDate": 4_102_444_800_000_i64, "signedDate": 1_789_000_000_000_i64,
    });
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        base.extend(extra.clone());
    }
    base
}

fn notification(kind: &str, subtype: Option<&str>, transaction: &Value) -> ProviderRequest {
    let mut claims = json!({
        "notificationType": kind, "notificationUUID": format!("n-{kind}"), "version": "2.0",
        "signedDate": 1_789_000_000_000_i64,
        "data": {
            "appAppleId": 1, "bundleId": "com.example.app", "bundleVersion": "1.0", "environment": "Production",
            "signedTransactionInfo": sign(transaction, &chain(), "leaf-key.pem"),
        },
    });
    if let Some(subtype) = subtype {
        claims["subtype"] = json!(subtype);
    }
    ProviderRequest::json(&json!({"signedPayload": sign(&claims, &chain(), "leaf-key.pem")}))
}

fn create_apple() -> Application {
    common::configure_with(&[("PURCHASES_APPLE_APP_APPLE_ID", "1")]).create()
}

fn in_validity(app: &Application) {
    app.travel_to("2027-01-01T00:00:00Z".parse::<Timestamp>().unwrap_or_default());
}

#[laravel::test(app = create_apple)]
async fn a_subscription_notification_maps_to_a_subscription(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let result = apple()
        .result(&notification(
            "SUBSCRIBED",
            Some("INITIAL_BUY"),
            &transaction(&json!({})),
        ))
        .await?;
    assert_eq!(result.kind, ResultType::Subscription);
    assert_eq!(result.provider_id, "1000");
    assert_eq!(result.status, Status::Completed);
    assert_eq!(
        result.price.as_ref().map(ToString::to_string).as_deref(),
        Some("9.99 EUR")
    );
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn a_one_time_charge_and_a_refund_map_as_php_does(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let consumable = transaction(&json!({"type": "Consumable", "productId": "coins.100", "expiresDate": null}));
    let purchase = apple()
        .result(&notification("ONE_TIME_CHARGE", None, &consumable))
        .await?;
    assert_eq!(purchase.kind, ResultType::Purchase);
    let refunded = transaction(&json!({"revocationDate": 1_789_000_100_000_i64, "revocationReason": 0}));
    let refund = apple().result(&notification("REFUND", None, &refunded)).await?;
    assert_eq!(refund.kind, ResultType::Refund);
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn an_untrusted_or_missing_payload_is_refused(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    // Apple's own pins refuse the test chain.
    let request = notification("SUBSCRIBED", None, &transaction(&json!({})));
    assert!(matches!(
        Apple::new().result(&request).await,
        Err(PurchasesError::Verification(_))
    ));
    // A chain from a CA nobody pinned.
    let rogue = MINTED.rogue.clone();
    let claims = json!({"notificationType": "TEST", "notificationUUID": "n-1"});
    let request = ProviderRequest::json(&json!({"signedPayload": sign(&claims, &rogue, "rogue-leaf-key.pem")}));
    assert!(apple().result(&request).await.is_err());
    // Signed by a key the leaf doesn't hold.
    let request = ProviderRequest::json(&json!({"signedPayload": sign(&claims, &chain(), "rogue-leaf-key.pem")}));
    assert!(apple().result(&request).await.is_err());
    for body in [
        json!({}),
        json!({"signedPayload": ""}),
        json!({"signedPayload": 5}),
        json!({"signedPayload": "a.b.c"}),
    ] {
        assert!(apple().result(&ProviderRequest::json(&body)).await.is_err(), "{body}");
    }
    let error = apple()
        .result(&ProviderRequest::json(&json!({})))
        .await
        .expect_err("refused");
    assert_eq!(error.to_string(), "Missing or malformed Apple signedPayload.");
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn another_apps_notification_is_refused(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let foreign = transaction(&json!({"bundleId": "com.other.app"}));
    let mut claims = json!({
        "notificationType": "SUBSCRIBED", "notificationUUID": "n-x", "version": "2.0",
        "data": {"appAppleId": 1, "bundleId": "com.other.app", "environment": "Production",
                 "signedTransactionInfo": sign(&foreign, &chain(), "leaf-key.pem")},
    });
    let request = ProviderRequest::json(&json!({"signedPayload": sign(&claims, &chain(), "leaf-key.pem")}));
    assert!(apple().result(&request).await.is_err());
    claims["data"]["bundleId"] = json!("com.example.app");
    claims["data"]["environment"] = json!("Sandbox");
    let request = ProviderRequest::json(&json!({"signedPayload": sign(&claims, &chain(), "leaf-key.pem")}));
    assert!(apple().result(&request).await.is_err(), "sandbox is off");
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn a_chain_outside_its_validity_is_refused(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-09-01T00:00:00Z".parse::<Timestamp>().unwrap_or_default());
    let request = notification("SUBSCRIBED", None, &transaction(&json!({})));
    assert!(apple().result(&request).await.is_err());
    Ok(())
}

#[laravel::test(app = create_accepting_sandbox_receipts)]
async fn verify_receipt_falls_back_to_the_sandbox(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake()
        .with("buy.itunes.apple.com/*", json!({"status": 21007}))
        .with("sandbox.itunes.apple.com/*", json!({
            "status": 0, "latest_receipt": "base64latest",
            "receipt": {"bundle_id": "com.example.app", "in_app": [{"transaction_id": "1", "quantity": "2"}]},
            "latest_receipt_info": [{
                "original_transaction_id": "1000", "transaction_id": "1001", "product_id": "pro.monthly", "quantity": "1",
                "expires_date_ms": "1792592000000", "purchase_date_ms": "1790000000000", "cancellation_reason": "1",
                "in_app_ownership_type": "PURCHASED", "is_trial_period": "true", "is_in_intro_offer_period": "false",
                "web_order_line_item_id": "w1",
            }],
            "pending_renewal_info": [{
                "auto_renew_product_id": "pro.yearly", "original_transaction_id": "1000", "auto_renew_status": "1",
                "expiration_intent": "7", "is_in_billing_retry_period": "0", "grace_period_expires_date_ms": "1792600000000",
            }],
        }));
    let receipt = apple()
        .callback(&ProviderRequest::new().body("base64receipt", "text/plain"))
        .await?;
    http.assert_sent_count(2);
    let latest = receipt.latest_receipt_info.first().expect("an entry");
    assert_eq!((latest.transaction_id.as_deref(), latest.quantity), (Some("1001"), 1));
    assert_eq!(latest.cancellation_reason, Some(1));
    assert!(latest.is_trial_period && !latest.is_in_intro_offer_period);
    assert_eq!(latest.expires_date.map(Timestamp::as_second), Some(1_792_592_000));
    let renewal = receipt.pending_renewal_info.first().expect("an entry");
    assert_eq!(renewal.auto_renew_product_id.as_deref(), Some("pro.yearly"));
    assert_eq!(
        (
            renewal.auto_renew_status,
            renewal.expiration_intent,
            renewal.retry_period
        ),
        (Some(1), None, Some(0))
    );
    assert_eq!(receipt.latest_receipt.as_deref(), Some("base64latest"));
    let _http = client::fake().with("buy.itunes.apple.com/*", json!({"status": 21003}));
    let error = apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await
        .expect_err("refused");
    assert!(
        error
            .to_string()
            .contains("[21003]The system couldn’t authenticate the receipt."),
        "{error}"
    );
    for status in [21000, 21001, 21002, 21004, 21005, 21006, 21008, 21009, 21010, 1] {
        assert!(apple::objects::receipt_status_message(status).starts_with(&format!("[{status}]")));
    }
    let _http = client::fake().with("buy.itunes.apple.com/*", json!([1]));
    let error = apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await
        .expect_err("malformed");
    assert_eq!(error.to_string(), "Malformed App Store verifyReceipt response.");
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn a_real_sized_notification_past_8_kib_verifies(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let renewal = sign(
        &json!({"originalTransactionId": "1000", "autoRenewStatus": 1, "environment": "Production", "autoRenewProductId": "pro.monthly"}),
        &chain(),
        "leaf-key.pem",
    );
    let claims = json!({
        "notificationType": "DID_RENEW", "notificationUUID": "n-big", "version": "2.0",
        "data": {"appAppleId": 1, "bundleId": "com.example.app", "environment": "Production",
                 "signedTransactionInfo": sign(&transaction(&json!({})), &chain(), "leaf-key.pem"),
                 "signedRenewalInfo": renewal},
    });
    let signed = sign(&claims, &chain(), "leaf-key.pem");
    // Apple's own payloads are this shape: three certificates in every header, twice nested.
    assert!(signed.len() > 8192, "{}", signed.len());
    let result = apple()
        .result(&ProviderRequest::json(&json!({"signedPayload": signed})))
        .await?;
    assert_eq!(result.kind, ResultType::Subscription);
    Ok(())
}

fn create_server_api() -> Application {
    let key = fixture("leaf-key.pem");
    common::configure_with(&[
        ("PURCHASES_APPLE_APP_APPLE_ID", "1"),
        ("PURCHASES_APPLE_KEY_ID", "KEY123"),
        ("PURCHASES_APPLE_ISSUER_ID", "issuer-1"),
        ("PURCHASES_APPLE_PRIVATE_KEY", key.as_str()),
    ])
    .create()
}

#[laravel::test(app = create_server_api)]
async fn the_server_api_looks_a_transaction_up(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let signed = sign(&transaction(&json!({})), &chain(), "leaf-key.pem");
    let http = client::fake().with(
        "api.storekit.itunes.apple.com/*",
        json!({"signedTransactionInfo": signed}),
    );
    let found = apple().transaction("1001").await?;
    assert_eq!(found.transaction_id.as_deref(), Some("1001"));
    http.assert_sent(|request| {
        request.url() == "https://api.storekit.itunes.apple.com/inApps/v1/transactions/1001"
            && request
                .header("authorization")
                .is_some_and(|value| value.starts_with("Bearer "))
    });

    let foreign = sign(
        &transaction(&json!({"bundleId": "com.other.app"})),
        &chain(),
        "leaf-key.pem",
    );
    let _http = client::fake().with(
        "api.storekit.itunes.apple.com/*",
        json!({"signedTransactionInfo": foreign}),
    );
    let error = apple().transaction("1001").await.expect_err("foreign");
    assert_eq!(error.to_string(), "Apple transaction is for another app.");
    let _http = client::fake().with("api.storekit.itunes.apple.com/*", json!({}));
    let error = apple().transaction("1001").await.expect_err("empty");
    assert_eq!(
        error.to_string(),
        "App Store Server API returned no signed transaction info."
    );
    assert_eq!(
        apple().transaction("..").await.expect_err("dot segment").to_string(),
        "Malformed Apple transaction id."
    );

    let _http = client::fake().with(
        "api.storekit.itunes.apple.com/*",
        json!({"testNotificationToken": "t-1"}),
    );
    assert!(apple().verify_connectivity().await.expect("a check").ok);
    let _http = client::fake().with("api.storekit.itunes.apple.com/*", 401);
    assert!(!apple().verify_connectivity().await.expect("a check").ok);
    assert!(apple().is_configured());
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn the_server_api_needs_credentials(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error = apple().transaction("1001").await.expect_err("unconfigured");
    assert_eq!(
        error.to_string(),
        "App Store Server API credentials are not configured."
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn production_notifications_need_the_app_id(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let error = apple()
        .result(&notification("SUBSCRIBED", None, &transaction(&json!({}))))
        .await
        .expect_err("no app id");
    assert!(
        error.to_string().starts_with("Apple app id is not configured"),
        "{error}"
    );
    assert!(!apple().is_configured());
    Ok(())
}

fn bare(claims: &Value) -> ProviderRequest {
    ProviderRequest::json(&json!({"signedPayload": sign(claims, &chain(), "leaf-key.pem")}))
}

#[laravel::test(app = create_apple)]
async fn notifications_without_a_data_block_name_their_app_elsewhere(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let app_block = json!({"bundleId": "com.example.app", "environment": "Production", "appAppleId": 1});
    for (kind, key) in [
        ("RENEWAL_EXTENSION", "summary"),
        ("RESCIND_CONSENT", "appData"),
        ("EXTERNAL_PURCHASE_TOKEN", "externalPurchaseToken"),
    ] {
        let claims = json!({"notificationType": kind, "notificationUUID": format!("n-{kind}"), key: app_block});
        let result = apple().result(&bare(&claims)).await?;
        assert_eq!(result.kind, ResultType::Notification, "{kind}");
        assert_eq!(result.provider_id, format!("n-{kind}"));
    }
    let claims = json!({"notificationType": "TEST", "notificationUUID": "n-t"});
    let error = apple().result(&bare(&claims)).await.expect_err("no app");
    assert_eq!(error.to_string(), "Apple notification names no app.");
    let other = json!({"notificationType": "TEST", "notificationUUID": "n-t", "data": {"bundleId": "com.example.app", "environment": "Production", "appAppleId": 2}});
    let error = apple().result(&bare(&other)).await.expect_err("other id");
    assert_eq!(error.to_string(), "Apple notification is for another app id.");
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn every_notification_type_maps(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let kinds = [
        ("CONSUMPTION_REQUEST", None),
        ("DID_CHANGE_RENEWAL_PREF", Some("UPGRADE")),
        ("DID_CHANGE_RENEWAL_STATUS", Some("AUTO_RENEW_DISABLED")),
        ("DID_FAIL_TO_RENEW", Some("GRACE_PERIOD")),
        ("DID_FAIL_TO_RENEW", None),
        ("DID_RENEW", Some("BILLING_RECOVERY")),
        ("EXPIRED", Some("VOLUNTARY")),
        ("GRACE_PERIOD_EXPIRED", None),
        ("OFFER_REDEEMED", None),
        ("PRICE_INCREASE", Some("ACCEPTED")),
        ("REFUND_DECLINED", None),
        ("REFUND_REVERSED", None),
        ("RENEWAL_EXTENDED", None),
        ("REVOKE", None),
        ("SUBSCRIBED", Some("RESUBSCRIBE")),
        ("ONE_TIME_CHARGE", None),
        ("METADATA_UPDATE", None),
        ("MIGRATION", None),
        ("PRICE_CHANGE", None),
        ("SOMETHING_NEW", None),
    ];
    for (kind, subtype) in kinds {
        let result = apple()
            .result(&notification(kind, subtype, &transaction(&json!({}))))
            .await;
        assert!(result.is_ok(), "{kind}: {result:?}");
    }
    let expired = apple()
        .result(&notification("EXPIRED", Some("VOLUNTARY"), &transaction(&json!({}))))
        .await?;
    assert_eq!(expired.kind, ResultType::Subscription);
    let revoked = apple()
        .result(&notification("REVOKE", None, &transaction(&json!({}))))
        .await?;
    assert!(revoked.price.is_none());
    Ok(())
}

fn create_accepting_sandbox_receipts() -> Application {
    common::configure_with(&[
        ("PURCHASES_APPLE_APP_APPLE_ID", "1"),
        ("PURCHASES_APPLE_ACCEPT_SANDBOX_RECEIPTS", "true"),
    ])
    .create()
}

fn create_sandbox_apple() -> Application {
    common::configure_with(&[("PURCHASES_APPLE_SANDBOX", "true")]).create()
}

fn create_without_bundle_id() -> Application {
    common::configure_with(&[("PURCHASES_APPLE_BUNDLE_ID", "")]).create()
}

async fn receipt_error(answer: Value) -> PurchasesError {
    let _http = client::fake().with("*/verifyReceipt", answer);
    apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await
        .expect_err("refused")
}

/// A status 0 proves only that Apple issued the receipt, never that it is this app's: Apple
/// validates every app's receipts. Like notifications and transactions, a receipt is bound to
/// the configured bundle id and environment (the PHP twin's `AppIdentity::assertReceipt()`).
#[laravel::test(app = create_apple)]
async fn a_receipt_for_another_app_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for receipt in [
        json!({"receipt": {"adam_id": 1, "bundle_id": "com.other.app"}}),
        json!({"receipt": {"adam_id": 1}}),
        json!({}),
    ] {
        let mut answer = json!({"status": 0, "environment": "Production"});
        if let (Some(answer), Some(receipt)) = (answer.as_object_mut(), receipt.as_object()) {
            answer.extend(receipt.clone());
        }
        assert_eq!(
            receipt_error(answer).await.to_string(),
            "Apple receipt is for another app."
        );
    }
    let error =
        receipt_error(json!({"status": 0, "environment": "Sandbox", "receipt": {"bundle_id": "com.example.app"}}))
            .await;
    assert_eq!(error.to_string(), "Apple receipt is for another environment.");
    Ok(())
}

#[laravel::test(app = create_apple)]
async fn a_sandbox_receipt_is_refused_on_a_production_host_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake()
        .with("buy.itunes.apple.com/*", json!({"status": 21007}))
        .with(
            "sandbox.itunes.apple.com/*",
            json!({"status": 0, "environment": "Sandbox", "receipt": {"bundle_id": "com.example.app"}}),
        );
    let error = apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await
        .expect_err("refused");
    assert!(error.to_string().starts_with("[21007]"), "{error}");
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test(app = create_sandbox_apple)]
async fn a_sandbox_host_refuses_a_production_receipt_answer(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error =
        receipt_error(json!({"status": 0, "environment": "Production", "receipt": {"bundle_id": "com.example.app"}}))
            .await;
    assert_eq!(error.to_string(), "Apple receipt is for another environment.");
    let _http = client::fake().with(
        "sandbox.itunes.apple.com/*",
        json!({"status": 0, "environment": "Sandbox", "receipt": {"bundle_id": "com.example.app"}}),
    );
    let receipt = apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await?;
    assert_eq!(
        receipt.receipt.and_then(|receipt| receipt.bundle_id).as_deref(),
        Some("com.example.app")
    );
    Ok(())
}

#[laravel::test(app = create_without_bundle_id)]
async fn a_receipt_is_refused_without_a_bundle_id(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake().with(
        "*/verifyReceipt",
        json!({"status": 0, "environment": "Production", "receipt": {"bundle_id": "com.example.app"}}),
    );
    let error = apple()
        .callback(&ProviderRequest::new().body("x", "text/plain"))
        .await
        .expect_err("refused");
    assert!(
        error.to_string().starts_with("Apple bundle id is not configured"),
        "{error}"
    );
    http.assert_sent_count(0);
    Ok(())
}

/// A real notification is about 25 KiB, past crypto's 8 KiB bearer-token cap, so the bound is
/// the provider's own: a signed payload up to 64 KiB verifies, a larger one is refused before
/// anything is decoded (the PHP twin's `JwsManager::MAX_ENCODED_BYTES`).
#[laravel::test(app = create_apple)]
async fn a_signed_payload_is_capped_at_64_kib(app: Application) -> laravel::Result<()> {
    in_validity(&app);
    let sized = |padding: usize| {
        let mut claims = json!({
            "notificationType": "DID_RENEW", "notificationUUID": "n-sized", "version": "2.0",
            "data": {"appAppleId": 1, "bundleId": "com.example.app", "environment": "Production",
                     "signedTransactionInfo": sign(&transaction(&json!({})), &chain(), "leaf-key.pem")},
        });
        claims["padding"] = json!("x".repeat(padding));
        sign(&claims, &chain(), "leaf-key.pem")
    };
    let base = sized(0).len();
    let fits = sized((65_536 - base) * 3 / 4);
    assert!(fits.len() <= 65_536 && fits.len() > 65_536 - 8, "{}", fits.len());
    let result = apple()
        .result(&ProviderRequest::json(&json!({"signedPayload": fits})))
        .await?;
    assert_eq!(result.kind, ResultType::Subscription);
    let error = apple()
        .result(&ProviderRequest::json(&json!({"signedPayload": sized(65_536)})))
        .await
        .expect_err("refused");
    assert_eq!(error.to_string(), "Malformed JWS payload; it exceeds 65536 bytes.");
    Ok(())
}
