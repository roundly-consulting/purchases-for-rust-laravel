//! The use cases: one struct each, with one `execute`. The manager runs them; call them
//! directly to skip the container.

mod claim_provider_event;
mod handle_provider_result;
mod record_provider_notification;
pub(crate) mod record_provider_result;
mod record_purchase;
mod record_refund;
mod record_subscription;
mod replay_provider_notification;
pub mod stripe;
mod sync_provider_result;

pub use handle_provider_result::HandleProviderResult;
pub use replay_provider_notification::ReplayProviderNotification;
pub use sync_provider_result::SyncProviderResult;

pub(crate) use claim_provider_event::ClaimProviderEvent;
pub(crate) use record_provider_notification::RecordProviderNotification;
pub(crate) use record_provider_result::RecordProviderResult;
pub(crate) use record_purchase::RecordPurchaseRow;
pub(crate) use record_refund::RecordRefundRow;
pub(crate) use record_subscription::RecordSubscriptionRow;

use crate::error::{PurchasesError, Result};

/// Runs `work` in a transaction (a savepoint inside the host's), three attempts on a deadlock or
/// a busy SQLite database.
pub(crate) async fn transaction<T, F>(work: F) -> Result<T>
where
    F: AsyncFnOnce() -> Result<T> + Clone,
{
    laravel::db::transaction_with_attempts(3, async move |_tx| work().await.map_err(crate::error::framework))
        .await
        .map_err(PurchasesError::lift)
}

/// The PHP `createOrFirst()`: the insert runs in a savepoint, so a racing insert of the same
/// keys (the unique index is the arbiter) leaves the transaction usable on PostgreSQL; the
/// winner's row is then read, locked.
pub(crate) async fn create_or_first<M, I, F, Fut>(insert: I, find: F) -> Result<(M, bool)>
where
    I: AsyncFnOnce() -> laravel::Result<M>,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<Option<M>>>,
{
    let created = laravel::db::transaction(async move |_| insert().await).await;
    match created {
        Ok(model) => Ok((model, true)),
        Err(error) if laravel::db::is_unique_violation(&error) => match find().await? {
            Some(model) => Ok((model, false)),
            None => Err(PurchasesError::lift(error)),
        },
        Err(error) => Err(PurchasesError::lift(error)),
    }
}
