//! The `subscription_items` row and its factory.

use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;

use crate::error::Result;
use crate::models::{Subscription, factory_price, read_money};

/// An item (a price) a subscription bills (`subscription_items`).
#[model(table = "subscription_items")]
pub struct SubscriptionItem {
    /// The key.
    pub id: i64,
    /// The subscription.
    pub subscription_id: i64,
    /// The provider's id of the item (a Stripe `si_…`).
    pub provider_id: Option<String>,
    /// The item's name.
    pub name: String,
    /// The price, in minor units of `price_currency`.
    pub price: Option<Decimal>,
    /// The price's currency.
    pub price_currency: Option<String>,
    /// When it was made.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The provider's price the item bills (a Stripe `price_…`).
    pub price_id: Option<String>,
    /// Seats, licences, units; `None` for a metered item.
    pub quantity: Option<i64>,

    /// The subscription.
    #[belongs_to]
    pub subscription: BelongsTo<Subscription>,
}

impl SubscriptionItem {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("subscription_items.deleted_at").is_null()
    }

    /// The price, as money.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn price_money(&self) -> Result<Option<Money>> {
        read_money("price", self.price.as_ref(), self.price_currency.as_ref())
    }

    /// Whether it is a metered (usage-based) item: it has no quantity.
    #[must_use]
    pub fn is_metered(&self) -> bool {
        self.quantity.is_none()
    }
}

/// Builds items like the PHP factory: a fresh subscription, 0.99–999.99 USD.
#[factory(SubscriptionItem)]
pub struct SubscriptionItemFactory;

impl SubscriptionItemFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<SubscriptionItem> {
        create!(SubscriptionItem {
            subscription: Subscription::factory(),
            provider_id: Some(fake.uuid().to_string()),
            name: fake.words(2),
            price: Some(factory_price(fake.number(99_i64..=99_999))),
            price_currency: Some("USD".to_owned()),
            price_id: None::<String>,
            quantity: None::<i64>,
        })
    }

    /// Of `subscription`.
    #[must_use]
    pub fn for_subscription(self, subscription: &Subscription) -> Self {
        let id = subscription.id;
        self.state(move |row, _| row.subscription_id(id))
    }
}
