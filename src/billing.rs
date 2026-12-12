//! Billing support (the PHP `Support\DatabaseBillingCustomers`, `SubscriptionLimit`,
//! `IdempotencyKey`, `BillingDefaults` and `SubscriptionLocator`).

use std::sync::Arc;

use laravel::cache::{self, LockTimeout};
use laravel::model::create;
use laravel::time::ToSpan;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::config::{PurchasesConfig, filled};
use crate::error::{PurchasesError, Result, framework};
use crate::models::{BillingCustomer, Subscription, SubscriptionItem, owner_key};
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::enums::{BillingMode, MissingPaymentMethod};

/// Where each owner's provider customer id is kept. The default keeps them in
/// `billing_customers`; bind your own `Arc<dyn BillingCustomers>` to keep them elsewhere.
#[async_trait]
pub trait BillingCustomers: Send + Sync {
    /// The owner's customer id at `provider`.
    async fn customer_id(&self, owner: &ModelRef, provider: &str) -> Result<Option<String>>;

    /// The owner of a provider customer.
    async fn owner(&self, provider: &str, customer_id: &str) -> Result<Option<ModelRef>>;

    /// Links the owner to a provider customer.
    async fn remember(&self, owner: &ModelRef, provider: &str, customer_id: &str) -> Result<()>;
}

/// The `billing_customers` table. A link the host soft-deleted is not used; linking the owner
/// again restores it.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatabaseBillingCustomers;

/// Whether the reference names a saved row (a positive or string key), as PHP's `$model->exists`.
pub(crate) fn exists(owner: &ModelRef) -> bool {
    match &owner.id {
        RefKey::Int(id) => *id > 0,
        RefKey::String(id) => !id.is_empty(),
    }
}

#[async_trait]
impl BillingCustomers for DatabaseBillingCustomers {
    async fn customer_id(&self, owner: &ModelRef, provider: &str) -> Result<Option<String>> {
        if !exists(owner) {
            return Ok(None);
        }
        let id = owner_key(owner)?;
        Ok(BillingCustomer::query()
            .filter(BillingCustomer::not_trashed())
            .filter(BillingCustomer::owner_type.eq(owner.kind.clone()))
            .filter(BillingCustomer::owner_id.eq(id))
            .filter(BillingCustomer::provider.eq(provider.to_owned()))
            .first()
            .await?
            .map(|customer| customer.provider_id))
    }

    async fn owner(&self, provider: &str, customer_id: &str) -> Result<Option<ModelRef>> {
        Ok(BillingCustomer::query()
            .filter(BillingCustomer::not_trashed())
            .filter(BillingCustomer::provider.eq(provider.to_owned()))
            .filter(BillingCustomer::provider_id.eq(customer_id.to_owned()))
            .first()
            .await?
            .map(|customer| customer.owner()))
    }

    async fn remember(&self, owner: &ModelRef, provider: &str, customer_id: &str) -> Result<()> {
        if !exists(owner) {
            return Err(PurchasesError::unsaved_owner(owner));
        }
        let id = owner_key(owner)?;
        let taken = BillingCustomer::query()
            .filter(BillingCustomer::provider.eq(provider.to_owned()))
            .filter(BillingCustomer::provider_id.eq(customer_id.to_owned()))
            .first()
            .await?;
        if let Some(taken) = taken
            && (taken.owner_type != owner.kind || taken.owner_id != id)
        {
            return Err(PurchasesError::customer_taken(customer_id));
        }
        let link = BillingCustomer::query()
            .filter(BillingCustomer::owner_type.eq(owner.kind.clone()))
            .filter(BillingCustomer::owner_id.eq(id))
            .filter(BillingCustomer::provider.eq(provider.to_owned()))
            .first()
            .await?;
        match link {
            Some(mut link) => {
                link.update()
                    .provider_id(customer_id.to_owned())
                    .deleted_at(None::<laravel::time::Timestamp>)
                    .await?;
            }
            None => {
                create!(BillingCustomer {
                    owner_type: owner.kind.clone(),
                    owner_id: id,
                    provider: provider.to_owned(),
                    provider_id: customer_id.to_owned(),
                })
                .await?;
            }
        }
        Ok(())
    }
}

/// The bound billing-customer store, the database one outside an app or when none is bound.
pub(crate) async fn customers() -> Arc<dyn BillingCustomers> {
    if laravel::context::Context::current().is_some()
        && let Ok(bound) = laravel::resolve::<dyn BillingCustomers>().await
    {
        return bound.into();
    }
    Arc::new(DatabaseBillingCustomers)
}

/// The owner's Stripe customer, or the PHP `BillingException::noCustomer()`.
pub(crate) async fn stripe_customer(owner: &ModelRef) -> Result<String> {
    customers()
        .await
        .customer_id(owner, "stripe")
        .await?
        .ok_or_else(|| PurchasesError::no_customer(owner))
}

/// Long enough for a Stripe call and the recording after it.
const LOCK_SECONDS: i64 = 120;

/// `purchases.subscriptions.one_per_owner`: a new Stripe subscription (or a Checkout that would
/// start one) is refused while the owner holds one that is not over. The check and the start
/// run under one atomic cache lock per owner.
pub(crate) async fn guard<T, F>(owner: &ModelRef, start: F) -> Result<T>
where
    T: Send + 'static,
    F: AsyncFnOnce() -> Result<T> + Send,
{
    let config = PurchasesConfig::current();
    if !config.one_subscription_per_owner {
        return start().await;
    }
    // One lock per owner whatever the spelling: the stored key, a ULID in PHP's lower case.
    let key = crate::keys::parse_owner_key(&owner.id)
        .map_or_else(|| owner.id.to_string(), |id| id.to_string().to_ascii_lowercase());
    let name = format!("purchases:subscription:{}:{key}", owner.kind);
    let lock = match filled(config.subscription_lock_store.as_deref()) {
        Some(store) => cache::store(store)
            .map_err(PurchasesError::lift)?
            .lock(&name, LOCK_SECONDS.seconds()),
        None => cache::lock(&name, LOCK_SECONDS.seconds()).map_err(PurchasesError::lift)?,
    };
    let owner_ref = owner.clone();
    let outcome = lock
        .block(crate::time::seconds(config.subscription_lock_wait.get()))
        .get(async move || {
            let ongoing = match Subscription::of(&owner_ref) {
                Ok(query) => query.filter(Subscription::ongoing()).exists().await?,
                Err(error) => return Err(framework(error)),
            };
            if ongoing {
                return Err(framework(PurchasesError::already_subscribed(&owner_ref)));
            }
            start().await.map_err(framework)
        })
        .await;
    match outcome {
        Ok(value) => Ok(value),
        Err(error) if error.is::<LockTimeout>() => Err(PurchasesError::subscription_locked(owner)),
        Err(error) => Err(PurchasesError::lift(error)),
    }
}

/// Stripe's idempotency-key limit.
pub const MAX_IDEMPOTENCY_KEY_LENGTH: usize = 255;

/// The caller's idempotency key, or a fresh UUID.
pub(crate) fn idempotency_key(key: Option<&str>) -> Result<String> {
    match key {
        None => Ok(laravel::str::uuid().to_string()),
        Some(key) => validated_key(key.to_owned()),
    }
}

/// A key for one step of a call that sends several requests.
pub(crate) fn derive_key(key: &str, step: &str) -> Result<String> {
    validated_key(format!("{key}:{step}"))
}

fn validated_key(key: String) -> Result<String> {
    if crate::data::blank(&key) || key.len() > MAX_IDEMPOTENCY_KEY_LENGTH {
        return Err(PurchasesError::billing(format!(
            "An idempotency key must be 1 to {MAX_IDEMPOTENCY_KEY_LENGTH} characters long."
        )));
    }
    Ok(key)
}

/// `purchases.settings.stripe.billing_mode`.
pub(crate) fn billing_mode() -> Option<BillingMode> {
    filled(PurchasesConfig::current().stripe_billing_mode.as_deref()).and_then(BillingMode::parse)
}

/// `purchases.settings.stripe.missing_payment_method`.
pub(crate) fn trial_end_behavior() -> Option<MissingPaymentMethod> {
    filled(PurchasesConfig::current().stripe_missing_payment_method.as_deref()).and_then(MissingPaymentMethod::parse)
}

/// `purchases.settings.stripe.currency`, lower-cased.
pub(crate) fn default_currency() -> Result<Option<String>> {
    let config = PurchasesConfig::current();
    let Some(currency) = filled(config.stripe_currency.as_deref()) else {
        return Ok(None);
    };
    if !is_currency(currency) {
        return Err(PurchasesError::InvalidConfiguration(
            "[purchases.settings.stripe.currency] must be a three-letter ISO currency code.".to_owned(),
        ));
    }
    Ok(Some(currency.to_ascii_lowercase()))
}

/// A three-letter code.
pub(crate) fn is_currency(currency: &str) -> bool {
    currency.len() == 3 && currency.bytes().all(|byte| byte.is_ascii_alphabetic())
}

/// A billing mode needs API version 2025-06-30.basil.
pub(crate) fn assert_supports(mode: Option<BillingMode>) -> Result<()> {
    if mode.is_some() {
        assert_api_version(BillingMode::MINIMUM_API_VERSION, "A billing mode")?;
    }
    Ok(())
}

/// API versions are dated: their first ten characters order them.
pub(crate) fn assert_api_version(minimum: &str, feature: &str) -> Result<()> {
    let config = PurchasesConfig::current();
    let version = filled(Some(&config.stripe_api_version)).unwrap_or(crate::providers::stripe::API_VERSION);
    let head = |text: &str| text.get(..10).map_or_else(|| text.to_owned(), str::to_owned);
    if head(version) < head(minimum) {
        return Err(PurchasesError::billing(format!(
            "{feature} needs Stripe API version {minimum} or later; [purchases.settings.stripe.api_version] is {version}."
        )));
    }
    Ok(())
}

/// A subscription named by its row or its Stripe id.
#[derive(Debug, Clone)]
pub enum SubscriptionRef {
    /// A recorded subscription (it must be Stripe's).
    Model(Box<Subscription>),
    /// A Stripe `sub_…` id.
    Id(String),
}

impl From<Subscription> for SubscriptionRef {
    fn from(subscription: Subscription) -> Self {
        Self::Model(Box::new(subscription))
    }
}

impl From<&Subscription> for SubscriptionRef {
    fn from(subscription: &Subscription) -> Self {
        Self::Model(Box::new(subscription.clone()))
    }
}

impl From<&str> for SubscriptionRef {
    fn from(id: &str) -> Self {
        Self::Id(id.to_owned())
    }
}

impl From<String> for SubscriptionRef {
    fn from(id: String) -> Self {
        Self::Id(id)
    }
}

impl SubscriptionRef {
    /// The Stripe id (`SubscriptionLocator::id()`).
    pub(crate) fn stripe_id(&self) -> Result<String> {
        match self {
            Self::Id(id) => filled_id(id, "subscription"),
            Self::Model(subscription) => {
                if subscription.provider.as_deref() != Some("stripe") {
                    return Err(PurchasesError::not_stripe("subscription"));
                }
                filled_id(subscription.provider_id.as_deref().unwrap_or_default(), "subscription")
            }
        }
    }
}

/// A subscription item named by its row or its Stripe id.
#[derive(Debug, Clone)]
pub enum ItemRef {
    /// A recorded item.
    Model(Box<SubscriptionItem>),
    /// A Stripe `si_…` id.
    Id(String),
}

impl From<SubscriptionItem> for ItemRef {
    fn from(item: SubscriptionItem) -> Self {
        Self::Model(Box::new(item))
    }
}

impl From<&SubscriptionItem> for ItemRef {
    fn from(item: &SubscriptionItem) -> Self {
        Self::Model(Box::new(item.clone()))
    }
}

impl From<&str> for ItemRef {
    fn from(id: &str) -> Self {
        Self::Id(id.to_owned())
    }
}

impl From<String> for ItemRef {
    fn from(id: String) -> Self {
        Self::Id(id)
    }
}

impl ItemRef {
    /// The Stripe id (`ItemChange::itemId()`).
    pub(crate) fn stripe_id(&self) -> Result<String> {
        let id = match self {
            Self::Model(item) => item.provider_id.clone().unwrap_or_default(),
            Self::Id(id) => id.clone(),
        };
        if crate::data::blank(&id) {
            return Err(PurchasesError::billing("The subscription item has no Stripe id."));
        }
        Ok(id)
    }
}

fn filled_id(id: &str, what: &str) -> Result<String> {
    if crate::data::blank(id) {
        return Err(PurchasesError::billing(format!("The {what} has no Stripe id.")));
    }
    Ok(id.to_owned())
}

/// The Stripe subscription an item belongs to: the recorded Stripe subscription, else Stripe's
/// answer (`SubscriptionLocator::forItem()`).
pub(crate) async fn subscription_for_item(item: &str) -> Result<String> {
    let stored = SubscriptionItem::query()
        .filter(SubscriptionItem::not_trashed())
        .filter(SubscriptionItem::provider_id.eq(Some(item.to_owned())))
        .get()
        .await?;
    for stored in stored {
        let subscription = Subscription::query()
            .filter(Subscription::not_trashed())
            .filter(Subscription::id.eq(stored.subscription_id))
            .first()
            .await?;
        if let Some(subscription) = subscription
            && subscription.provider.as_deref() == Some("stripe")
        {
            return SubscriptionRef::from(subscription).stripe_id();
        }
    }
    let body = BillingApi::get(
        &BillingApi::path(&["subscription_items", item])?,
        serde_json::Value::Null,
    )
    .await?
    .body;
    let subscription = match body.get("subscription") {
        Some(serde_json::Value::Object(object)) => {
            object.get("id").and_then(serde_json::Value::as_str).map(str::to_owned)
        }
        Some(serde_json::Value::String(id)) => Some(id.clone()),
        _ => None,
    };
    filled_id(subscription.as_deref().unwrap_or_default(), "subscription item")
}
