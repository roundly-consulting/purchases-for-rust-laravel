//! Stripe billing against the HTTP client fake: typed errors with no secret in them, customers,
//! starts, the one-subscription limit, invoices and the payment method reads.

mod common;

use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use purchases_for_rust_laravel::data::{CreateSubscription, CustomerData, SubscriptionPrice, TaxIdData};
use purchases_for_rust_laravel::providers::stripe::{BillingMode, PaymentBehavior, SaveDefaultPaymentMethod};
use purchases_for_rust_laravel::{BillingCustomer, PurchasesError, Status, StripeErrorKind, Subscription, purchases};
use serde_json::{Value, json};

fn subscription(overrides: &Value) -> Value {
    let mut base = json!({
        "id": "sub_1", "object": "subscription", "customer": "cus_1", "status": "active",
        "cancel_at_period_end": false, "cancel_at": null, "canceled_at": null, "trial_end": null, "metadata": {},
        "items": {"object": "list", "has_more": false, "data": [
            {"id": "si_seats", "object": "subscription_item", "quantity": 3,
             "current_period_start": 1_761_955_200, "current_period_end": 4_102_444_800_i64,
             "price": {"id": "price_seats", "product": "prod_seats", "currency": "eur", "unit_amount": 1200,
                       "recurring": {"interval": "month", "usage_type": "licensed"}}},
        ]},
    });
    if let (Some(base), Some(overrides)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

async fn company() -> laravel::Result<(common::User, ModelRef)> {
    let acme = common::user("Acme").await?;
    BillingCustomer::create()
        .owner_type("User".to_owned())
        .owner_id(acme.id)
        .provider("stripe".to_owned())
        .provider_id("cus_1".to_owned())
        .await?;
    let owner = common::owner(&acme);
    Ok((acme, owner))
}

fn plan() -> CreateSubscription {
    CreateSubscription::new(vec![SubscriptionPrice::licensed("price_seats", 1)]).name("team")
}

fn create_limited() -> Application {
    common::configure_with(&[
        ("PURCHASES_STRIPE_SECRET", "sk_test_contract"),
        ("PURCHASES_ONE_SUBSCRIPTION_PER_OWNER", "true"),
    ])
    .create()
}

fn create_without_secret() -> Application {
    common::create()
}

async fn cancel_failure(status: u16, body: Value) -> laravel::Result<PurchasesError> {
    let _http = client::fake().with(
        "api.stripe.com/*",
        client::response()
            .status(status)
            .header("Request-Id", "req_123")
            .json(body),
    );
    let stripe = purchases().await?.stripe().await?;
    Ok(stripe
        .subscriptions()
        .cancel_at_period_end("sub_1", Some("cancel-key"))
        .await
        .expect_err("a Stripe failure"))
}

#[laravel::test(app = common::create_billing)]
async fn each_stripe_failure_is_typed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let cases = [
        (
            402,
            json!({"type": "card_error", "code": "card_declined", "decline_code": "insufficient_funds", "message": "Your card has insufficient funds."}),
            StripeErrorKind::Card,
        ),
        (
            400,
            json!({"type": "invalid_request_error", "param": "quantity", "message": "Invalid integer: x"}),
            StripeErrorKind::InvalidRequest,
        ),
        (
            404,
            json!({"type": "invalid_request_error", "code": "resource_missing", "message": "No such subscription: sub_1"}),
            StripeErrorKind::InvalidRequest,
        ),
        (
            401,
            json!({"type": "invalid_request_error", "message": "Invalid API Key provided."}),
            StripeErrorKind::Authentication,
        ),
        (
            403,
            json!({"type": "invalid_request_error", "message": "Missing permissions."}),
            StripeErrorKind::Authentication,
        ),
        (
            429,
            json!({"type": "invalid_request_error", "code": "rate_limit", "message": "Too many requests."}),
            StripeErrorKind::RateLimit,
        ),
        (
            400,
            json!({"type": "idempotency_error", "message": "Keys for idempotent requests can only be used with the same parameters."}),
            StripeErrorKind::Idempotency,
        ),
        (
            409,
            json!({"type": "invalid_request_error", "code": "lock_timeout", "message": "Locked."}),
            StripeErrorKind::Api,
        ),
        (
            500,
            json!({"type": "api_error", "message": "Something went wrong."}),
            StripeErrorKind::Api,
        ),
    ];
    for (status, error, kind) in cases {
        let PurchasesError::Stripe(failure) = cancel_failure(status, json!({"error": error})).await? else {
            panic!("expected a Stripe error for {status}");
        };
        assert_eq!(failure.kind, kind, "{status} {error}");
        assert_eq!(failure.http_status, Some(status));
        assert_eq!(failure.request_id.as_deref(), Some("req_123"));
        assert_eq!(failure.idempotency_key.as_deref(), Some("cancel-key"));
        assert_eq!(failure.message, error["message"].as_str().unwrap_or_default());
        assert_eq!(failure.stripe_type.as_deref(), error["type"].as_str());
    }
    let PurchasesError::Stripe(empty) = cancel_failure(503, json!({})).await? else {
        panic!("expected a Stripe error");
    };
    assert_eq!(empty.message, "Stripe answered HTTP 503.");
    let PurchasesError::Stripe(declined) = cancel_failure(
        402,
        json!({"error": {"type": "card_error", "decline_code": "insufficient_funds", "message": "D."}}),
    )
    .await?
    else {
        panic!("expected a Stripe error");
    };
    assert_eq!(declined.decline_code.as_deref(), Some("insufficient_funds"));
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn no_secret_ever_reaches_an_error(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let error = cancel_failure(
        401,
        json!({"error": {"type": "invalid_request_error", "message": "Invalid API Key provided: sk_test_51SecretKeyThatMustNeverLeak, and sk_live_Other1 or rk_test_abc and whsec_abc"}}),
    )
    .await?;
    assert_eq!(
        error.to_string(),
        "Invalid API Key provided: [redacted], and [redacted] or [redacted] and [redacted]"
    );
    assert!(!format!("{error:?}").contains("SecretKeyThatMustNeverLeak"));
    assert!(!format!("{error:?}").contains("sk_test_contract"));
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn an_unreachable_or_unreadable_stripe_is_an_api_error(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let stripe = purchases().await?.stripe().await?;
    {
        let _http = client::fake().with("api.stripe.com/*", client::failed_connection());
        let PurchasesError::Stripe(failure) = stripe
            .subscriptions()
            .cancel_at_period_end("sub_1", Some("k"))
            .await
            .expect_err("down")
        else {
            panic!("expected a Stripe error");
        };
        assert_eq!(failure.kind, StripeErrorKind::Connection);
        assert!(
            failure.message.starts_with("Stripe could not be reached"),
            "{}",
            failure.message
        );
        assert_eq!(failure.http_status, None);
    }
    for body in [
        json!([1, 2]),
        json!({"id": "cus_1", "object": "customer"}),
        json!({"object": "subscription"}),
    ] {
        let _http = client::fake().with("api.stripe.com/*", body);
        let error = stripe
            .subscriptions()
            .cancel_at_period_end("sub_1", None)
            .await
            .expect_err("unreadable");
        assert!(
            error.to_string().contains("Stripe's answer could not be read"),
            "{error}"
        );
    }
    let _http = client::fake().with("api.stripe.com/*", "<html>gateway</html>");
    let error = stripe
        .subscriptions()
        .cancel_at_period_end("sub_1", None)
        .await
        .expect_err("not json");
    assert!(
        error.to_string().contains("Stripe's answer could not be read"),
        "{error}"
    );
    Ok(())
}

#[laravel::test(app = create_without_secret)]
async fn billing_needs_a_secret_key(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake();
    let stripe = purchases().await?.stripe().await?;
    let error = stripe
        .subscriptions()
        .cancel_at_period_end("sub_1", None)
        .await
        .expect_err("no key");
    assert!(
        error
            .to_string()
            .contains("[purchases.settings.stripe.secret] is not set"),
        "{error}"
    );
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn a_customer_is_created_linked_and_reconciled(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake().with("api.stripe.com/*", |request: &Request| {
        let url = request.url().to_string();
        if url.ends_with("/tax_ids") {
            json!({"id": "txi_new", "type": "eu_vat", "value": "DE123456789"})
        } else if url.contains("/tax_ids/") {
            json!({"id": "txi_old", "deleted": true})
        } else {
            json!({"id": "cus_new", "object": "customer", "email": "a@acme.test",
                   "tax_ids": {"data": [{"id": "txi_old", "type": "eu_vat", "value": "DE999999999"}]}})
        }
    });
    let acme = common::owner(&common::user("Acme").await?);
    let stripe = purchases().await?.stripe().await?;
    let customer = stripe
        .customers()
        .sync(
            &acme,
            CustomerData::new()
                .name("Acme")
                .tax_ids(vec![TaxIdData::new("eu_vat", "DE999999999")]),
            None,
        )
        .await?;
    assert_eq!(customer.id, "cus_new");
    assert_eq!(stripe.customers().id(&acme).await?.as_deref(), Some("cus_new"));
    let owner = stripe.customers().owner("cus_new").await?.expect("linked");
    assert_eq!(owner, acme);

    // An update swaps the stale tax id for the new one.
    stripe
        .customers()
        .sync(
            &acme,
            CustomerData::new().tax_ids(vec![TaxIdData::new("eu_vat", "DE 123 456 789")]),
            None,
        )
        .await?;
    http.assert_sent(|request| request.method() == laravel::http::Method::DELETE);
    http.assert_sent(|request| request.url().to_string().ends_with("/customers/cus_new/tax_ids"));

    let error = stripe
        .customers()
        .sync(&acme, CustomerData::new().tax_ids(vec![TaxIdData::new("", "x")]), None)
        .await
        .expect_err("refused");
    assert_eq!(error.to_string(), "A tax id needs a type and a value.");
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn a_start_hands_back_how_the_first_invoice_is_paid(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with(
        "api.stripe.com/v1/subscriptions*",
        subscription(&json!({"status": "incomplete", "latest_invoice": {
            "id": "in_first", "object": "invoice", "status": "open",
            "hosted_invoice_url": "https://invoice.stripe.com/i/first",
            "confirmation_secret": {"type": "payment_intent", "client_secret": "pi_1_secret_abc"},
        }})),
    );
    let (_, owner) = company().await?;
    let data = CreateSubscription::new(vec![
        SubscriptionPrice::licensed("price_seats", 3),
        SubscriptionPrice::metered("price_storage"),
    ])
    .name("team")
    .payment_behavior(PaymentBehavior::DefaultIncomplete)
    .billing_mode(BillingMode::Flexible)
    .save_default_payment_method(SaveDefaultPaymentMethod::OnSubscription);
    let started = purchases()
        .await?
        .stripe()
        .await?
        .subscriptions()
        .start(&owner, data, Some("start-acme"))
        .await?;
    assert!(started.requires_payment());
    assert_eq!(started.invoice_id.as_deref(), Some("in_first"));
    assert_eq!(started.client_secret.as_deref(), Some("pi_1_secret_abc"));
    assert_eq!(started.subscription.status, Status::Pending);
    assert_eq!(started.subscription.name, "team");
    assert!(!format!("{started:?}").contains("pi_1_secret_abc"));
    let stored = Subscription::query().first().await?.expect("stored");
    assert!(
        !stored
            .meta
            .map_or_else(String::new, |meta| meta.to_string())
            .contains("secret")
    );
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn billing_refuses_an_owner_without_a_customer(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let http = client::fake();
    let stranger = common::owner(&common::user("Stranger").await?);
    let stripe = purchases().await?.stripe().await?;
    assert!(stripe.subscriptions().create(&stranger, plan(), None).await.is_err());
    assert!(stripe.invoices().list(&stranger, 10, None).await.is_err());
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = create_limited)]
async fn one_subscription_per_owner_is_enforced_before_stripe(app: Application) -> laravel::Result<()> {
    use purchases_for_rust_laravel::HasPurchases;

    let _ = &app;
    let http = client::fake().with("api.stripe.com/v1/subscriptions*", subscription(&json!({})));
    let (acme, owner) = company().await?;
    let stripe = purchases().await?.stripe().await?;
    stripe.subscriptions().create(&owner, plan(), None).await?;
    let error = stripe
        .subscriptions()
        .create(&owner, plan(), None)
        .await
        .expect_err("limited");
    assert_eq!(
        error.to_string(),
        "The User already has a subscription that is not over, and [purchases.subscriptions.one_per_owner] allows one."
    );
    http.assert_sent_count(1);
    assert_eq!(acme.subscriptions()?.count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn invoices_are_listed_and_bounded(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with(
        "api.stripe.com/v1/invoices*",
        json!({"object": "list", "has_more": true, "data": [
            {"id": "in_2", "object": "invoice", "status": "paid", "amount_paid": 2500, "currency": "eur", "customer": "cus_1", "created": 1_763_200_000, "due_date": 1_763_800_000},
            {"id": "in_1", "object": "invoice", "status": "draft", "currency": "eur", "customer": "cus_1"},
        ]}),
    );
    let (_, owner) = company().await?;
    let stripe = purchases().await?.stripe().await?;
    let page = stripe.invoices().list(&owner, 25, None).await?;
    assert!(page.has_more);
    assert_eq!(page.invoices.len(), 2);
    assert_eq!(
        page.invoices[0]
            .amount_paid
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("25.00 EUR")
    );
    assert!(page.invoices[0].due_date.is_some());
    assert!(page.invoices[1].due_date.is_none());
    for limit in [0, 101] {
        assert!(stripe.invoices().list(&owner, limit, None).await.is_err());
    }
    assert!(stripe.invoices().list(&owner, 10, Some(" ")).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create_billing)]
async fn the_default_method_and_last_failure_are_read(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake()
        .with(
            "api.stripe.com/v1/customers/*",
            json!({"id": "cus_1", "object": "customer", "invoice_settings": {"default_payment_method": {
                "id": "pm_1", "type": "card", "card": {"brand": "visa", "last4": "4242", "exp_month": 12, "exp_year": 2030}}}}),
        )
        .with(
            "api.stripe.com/v1/payment_intents*",
            json!({"object": "list", "data": [
                {"id": "pi_ok", "status": "succeeded", "created": 1_763_200_000},
                {"id": "pi_bad", "status": "requires_payment_method", "created": 1_763_100_000,
                 "last_payment_error": {"code": "card_declined", "decline_code": "insufficient_funds", "message": "Declined."}},
            ]}),
        );
    let (_, owner) = company().await?;
    let stripe = purchases().await?.stripe().await?;
    let method = stripe
        .customers()
        .default_payment_method(&owner)
        .await?
        .expect("a method");
    assert_eq!(
        (method.id.as_str(), method.brand.as_deref(), method.last4.as_deref()),
        ("pm_1", Some("visa"), Some("4242"))
    );
    assert_eq!(method.exp_month, Some(12));
    let failure = stripe
        .invoices()
        .last_payment_failure(&owner)
        .await?
        .expect("a failure");
    assert_eq!(failure.code.as_deref(), Some("card_declined"));
    assert_eq!(failure.decline_code.as_deref(), Some("insufficient_funds"));
    assert_eq!(failure.payment_intent.as_deref(), Some("pi_bad"));
    // An owner without a Stripe customer has no failure to read.
    let stranger = common::owner(&common::user("Stranger").await?);
    assert!(stripe.invoices().last_payment_failure(&stranger).await?.is_none());
    Ok(())
}

fn create_with_a_huge_lock_wait() -> Application {
    common::configure_with(&[
        ("PURCHASES_STRIPE_SECRET", "sk_test_contract"),
        ("PURCHASES_ONE_SUBSCRIPTION_PER_OWNER", "true"),
        ("PURCHASES_SUBSCRIPTION_LOCK_WAIT", "999999999999999"),
    ])
    .create()
}

/// A lock wait past jiff's span range passes boot validation: it waits as long as jiff can
/// express, never panics.
#[laravel::test(app = create_with_a_huge_lock_wait)]
async fn a_huge_lock_wait_never_panics(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _http = client::fake().with("api.stripe.com/v1/subscriptions*", subscription(&json!({})));
    let (_acme, owner) = company().await?;
    let stripe = purchases().await?.stripe().await?;
    stripe.subscriptions().create(&owner, plan(), None).await?;
    Ok(())
}
