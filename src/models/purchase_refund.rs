//! The `purchase_refunds` row and its factory.

use laravel::db::{Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use serde_json::{Value, json};

use crate::error::Result;
use crate::models::{Purchase, factory_price, read_money};

/// A refund or chargeback (`purchase_refunds`), one row per provider refund.
#[model(table = "purchase_refunds")]
pub struct PurchaseRefund {
    /// The key.
    pub id: i64,
    /// The refunded purchase, when it is known.
    pub purchase_id: Option<i64>,
    /// The provider.
    pub provider: Option<String>,
    /// The provider's refund id.
    pub provider_id: Option<String>,
    /// The refunded transaction.
    pub transaction_id: Option<String>,
    /// Why it was refunded.
    pub reason: Option<String>,
    /// Whether it is a chargeback (a dispute).
    #[default]
    pub chargeback: bool,
    /// The refunded amount, in minor units of `price_currency`.
    pub price: Option<Decimal>,
    /// The amount's currency.
    pub price_currency: Option<String>,
    /// When it was refunded.
    pub refunded_at: Option<Timestamp>,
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

impl PurchaseRefund {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("purchase_refunds.deleted_at").is_null()
    }

    /// Chargebacks only (`scopeChargebacks`).
    #[must_use]
    pub fn chargebacks() -> Condition {
        Self::chargeback.eq(true)
    }

    /// Of `provider`.
    #[must_use]
    pub fn for_provider(provider: &str) -> Condition {
        Self::provider.eq(Some(provider.to_owned()))
    }

    /// With the provider's id.
    #[must_use]
    pub fn by_provider_id(id: &str) -> Condition {
        Self::provider_id.eq(Some(id.to_owned()))
    }

    /// With the transaction id.
    #[must_use]
    pub fn by_transaction(id: &str) -> Condition {
        Self::transaction_id.eq(Some(id.to_owned()))
    }

    /// The refunded amount, as money.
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

    /// The refunded purchase, deleted or not.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn purchase(&self) -> Result<Option<Purchase>> {
        match self.purchase_id {
            Some(id) => Ok(Purchase::query().filter(Purchase::id.eq(id)).first().await?),
            None => Ok(None),
        }
    }
}

/// Builds refunds like the PHP factory: a Stripe refund of 0.99–999.99 USD, refunded now.
#[factory(PurchaseRefund)]
pub struct PurchaseRefundFactory;

impl PurchaseRefundFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<PurchaseRefund> {
        create!(PurchaseRefund {
            purchase_id: None::<i64>,
            provider: Some("stripe".to_owned()),
            provider_id: Some(fake.uuid().to_string()),
            transaction_id: Some(fake.uuid().to_string()),
            reason: None::<String>,
            chargeback: false,
            price: Some(factory_price(fake.number(99_i64..=99_999))),
            price_currency: Some("USD".to_owned()),
            refunded_at: Some(crate::time::now()),
            meta: Some(json!([])),
            last_event_at: None::<Timestamp>,
        })
    }

    /// A chargeback, for a dispute.
    #[must_use]
    pub fn chargeback(self) -> Self {
        self.state(|row, _| row.chargeback(true).reason(Some("dispute".to_owned())))
    }

    /// Of `purchase`.
    #[must_use]
    pub fn for_purchase(self, purchase: &Purchase) -> Self {
        let id = purchase.id;
        self.state(move |row, _| row.purchase_id(Some(id)))
    }
}
