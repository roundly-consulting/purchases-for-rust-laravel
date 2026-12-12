//! The `purchases` row and its factory.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::enums::Status;
use crate::error::Result;
use crate::models::{PurchaseItem, PurchaseRefund, factory_price, owner_key, owner_ref, read_money};

/// A one-off purchase (`purchases`), one row per provider purchase. Soft-deletable like the PHP
/// twin's, so [`Purchase::not_trashed`] is the live filter.
#[model(table = "purchases")]
pub struct Purchase {
    /// The key.
    pub id: i64,
    /// The owner's morph type.
    pub owner_type: Option<String>,
    /// The owner's key.
    pub owner_id: Option<crate::keys::OwnerKey>,
    /// The provider (`apple`, `google`, `stripe`).
    pub provider: Option<String>,
    /// The provider's purchase id.
    pub provider_id: Option<String>,
    /// The provider's transaction id.
    pub transaction_id: Option<String>,
    /// Where it stands.
    #[default]
    pub status: Status,
    /// The price, in minor units of `price_currency`.
    pub price: Option<Decimal>,
    /// The price's currency.
    pub price_currency: Option<String>,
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
}

impl Purchase {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("purchases.deleted_at").is_null()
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

    /// The live purchases of `owner` (`HasPurchases::purchases()`).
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

    /// Its live items.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn items(&self) -> Result<Vec<PurchaseItem>> {
        Ok(PurchaseItem::query()
            .filter(PurchaseItem::purchase_id.eq(self.id))
            .filter(PurchaseItem::not_trashed())
            .order_by(PurchaseItem::id.asc())
            .get()
            .await?)
    }

    /// Its live refunds.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn refunds(&self) -> Result<Vec<PurchaseRefund>> {
        Ok(PurchaseRefund::query()
            .filter(PurchaseRefund::purchase_id.eq(Some(self.id)))
            .filter(PurchaseRefund::not_trashed())
            .order_by(PurchaseRefund::id.asc())
            .get()
            .await?)
    }
}

/// Builds purchases like the PHP factory: an Apple purchase, completed, 0.99–999.99 USD.
#[factory(Purchase)]
pub struct PurchaseFactory;

impl PurchaseFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Purchase> {
        create!(Purchase {
            owner_type: None::<String>,
            owner_id: None::<crate::keys::OwnerKey>,
            provider: Some("apple".to_owned()),
            provider_id: Some(fake.uuid().to_string()),
            transaction_id: None::<String>,
            status: Status::Completed,
            price: Some(factory_price(fake.number(99_i64..=99_999))),
            price_currency: Some("USD".to_owned()),
            meta: Some(json!([])),
            last_event_at: None::<Timestamp>,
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
