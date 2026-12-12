//! The `subscriptions` row and its factory.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::enums::Status;
use crate::error::Result;
use crate::models::{SubscriptionItem, factory_price, owner_key, owner_ref, read_money};
use crate::time;

/// A subscription (`subscriptions`), one row per provider subscription. Soft-deletable like the
/// PHP twin's, so [`Subscription::not_trashed`] is the live filter.
#[model(table = "subscriptions")]
pub struct Subscription {
    /// The key.
    pub id: i64,
    /// The owner's morph type.
    pub owner_type: Option<String>,
    /// The owner's key.
    pub owner_id: Option<crate::keys::OwnerKey>,
    /// The provider (`apple`, `google`, `stripe`).
    pub provider: Option<String>,
    /// The provider's subscription id (Apple's original transaction id, Google's purchase
    /// token, a Stripe `sub_…`).
    pub provider_id: Option<String>,
    /// The provider's latest transaction id.
    pub transaction_id: Option<String>,
    /// The plan name.
    pub name: String,
    /// Where it stands.
    #[default]
    pub status: Status,
    /// The price, in minor units of `price_currency`.
    pub price: Option<Decimal>,
    /// The price's currency.
    pub price_currency: Option<String>,
    /// When the paid period started.
    pub active_from: Option<Timestamp>,
    /// When the trial ends.
    pub trial_ends_at: Option<Timestamp>,
    /// When the paid period ends.
    pub ends_at: Option<Timestamp>,
    /// The provider's payload of the latest event.
    pub meta: Option<Value>,
    /// The provider time of the latest event applied to the row.
    pub last_event_at: Option<Timestamp>,
    /// When it was made.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// Stripe: it ends at `ends_at` instead of renewing.
    #[default]
    pub cancel_at_period_end: bool,
    /// Stripe: when a scheduled cancellation takes effect.
    pub cancels_at: Option<Timestamp>,
}

impl Subscription {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("subscriptions.deleted_at").is_null()
    }

    /// Of `provider` (`scopeForProvider`).
    #[must_use]
    pub fn for_provider(provider: &str) -> Condition {
        Self::provider.eq(Some(provider.to_owned()))
    }

    /// With the provider's id (`scopeByProviderId`).
    #[must_use]
    pub fn by_provider_id(id: &str) -> Condition {
        Self::provider_id.eq(Some(id.to_owned()))
    }

    /// With the transaction id (`scopeByTransaction`).
    #[must_use]
    pub fn by_transaction(id: &str) -> Condition {
        Self::transaction_id.eq(Some(id.to_owned()))
    }

    /// Entitled at `now` (`scopeActive`): completed or in grace, and not past `ends_at`.
    #[must_use]
    pub fn active(now: Timestamp) -> Condition {
        Self::status.is_in([Status::Completed, Status::InGrace])
            & (Self::ends_at.is_null() | Self::ends_at.gt(Some(now)))
    }

    /// In a trial at `now` (`scopeTrialing`).
    #[must_use]
    pub fn trialing(now: Timestamp) -> Condition {
        Self::trial_ends_at.is_not_null() & Self::trial_ends_at.gt(Some(now))
    }

    /// Ending within `days` days of `now` (`scopeExpiring`).
    #[must_use]
    pub fn expiring(now: Timestamp, days: i64) -> Condition {
        Self::ends_at.is_not_null() & Self::ends_at.ge(Some(now)) & Self::ends_at.le(Some(time::plus_days(now, days)))
    }

    /// Not over (`scopeOngoing`): neither canceled, failed nor refunded.
    #[must_use]
    pub fn ongoing() -> Condition {
        Self::status.is_not_in([Status::Canceled, Status::Failed, Status::Refunded])
    }

    /// Canceled (`scopeCanceled`).
    #[must_use]
    pub fn canceled() -> Condition {
        Self::status.eq(Status::Canceled)
    }

    /// The live subscriptions of `owner` (`HasPurchases::subscriptions()`).
    ///
    /// # Errors
    ///
    /// [`PurchasesError::UnsupportedKey`](crate::PurchasesError::UnsupportedKey) for a
    /// non-integer key.
    pub fn of(owner: &ModelRef) -> Result<Builder<Self>> {
        let id = owner_key(owner)?;
        Ok(Self::query()
            .filter(Self::owner_type.eq(Some(owner.kind.clone())))
            .filter(Self::owner_id.eq(Some(id)))
            .filter(Self::not_trashed()))
    }

    /// The owner, as a `{type, id}` reference.
    #[must_use]
    pub fn owner(&self) -> Option<ModelRef> {
        owner_ref(self.owner_type.as_ref(), self.owner_id)
    }

    /// The price, as money.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn price_money(&self) -> Result<Option<Money>> {
        read_money("price", self.price.as_ref(), self.price_currency.as_ref())
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Whether the customer is entitled now: an active status, and not past `ends_at`.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status.is_active() && self.ends_at.is_none_or(|ends| ends > time::now())
    }

    /// Whether it is in a trial now.
    #[must_use]
    pub fn on_trial(&self) -> bool {
        self.trial_ends_at.is_some_and(|ends| ends > time::now())
    }

    /// Whole days until `ends_at` (0 once it passed), or `None` without one.
    #[must_use]
    pub fn days_until_renewal(&self) -> Option<i64> {
        self.ends_at.map(|ends| time::days_between(time::now(), ends).max(0))
    }

    /// Whether it ends within `days` days (7 in PHP).
    #[must_use]
    pub fn is_expiring(&self, days: i64) -> bool {
        let now = time::now();
        self.ends_at
            .is_some_and(|ends| ends >= now && ends <= time::plus_days(now, days))
    }

    /// Its live items.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn items(&self) -> Result<Vec<SubscriptionItem>> {
        Ok(SubscriptionItem::query()
            .filter(SubscriptionItem::subscription_id.eq(self.id))
            .filter(SubscriptionItem::not_trashed())
            .order_by(SubscriptionItem::id.asc())
            .get()
            .await?)
    }

    /// Its live item billing `price_id`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn item_for(&self, price_id: &str) -> Result<Option<SubscriptionItem>> {
        Ok(SubscriptionItem::query()
            .filter(SubscriptionItem::subscription_id.eq(self.id))
            .filter(SubscriptionItem::not_trashed())
            .filter(SubscriptionItem::price_id.eq(Some(price_id.to_owned())))
            .order_by(SubscriptionItem::id.asc())
            .first()
            .await?)
    }
}

/// Builds subscriptions like the PHP factory: an Apple subscription, completed, active from now,
/// 0.99–999.99 USD.
#[factory(Subscription)]
pub struct SubscriptionFactory;

impl SubscriptionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Subscription> {
        create!(Subscription {
            owner_type: None::<String>,
            owner_id: None::<crate::keys::OwnerKey>,
            provider: Some("apple".to_owned()),
            provider_id: Some(fake.uuid().to_string()),
            transaction_id: None::<String>,
            name: fake.words(2),
            status: Status::Completed,
            price: Some(factory_price(fake.number(99_i64..=99_999))),
            price_currency: Some("USD".to_owned()),
            active_from: Some(time::now()),
            trial_ends_at: None::<Timestamp>,
            ends_at: None::<Timestamp>,
            meta: Some(json!([])),
            last_event_at: None::<Timestamp>,
            cancels_at: None::<Timestamp>,
        })
    }

    /// Owned by `owner` (an integer key; any other key leaves it ownerless).
    #[must_use]
    pub fn owned_by(self, owner: &ModelRef) -> Self {
        let kind = owner.kind.clone();
        let id = owner_key(owner).ok();
        self.state(move |row, _| row.owner_type(id.map(|_| kind.clone())).owner_id(id))
    }
}
