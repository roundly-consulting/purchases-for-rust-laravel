//! An owner's purchases and subscriptions (the PHP `OwnerPurchases`, `Purchases::for($owner)`).

use laravel::db::Builder;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::Result;
use crate::models::{Purchase, Subscription};

/// The purchases and subscriptions recorded for one owner.
#[derive(Debug, Clone)]
pub struct OwnerPurchases {
    owner: ModelRef,
}

impl OwnerPurchases {
    /// The handle for `owner`.
    #[must_use]
    pub fn new(owner: ModelRef) -> Self {
        Self { owner }
    }

    /// The owner.
    #[must_use]
    pub fn owner(&self) -> &ModelRef {
        &self.owner
    }

    /// The owner's purchases, as a query to refine.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::UnsupportedKey`](crate::PurchasesError::UnsupportedKey) for a
    /// non-integer key.
    pub fn purchases(&self) -> Result<Builder<Purchase>> {
        Purchase::of(&self.owner)
    }

    /// The owner's subscriptions, as a query to refine.
    ///
    /// # Errors
    ///
    /// As [`purchases`](Self::purchases).
    pub fn subscriptions(&self) -> Result<Builder<Subscription>> {
        Subscription::of(&self.owner)
    }

    /// The owner's newest active subscription, by name when given.
    ///
    /// # Errors
    ///
    /// As [`purchases`](Self::purchases), or a database error.
    pub async fn active_subscription(&self, name: Option<&str>) -> Result<Option<Subscription>> {
        let mut query = self.subscriptions()?.filter(Subscription::active(crate::time::now()));
        if let Some(name) = name {
            query = query.filter(Subscription::name.eq(name.to_owned()));
        }
        Ok(query.order_by(Subscription::id.desc()).first().await?)
    }

    /// Whether the owner holds a subscription that is not over.
    ///
    /// # Errors
    ///
    /// As [`active_subscription`](Self::active_subscription).
    pub async fn has_ongoing_subscription(&self) -> Result<bool> {
        Ok(self.subscriptions()?.filter(Subscription::ongoing()).exists().await?)
    }

    /// Whether the owner has an active subscription named `name`.
    ///
    /// # Errors
    ///
    /// As [`active_subscription`](Self::active_subscription).
    pub async fn subscribed_to(&self, name: &str) -> Result<bool> {
        Ok(self.active_subscription(Some(name)).await?.is_some())
    }
}
