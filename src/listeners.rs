//! The package's own listener: lets a swapped-in fake see every `SubscriptionStarted`.

use laravel::event::{Event, listener};

use crate::contract::PurchasesApi;
use crate::events::SubscriptionStarted;

/// Hands each `SubscriptionStarted` to the bound API (the fake records it; the manager ignores
/// it).
#[listener]
pub async fn observe_subscription_started(event: Event<SubscriptionStarted>) -> laravel::Result<()> {
    if let Ok(api) = laravel::resolve::<dyn PurchasesApi>().await {
        api.observe_started(&event);
    }
    Ok(())
}
