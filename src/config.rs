//! The package settings (`PURCHASES_*`), the PHP twin's `config/purchases.php` with the same env
//! names.

use laravel::config::Section;
use laravel::context::Context;
use package_toolkit_for_rust_laravel::config::{ConfigError, Ranged, Secret, ensure_one_of};

use crate::error::{PurchasesError, Result};

/// The built-in providers, in the PHP config's order.
pub const BUILT_IN_PROVIDERS: [&str; 3] = ["apple", "google", "stripe"];

/// The largest Apple certificate clock skew, in seconds.
pub const MAX_CLOCK_SKEW: i64 = 3600;

/// The package's settings, read from the environment (the PHP twin's `config/purchases.php`, same
/// env names). Hosts may also change them in code with `config.section_mut::<PurchasesConfig>()`.
/// Every value is checked when the application boots, so a typo stops the boot instead of quietly
/// falling back; a blank value (`KEY=`) is not set and takes the default. Secrets never print.
// One switch per PHP setting.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Section)]
pub struct PurchasesConfig {
    /// Run the package migrations (`PURCHASES_RUN_MIGRATIONS`); off when the host copies them.
    #[env("PURCHASES_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The built-in providers to register (`PURCHASES_PROVIDERS`, a comma list of `apple`,
    /// `google` and `stripe`; blank registers none of them). A host's own providers are added
    /// on the service provider.
    #[env("PURCHASES_PROVIDERS", default = "apple,google,stripe")]
    pub providers: String,

    /// The key type of the owner columns (`PURCHASES_KEY_TYPE`): `bigint`, `uuid` or `ulid`, the one
    /// the build stores ([`crate::owner_key_type`]; the `uuid-keys` / `ulid-keys` features).
    #[env("PURCHASES_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// Persist every verified notification as a replayable snapshot (`PURCHASES_AUDIT_ENABLED`).
    #[env("PURCHASES_AUDIT_ENABLED", default = true)]
    pub audit_enabled: bool,

    /// Process each provider event once (`PURCHASES_AUDIT_DEDUPLICATE`); needs the audit log.
    #[env("PURCHASES_AUDIT_DEDUPLICATE", default = false)]
    pub audit_deduplicate: bool,

    /// Seconds after which a claim on an event is taken over by a redelivery
    /// (`PURCHASES_AUDIT_CLAIM_TIMEOUT`, at least 1).
    #[env("PURCHASES_AUDIT_CLAIM_TIMEOUT", default = "300")]
    pub audit_claim_timeout: Ranged<1, { i64::MAX }>,

    /// Allow an owner one subscription at a time (`PURCHASES_ONE_SUBSCRIPTION_PER_OWNER`).
    #[env("PURCHASES_ONE_SUBSCRIPTION_PER_OWNER", default = false)]
    pub one_subscription_per_owner: bool,

    /// The cache store whose atomic lock guards a start (`PURCHASES_SUBSCRIPTION_LOCK_STORE`;
    /// blank: the default store).
    #[env("PURCHASES_SUBSCRIPTION_LOCK_STORE")]
    pub subscription_lock_store: Option<String>,

    /// Seconds a start waits for one already running (`PURCHASES_SUBSCRIPTION_LOCK_WAIT`, ≥ 0).
    #[env("PURCHASES_SUBSCRIPTION_LOCK_WAIT", default = "10")]
    pub subscription_lock_wait: Ranged<0, { i64::MAX }>,

    /// Record verified notifications on a queue (`PURCHASES_QUEUE_ENABLED`).
    #[env("PURCHASES_QUEUE_ENABLED", default = false)]
    pub queue_enabled: bool,

    /// The queue connection (`PURCHASES_QUEUE_CONNECTION`; blank: the default one).
    #[env("PURCHASES_QUEUE_CONNECTION")]
    pub queue_connection: Option<String>,

    /// The queue name (`PURCHASES_QUEUE_NAME`; blank: the default one).
    #[env("PURCHASES_QUEUE_NAME")]
    pub queue_name: Option<String>,

    /// Register `POST {prefix}/webhooks/{provider}` (`PURCHASES_ROUTES_ENABLED`).
    #[env("PURCHASES_ROUTES_ENABLED", default = false)]
    pub routes_enabled: bool,

    /// The webhook route prefix (`PURCHASES_ROUTES_PREFIX`).
    #[env("PURCHASES_ROUTES_PREFIX", default = "purchases")]
    pub routes_prefix: String,

    /// The App Store app this host serves (`PURCHASES_APPLE_BUNDLE_ID`).
    #[env("PURCHASES_APPLE_BUNDLE_ID")]
    pub apple_bundle_id: Option<String>,

    /// The app's Apple id, which production notifications must name
    /// (`PURCHASES_APPLE_APP_APPLE_ID`).
    #[env("PURCHASES_APPLE_APP_APPLE_ID")]
    pub apple_app_apple_id: Option<String>,

    /// Accept the sandbox environment and call Apple's sandbox hosts (`PURCHASES_APPLE_SANDBOX`).
    #[env("PURCHASES_APPLE_SANDBOX", default = false)]
    pub apple_sandbox: bool,

    /// Let a production host retry a `21007` verifyReceipt answer (a sandbox receipt from App
    /// Review or `TestFlight`) in the sandbox and accept it
    /// (`PURCHASES_APPLE_ACCEPT_SANDBOX_RECEIPTS`). Off, a sandbox receipt is refused: anyone can
    /// make a sandbox purchase for free.
    #[env("PURCHASES_APPLE_ACCEPT_SANDBOX_RECEIPTS", default = false)]
    pub apple_accept_sandbox_receipts: bool,

    /// The production verifyReceipt host (`PURCHASES_APPLE_LIVE_URL`).
    #[env("PURCHASES_APPLE_LIVE_URL", default = "https://buy.itunes.apple.com")]
    pub apple_live_url: String,

    /// The sandbox verifyReceipt host (`PURCHASES_APPLE_SANDBOX_URL`).
    #[env("PURCHASES_APPLE_SANDBOX_URL", default = "https://sandbox.itunes.apple.com")]
    pub apple_sandbox_url: String,

    /// The App Store shared secret for verifyReceipt (`PURCHASES_APPLE_PASSWORD`).
    #[env("PURCHASES_APPLE_PASSWORD")]
    pub apple_password: Option<Secret>,

    /// Clock-skew tolerance, in seconds, on both ends of every certificate's validity window
    /// (`PURCHASES_APPLE_CERTIFICATE_CLOCK_SKEW`, 0–3600).
    #[env("PURCHASES_APPLE_CERTIFICATE_CLOCK_SKEW", default = "60")]
    pub apple_certificate_clock_skew: String,

    /// The App Store Server API key id (`PURCHASES_APPLE_KEY_ID`).
    #[env("PURCHASES_APPLE_KEY_ID")]
    pub apple_key_id: Option<String>,

    /// The App Store Server API issuer id (`PURCHASES_APPLE_ISSUER_ID`).
    #[env("PURCHASES_APPLE_ISSUER_ID")]
    pub apple_issuer_id: Option<String>,

    /// The App Store Server API private key, PEM (`PURCHASES_APPLE_PRIVATE_KEY`).
    #[env("PURCHASES_APPLE_PRIVATE_KEY")]
    pub apple_private_key: Option<Secret>,

    /// The production App Store Server API host (`PURCHASES_APPLE_API_LIVE_URL`).
    #[env("PURCHASES_APPLE_API_LIVE_URL", default = "https://api.storekit.itunes.apple.com")]
    pub apple_api_live_url: String,

    /// The sandbox App Store Server API host (`PURCHASES_APPLE_API_SANDBOX_URL`).
    #[env(
        "PURCHASES_APPLE_API_SANDBOX_URL",
        default = "https://api.storekit-sandbox.itunes.apple.com"
    )]
    pub apple_api_sandbox_url: String,

    /// The Android package name (`PURCHASES_GOOGLE_PACKAGE_NAME`).
    #[env("PURCHASES_GOOGLE_PACKAGE_NAME")]
    pub google_package_name: Option<String>,

    /// The service account's email (`PURCHASES_GOOGLE_CLIENT_EMAIL`).
    #[env("PURCHASES_GOOGLE_CLIENT_EMAIL")]
    pub google_client_email: Option<String>,

    /// The service account's RSA private key, PEM (`PURCHASES_GOOGLE_PRIVATE_KEY`).
    #[env("PURCHASES_GOOGLE_PRIVATE_KEY")]
    pub google_private_key: Option<Secret>,

    /// The OAuth token endpoint (`PURCHASES_GOOGLE_TOKEN_URI`).
    #[env("PURCHASES_GOOGLE_TOKEN_URI", default = "https://oauth2.googleapis.com/token")]
    pub google_token_uri: String,

    /// The Play Developer API host (`PURCHASES_GOOGLE_BASE_URL`).
    #[env("PURCHASES_GOOGLE_BASE_URL", default = "https://androidpublisher.googleapis.com")]
    pub google_base_url: String,

    /// Acknowledge verified purchases (`PURCHASES_GOOGLE_ACKNOWLEDGE`).
    #[env("PURCHASES_GOOGLE_ACKNOWLEDGE", default = true)]
    pub google_acknowledge: bool,

    /// Authenticate every Pub/Sub push (`PURCHASES_GOOGLE_PUSH_AUTHENTICATE`); fail-closed.
    #[env("PURCHASES_GOOGLE_PUSH_AUTHENTICATE", default = true)]
    pub google_push_authenticate: bool,

    /// The OIDC audience of the push subscription (`PURCHASES_GOOGLE_PUSH_AUDIENCE`).
    #[env("PURCHASES_GOOGLE_PUSH_AUDIENCE")]
    pub google_push_audience: Option<String>,

    /// The service account Pub/Sub signs pushes as (`PURCHASES_GOOGLE_PUSH_SERVICE_ACCOUNT`).
    #[env("PURCHASES_GOOGLE_PUSH_SERVICE_ACCOUNT")]
    pub google_push_service_account: Option<String>,

    /// The `?token=` secret of the push endpoint (`PURCHASES_GOOGLE_PUSH_TOKEN`).
    #[env("PURCHASES_GOOGLE_PUSH_TOKEN")]
    pub google_push_token: Option<Secret>,

    /// Google's signing keys (`PURCHASES_GOOGLE_PUSH_JWKS_URL`).
    #[env(
        "PURCHASES_GOOGLE_PUSH_JWKS_URL",
        default = "https://www.googleapis.com/oauth2/v3/certs"
    )]
    pub google_push_jwks_url: String,

    /// Seconds the signing keys are cached (`PURCHASES_GOOGLE_PUSH_JWKS_CACHE_TTL`, ≥ 1).
    #[env("PURCHASES_GOOGLE_PUSH_JWKS_CACHE_TTL", default = "3600")]
    pub google_push_jwks_cache_ttl: Ranged<1, { i64::MAX }>,

    /// The Stripe secret key (`PURCHASES_STRIPE_SECRET`).
    #[env("PURCHASES_STRIPE_SECRET")]
    pub stripe_secret: Option<Secret>,

    /// The Stripe webhook signing secret (`PURCHASES_STRIPE_WEBHOOK_SECRET`).
    #[env("PURCHASES_STRIPE_WEBHOOK_SECRET")]
    pub stripe_webhook_secret: Option<Secret>,

    /// The Stripe API version sent with every call (`PURCHASES_STRIPE_API_VERSION`).
    #[env("PURCHASES_STRIPE_API_VERSION", default = "2026-05-27.dahlia")]
    pub stripe_api_version: String,

    /// The Stripe API base URL (`PURCHASES_STRIPE_BASE_URL`).
    #[env("PURCHASES_STRIPE_BASE_URL", default = "https://api.stripe.com/v1")]
    pub stripe_base_url: String,

    /// Seconds a webhook timestamp may be off (`PURCHASES_STRIPE_TOLERANCE`, ≥ 1).
    #[env("PURCHASES_STRIPE_TOLERANCE", default = "300")]
    pub stripe_tolerance: Ranged<1, { i64::MAX }>,

    /// The default billing mode of a new subscription (`PURCHASES_STRIPE_BILLING_MODE`:
    /// `classic` or `flexible`; blank sends none).
    #[env("PURCHASES_STRIPE_BILLING_MODE")]
    pub stripe_billing_mode: Option<String>,

    /// What a trial without a payment method does when it ends
    /// (`PURCHASES_STRIPE_MISSING_PAYMENT_METHOD`: `cancel`, `pause` or `create_invoice`).
    #[env("PURCHASES_STRIPE_MISSING_PAYMENT_METHOD")]
    pub stripe_missing_payment_method: Option<String>,

    /// The currency of a setup Checkout that passes none (`PURCHASES_STRIPE_CURRENCY`).
    #[env("PURCHASES_STRIPE_CURRENCY")]
    pub stripe_currency: Option<String>,

    /// How a `past_due` subscription is recorded (`PURCHASES_STRIPE_PAST_DUE`: `in_grace` or
    /// `on_hold`).
    #[env("PURCHASES_STRIPE_PAST_DUE", default = "in_grace")]
    pub stripe_past_due: String,
}

impl PurchasesConfig {
    /// The settings of the running application; the defaults outside one (never panics).
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// The built-in providers to register, in the order given, without repeats.
    #[must_use]
    pub fn provider_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for id in self.providers.split(',').map(|id| id.trim().to_ascii_lowercase()) {
            if !id.is_empty() && !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// The Apple certificate clock skew, in seconds.
    ///
    /// # Errors
    ///
    /// The PHP `InvalidConfigurationException::clockSkew()` message for anything but a whole
    /// number from 0 to 3600.
    pub fn apple_clock_skew(&self) -> Result<i64> {
        let raw = self.apple_certificate_clock_skew.trim();
        if raw.is_empty() {
            return Ok(60);
        }
        match raw.parse::<i64>() {
            Ok(seconds) if (0..=MAX_CLOCK_SKEW).contains(&seconds) && !raw.starts_with('+') => Ok(seconds),
            _ => Err(PurchasesError::InvalidConfiguration(format!(
                "[purchases.settings.apple.certificate_clock_skew] must be a whole number of seconds between 0 and {MAX_CLOCK_SKEW}; got '{}'.",
                raw.replace('\\', "\\\\").replace('\'', "\\'")
            ))),
        }
    }

    /// Whether a past-due Stripe subscription keeps access (`in_grace`).
    #[must_use]
    pub fn past_due_in_grace(&self) -> bool {
        !self.stripe_past_due.trim().eq_ignore_ascii_case("on_hold")
    }

    /// The Stripe secret key, when set.
    #[must_use]
    pub fn stripe_secret(&self) -> Option<&str> {
        filled_secret(self.stripe_secret.as_ref())
    }

    /// The Stripe webhook secret, when set.
    #[must_use]
    pub fn stripe_webhook_secret(&self) -> Option<&str> {
        filled_secret(self.stripe_webhook_secret.as_ref())
    }

    /// Checks the settings together, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than the build's, an unknown provider, a bad clock
    /// skew, billing mode, missing-payment-method behaviour, currency or past-due mode, or
    /// deduplication without the audit log.
    pub fn validate(&self) -> Result<()> {
        // PHP's `KeyType::fromConfig`: case-insensitive and trimmed; blank is bigint.
        let key_type = or(&self.key_type, "bigint").to_ascii_lowercase();
        ensure_one_of("purchases.key_type", &key_type, &["bigint", "uuid", "ulid"])?;
        let stored = crate::keys::owner_key_type();
        if key_type != stored {
            return Err(ConfigError::invalid(
                "purchases.key_type",
                &self.key_type,
                format!(
                    "this build stores `{stored}` keys (enable the `uuid-keys` or `ulid-keys` feature for another)"
                ),
            )
            .into());
        }
        for id in self.provider_ids() {
            if !BUILT_IN_PROVIDERS.contains(&id.as_str()) {
                return Err(ConfigError::not_one_of("purchases.providers", &id, &BUILT_IN_PROVIDERS).into());
            }
        }
        self.apple_clock_skew()?;
        if let Some(mode) = filled(self.stripe_billing_mode.as_deref()) {
            ensure_one_of("purchases.settings.stripe.billing_mode", mode, &["classic", "flexible"])?;
        }
        if let Some(behaviour) = filled(self.stripe_missing_payment_method.as_deref()) {
            ensure_one_of(
                "purchases.settings.stripe.missing_payment_method",
                behaviour,
                &["cancel", "create_invoice", "pause"],
            )?;
        }
        if let Some(currency) = filled(self.stripe_currency.as_deref())
            && (currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()))
        {
            return Err(PurchasesError::InvalidConfiguration(
                "[purchases.settings.stripe.currency] must be a three-letter ISO currency code.".to_owned(),
            ));
        }
        ensure_one_of(
            "purchases.settings.stripe.past_due",
            or(&self.stripe_past_due, "in_grace"),
            &["in_grace", "on_hold"],
        )?;
        if self.audit_deduplicate && !self.audit_enabled {
            return Err(dedup_without_audit());
        }
        Ok(())
    }
}

/// The PHP refusal of deduplication without the audit log.
pub(crate) fn dedup_without_audit() -> PurchasesError {
    PurchasesError::InvalidConfiguration(
        "[purchases.audit.deduplicate] needs the audit log, but [purchases.audit.enabled] is off.".to_owned(),
    )
}

/// `value` when it is set and not blank.
pub(crate) fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// The secret's value when it is set and not blank (used verbatim, never trimmed).
pub(crate) fn filled_secret(value: Option<&Secret>) -> Option<&str> {
    value.map(Secret::expose).filter(|value| !value.trim().is_empty())
}

/// `value`, or `default` when it is blank (`''` or whitespace: a host's `KEY=`).
fn or<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.trim().is_empty() { default } else { value.trim() }
}

#[cfg(test)]
mod tests {
    use laravel::config::Env;

    use super::*;

    fn with(envs: &[(&str, &str)]) -> PurchasesConfig {
        PurchasesConfig::from_env(&Env::from_iter(
            envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
        ))
    }

    #[test]
    fn the_key_type_takes_the_php_spellings_of_the_builds_type() {
        let stored = crate::keys::owner_key_type();
        // PHP's `KeyType::fromConfig`: case-insensitive, trimmed, blank is bigint.
        for spelling in [stored.to_owned(), stored.to_uppercase(), format!(" {stored} ")] {
            assert!(
                with(&[("PURCHASES_KEY_TYPE", &spelling)]).validate().is_ok(),
                "{spelling}"
            );
        }
        assert_eq!(
            with(&[("PURCHASES_KEY_TYPE", "")]).validate().is_ok(),
            stored == "bigint"
        );
        // Another real type names the feature that stores it; an unknown one is refused.
        let other = if stored == "uuid" { "ulid" } else { "uuid" };
        let error = with(&[("PURCHASES_KEY_TYPE", other)]).validate().err();
        let error = error.map_or_else(String::new, |error| error.to_string());
        assert!(
            error.contains("purchases.key_type") && error.contains("feature"),
            "{error}"
        );
        assert!(with(&[("PURCHASES_KEY_TYPE", "guid")]).validate().is_err());
    }
}
