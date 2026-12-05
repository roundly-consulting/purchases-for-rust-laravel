//! The host-model trait: `impl HasPurchases for User {}` gives the model the PHP trait's methods.
//! They go through [`purchases()`](crate::purchases), so a fake sees them.

use laravel::db::Builder;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::Result;
use crate::handle::purchases;
use crate::models::{Purchase, Subscription};

/// An owner of purchases and subscriptions (typically the host's user), the PHP `HasPurchases`.
pub trait HasPurchases: Model<Key: Into<RefKey>> {
    /// This owner's purchases.
    ///
    /// # Errors
    ///
    /// [`PurchasesError::UnsupportedKey`](crate::PurchasesError::UnsupportedKey) for a
    /// non-integer key.
    fn purchases(&self) -> Result<Builder<Purchase>> {
        Purchase::of(&ModelRef::of(self))
    }

    /// This owner's subscriptions.
    ///
    /// # Errors
    ///
    /// As [`purchases`](Self::purchases).
    fn subscriptions(&self) -> Result<Builder<Subscription>> {
        Subscription::of(&ModelRef::of(self))
    }

    /// This owner's newest active subscription, by name when given.
    fn active_subscription(&self, name: Option<&str>) -> impl Future<Output = Result<Option<Subscription>>> + Send {
        let owner = ModelRef::of(self);
        let name = name.map(str::to_owned);
        async move {
            purchases()
                .await?
                .for_owner(owner)
                .active_subscription(name.as_deref())
                .await
        }
    }

    /// Whether this owner has an active subscription named `name`.
    fn subscribed_to(&self, name: &str) -> impl Future<Output = Result<bool>> + Send {
        let owner = ModelRef::of(self);
        let name = name.to_owned();
        async move { purchases().await?.for_owner(owner).subscribed_to(&name).await }
    }
}
