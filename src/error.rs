//! The package's error types, with the PHP twin's exception messages. Purchases ships no
//! language files, so every message is the PHP English text.

use std::fmt;

use money_for_rust_laravel::MoneyError;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;

/// Everything the purchases API can fail with. Each variant is one of the PHP twin's exceptions
/// (named in its doc), with the same message.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum PurchasesError {
    /// `VerificationException`: a notification or callback failed its signature, trust or
    /// identity checks, or the store rejected what it names. The webhook answers 400.
    #[error("{0}")]
    #[status(400)]
    Verification(String),

    /// `UnknownProviderException`: no provider is registered under the id.
    #[error("No provider registered for [{0}].")]
    #[status(400)]
    UnknownProvider(String),

    /// `EventInProgressException`: a redelivery arrived while the first delivery still
    /// processes the event. The webhook answers 409 so the store retries it.
    #[error("The {provider} event [{event_id}] is still being processed; deliver it again later.")]
    #[status(409)]
    EventInProgress {
        /// The provider.
        provider: String,
        /// The provider's event id.
        event_id: String,
    },

    /// `InvalidProviderNotificationException`: an audited notification can't be replayed.
    #[error("{0}")]
    #[status(422)]
    InvalidNotification(String),

    /// `InvalidConfigurationException`: a setting the package can't run with.
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(String),

    /// `UnsupportedCapabilityException::billing()`: outbound billing on a provider without it.
    #[error("The [{0}] provider does not support outbound billing. Only a registered Stripe provider does.")]
    #[status(500)]
    UnsupportedCapability(String),

    /// `BillingException`: a billing call the package refused before reaching Stripe.
    #[error("{0}")]
    #[status(422)]
    Billing(String),

    /// A store (Apple, Google) answered an error or could not be reached; the PHP twin lets
    /// the HTTP client's `RequestException` / `ConnectionException` through. `status` is the
    /// store's answer, `None` when it was not reached.
    #[error("{message}")]
    #[status(502)]
    Store {
        /// The HTTP status the store answered.
        status: Option<u16>,
        /// What went wrong (the URL without its query string, never a credential).
        message: String,
    },

    /// The `StripeException` family: Stripe refused a call, or could not be reached.
    #[error(transparent)]
    #[status(502)]
    Stripe(Box<StripeError>),

    /// An owner whose key isn't one the owner columns store (`PURCHASES_KEY_TYPE`, the build's
    /// [`OwnerKey`](crate::OwnerKey)), or a non-canonical spelling of one.
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::keys::described(), .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// A money error: an unknown currency, an amount that doesn't fit.
    #[error(transparent)]
    #[status(422)]
    Money(MoneyError),

    /// A framework error: the database, the cache or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl PurchasesError {
    /// The package error inside a framework error (one that crossed a transaction or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(purchases) = error.downcast_ref::<Self>() {
            return purchases.clone();
        }
        if let Some(money) = error.downcast_ref::<MoneyError>() {
            return Self::Money(money.clone());
        }
        Self::Framework(error)
    }

    /// Whether it is a [`Verification`](Self::Verification) refusal.
    #[must_use]
    pub fn is_verification(&self) -> bool {
        matches!(self, Self::Verification(_))
    }

    /// The Stripe error, when Stripe refused the call.
    #[must_use]
    pub fn stripe(&self) -> Option<&StripeError> {
        match self {
            Self::Stripe(error) => Some(error),
            _ => None,
        }
    }

    pub(crate) fn verification(message: impl Into<String>) -> Self {
        Self::Verification(message.into())
    }

    pub(crate) fn billing(message: impl Into<String>) -> Self {
        Self::Billing(message.into())
    }

    /// `BillingException::noCustomer()`.
    pub(crate) fn no_customer(owner: &ModelRef) -> Self {
        Self::billing(format!(
            "The {} has no Stripe customer yet. Sync one first with Purchases::stripe()->customers()->sync().",
            basename(&owner.kind)
        ))
    }

    /// `BillingException::unsavedOwner()`.
    pub(crate) fn unsaved_owner(owner: &ModelRef) -> Self {
        Self::billing(format!(
            "The {} is not saved, so no Stripe customer can be linked to it.",
            basename(&owner.kind)
        ))
    }

    /// `BillingException::customerTaken()`.
    pub(crate) fn customer_taken(customer: &str) -> Self {
        Self::billing(format!(
            "Stripe customer [{customer}] already belongs to another owner."
        ))
    }

    /// `BillingException::alreadySubscribed()`.
    pub(crate) fn already_subscribed(owner: &ModelRef) -> Self {
        Self::billing(format!(
            "The {} already has a subscription that is not over, and [purchases.subscriptions.one_per_owner] allows one.",
            basename(&owner.kind)
        ))
    }

    /// `BillingException::subscriptionLocked()`.
    pub(crate) fn subscription_locked(owner: &ModelRef) -> Self {
        Self::billing(format!(
            "Another subscription is being started for the {}; try again.",
            basename(&owner.kind)
        ))
    }

    /// `BillingException::notStripe()`.
    pub(crate) fn not_stripe(what: &str) -> Self {
        Self::billing(format!("The {what} is not a Stripe {what}."))
    }
}

/// The short name of a morph type (`App\Models\Company` → `Company`), as PHP's `class_basename`.
pub(crate) fn basename(kind: &str) -> &str {
    kind.rsplit(['\\', '/']).next().unwrap_or(kind)
}

impl From<laravel::Error> for PurchasesError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<MoneyError> for PurchasesError {
    fn from(error: MoneyError) -> Self {
        Self::Money(error)
    }
}

impl From<ConfigError> for PurchasesError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error.to_string())
    }
}

impl From<StripeError> for PurchasesError {
    fn from(error: StripeError) -> Self {
        Self::Stripe(Box::new(error))
    }
}

/// The package error as a framework error, unwrapping a framework error it wrapped.
pub(crate) fn framework(error: PurchasesError) -> laravel::Error {
    match error {
        PurchasesError::Framework(inner) => inner,
        other => laravel::Error::from(other),
    }
}

/// The package's result type.
pub type Result<T, E = PurchasesError> = std::result::Result<T, E>;

/// Which `StripeException` subclass an error is (the PHP class, by its role).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StripeErrorKind {
    /// `StripeApiException`: a server error, a conflict, or an answer that could not be read.
    Api,
    /// `StripeAuthenticationException`: HTTP 401 or 403.
    Authentication,
    /// `StripeCardException`: a `card_error` (a decline).
    Card,
    /// `StripeConnectionException`: Stripe could not be reached.
    Connection,
    /// `StripeIdempotencyException`: an `idempotency_error`.
    Idempotency,
    /// `StripeInvalidRequestException`: an `invalid_request_error`, HTTP 400 or 404.
    InvalidRequest,
    /// `StripeRateLimitException`: HTTP 429.
    RateLimit,
}

impl StripeErrorKind {
    /// The PHP class's basename (`StripeCardException`).
    #[must_use]
    pub const fn php_class(self) -> &'static str {
        match self {
            Self::Api => "StripeApiException",
            Self::Authentication => "StripeAuthenticationException",
            Self::Card => "StripeCardException",
            Self::Connection => "StripeConnectionException",
            Self::Idempotency => "StripeIdempotencyException",
            Self::InvalidRequest => "StripeInvalidRequestException",
            Self::RateLimit => "StripeRateLimitException",
        }
    }
}

/// A Stripe call that failed: Stripe's error, classified as the PHP twin classifies it. The
/// message has every secret key redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct StripeError {
    /// Which kind of failure it is.
    pub kind: StripeErrorKind,
    /// The (redacted) message.
    pub message: String,
    /// Stripe's `error.type`.
    pub stripe_type: Option<String>,
    /// Stripe's `error.code`.
    pub stripe_code: Option<String>,
    /// Stripe's `error.decline_code`.
    pub decline_code: Option<String>,
    /// Stripe's `error.param`.
    pub param: Option<String>,
    /// The HTTP status, when Stripe answered.
    pub http_status: Option<u16>,
    /// Stripe's `Request-Id`.
    pub request_id: Option<String>,
    /// The `Idempotency-Key` the call was sent with; retry with it to replay the first answer.
    pub idempotency_key: Option<String>,
}

impl StripeError {
    /// `StripeException::fromError()`: classifies Stripe's error object by its type and the
    /// HTTP status, in the PHP order.
    #[must_use]
    pub fn from_error(
        status: u16,
        error: &serde_json::Map<String, serde_json::Value>,
        request_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Self {
        let text = |key: &str| {
            error
                .get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let stripe_type = text("type");
        let kind = match (stripe_type.as_deref(), status) {
            (Some("idempotency_error"), _) => StripeErrorKind::Idempotency,
            (Some("card_error"), _) => StripeErrorKind::Card,
            (_, 401 | 403) => StripeErrorKind::Authentication,
            (_, 429) => StripeErrorKind::RateLimit,
            (_, 409) => StripeErrorKind::Api,
            (Some("invalid_request_error"), _) | (_, 400 | 404) => StripeErrorKind::InvalidRequest,
            _ => StripeErrorKind::Api,
        };
        Self {
            kind,
            message: text("message").unwrap_or_else(|| format!("Stripe answered HTTP {status}.")),
            stripe_type,
            stripe_code: text("code"),
            decline_code: text("decline_code"),
            param: text("param"),
            http_status: Some(status),
            request_id,
            idempotency_key,
        }
    }

    /// `StripeException::unreachable()`.
    #[must_use]
    pub fn unreachable(reason: &str, idempotency_key: Option<String>) -> Self {
        Self::bare(
            StripeErrorKind::Connection,
            format!("Stripe could not be reached: {reason}"),
            None,
            idempotency_key,
        )
    }

    /// `StripeException::unreadable()`.
    #[must_use]
    pub fn unreadable(status: u16, idempotency_key: Option<String>) -> Self {
        Self::bare(
            StripeErrorKind::Api,
            format!("Stripe's answer could not be read (HTTP {status})."),
            Some(status),
            idempotency_key,
        )
    }

    fn bare(kind: StripeErrorKind, message: String, http_status: Option<u16>, idempotency_key: Option<String>) -> Self {
        Self {
            kind,
            message,
            stripe_type: None,
            stripe_code: None,
            decline_code: None,
            param: None,
            http_status,
            request_id: None,
            idempotency_key,
        }
    }
}

impl fmt::Display for StripeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl fmt::Debug for StripeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StripeError")
            .field("kind", &self.kind)
            .field("message", &self.message)
            .field("stripe_type", &self.stripe_type)
            .field("stripe_code", &self.stripe_code)
            .field("decline_code", &self.decline_code)
            .field("param", &self.param)
            .field("http_status", &self.http_status)
            .field("request_id", &self.request_id)
            .field("idempotency_key", &self.idempotency_key)
            .finish()
    }
}

impl std::error::Error for StripeError {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn company() -> ModelRef {
        ModelRef::new("App\\Models\\Company", 7_i64)
    }

    #[test]
    fn billing_refusals_name_the_owner_by_basename() {
        assert_eq!(
            PurchasesError::no_customer(&company()).to_string(),
            "The Company has no Stripe customer yet. Sync one first with Purchases::stripe()->customers()->sync()."
        );
        assert_eq!(
            PurchasesError::unsaved_owner(&company()).to_string(),
            "The Company is not saved, so no Stripe customer can be linked to it."
        );
        assert_eq!(
            PurchasesError::customer_taken("cus_1").to_string(),
            "Stripe customer [cus_1] already belongs to another owner."
        );
        assert!(
            PurchasesError::already_subscribed(&company())
                .to_string()
                .starts_with("The Company already has")
        );
        assert_eq!(
            PurchasesError::subscription_locked(&company()).to_string(),
            "Another subscription is being started for the Company; try again."
        );
        assert_eq!(
            PurchasesError::not_stripe("subscription").to_string(),
            "The subscription is not a Stripe subscription."
        );
        assert_eq!(basename("Company"), "Company");
        assert_eq!(basename("app/models/Team"), "Team");
    }

    #[test]
    fn a_framework_error_is_lifted_back_to_the_package_error() {
        let lifted = PurchasesError::lift(laravel::Error::from(PurchasesError::verification("no")));
        assert!(lifted.is_verification());
        let Err(money) = money_for_rust_laravel::Money::of_minor(1, "NOPE") else {
            panic!("an unknown currency");
        };
        assert!(matches!(
            PurchasesError::lift(laravel::Error::from(money.clone())),
            PurchasesError::Money(_)
        ));
        assert!(matches!(PurchasesError::from(money), PurchasesError::Money(_)));
        let wrapped = framework(PurchasesError::verification("no"));
        assert!(PurchasesError::from(wrapped).is_verification());
        let stripe = StripeError::unreachable("timeout", None);
        let error = PurchasesError::from(stripe.clone());
        assert_eq!(error.stripe(), Some(&stripe));
        assert!(PurchasesError::verification("x").stripe().is_none());
    }

    #[test]
    fn stripe_errors_classify_as_php_does() {
        let error = |status: u16, body: serde_json::Value| {
            StripeError::from_error(status, body.as_object().unwrap_or(&serde_json::Map::new()), None, None).kind
        };
        assert_eq!(error(402, json!({"type": "card_error"})), StripeErrorKind::Card);
        assert_eq!(
            error(400, json!({"type": "idempotency_error"})),
            StripeErrorKind::Idempotency
        );
        assert_eq!(error(403, json!({})), StripeErrorKind::Authentication);
        assert_eq!(error(429, json!({})), StripeErrorKind::RateLimit);
        assert_eq!(
            error(409, json!({"type": "invalid_request_error"})),
            StripeErrorKind::Api
        );
        assert_eq!(error(404, json!({})), StripeErrorKind::InvalidRequest);
        assert_eq!(error(500, json!({})), StripeErrorKind::Api);
        let names: Vec<&str> = [
            StripeErrorKind::Api,
            StripeErrorKind::Authentication,
            StripeErrorKind::Card,
            StripeErrorKind::Connection,
            StripeErrorKind::Idempotency,
            StripeErrorKind::InvalidRequest,
            StripeErrorKind::RateLimit,
        ]
        .into_iter()
        .map(StripeErrorKind::php_class)
        .collect();
        assert!(
            names
                .iter()
                .all(|name| name.starts_with("Stripe") && name.ends_with("Exception"))
        );
        assert_eq!(
            StripeError::unreadable(502, None).message,
            "Stripe's answer could not be read (HTTP 502)."
        );
    }
}
