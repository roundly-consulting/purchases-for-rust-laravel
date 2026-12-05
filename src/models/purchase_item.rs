//! The `purchase_items` row and its factory.

use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;

use crate::error::Result;
use crate::models::{Purchase, factory_price, read_money};

/// A line item of a purchase (`purchase_items`).
#[model(table = "purchase_items")]
pub struct PurchaseItem {
    /// The key.
    pub id: i64,
    /// The purchase.
    pub purchase_id: i64,
    /// The provider's id of the item.
    pub provider_id: Option<String>,
    /// The item's name.
    pub name: String,
    /// The price, in minor units of `price_currency`.
    pub price: Option<Decimal>,
    /// The price's currency.
    pub price_currency: Option<String>,
    /// How many.
    #[default]
    pub quantity: i64,
    /// When it was made.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,

    /// The purchase.
    #[belongs_to]
    pub purchase: BelongsTo<Purchase>,
}

impl PurchaseItem {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("purchase_items.deleted_at").is_null()
    }

    /// The price, as money.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn price_money(&self) -> Result<Option<Money>> {
        read_money("price", self.price.as_ref(), self.price_currency.as_ref())
    }
}

/// Builds items like the PHP factory: a fresh purchase, 1–5 of 0.99–999.99 USD.
#[factory(PurchaseItem)]
pub struct PurchaseItemFactory;

impl PurchaseItemFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<PurchaseItem> {
        create!(PurchaseItem {
            purchase: Purchase::factory(),
            provider_id: Some(fake.uuid().to_string()),
            name: fake.words(2),
            price: Some(factory_price(fake.number(99_i64..=99_999))),
            price_currency: Some("USD".to_owned()),
            quantity: fake.number(1_i64..=5),
        })
    }

    /// Of `purchase`.
    #[must_use]
    pub fn for_purchase(self, purchase: &Purchase) -> Self {
        let id = purchase.id;
        self.state(move |row, _| row.purchase_id(id))
    }
}
