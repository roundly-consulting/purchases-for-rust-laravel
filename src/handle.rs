//! The `purchases()` helper: the bound [`PurchasesApi`].

use laravel::container::Inject;

use crate::contract::PurchasesApi;
use crate::error::Result;

/// The bound [`PurchasesApi`]: the manager, or the fake a test swapped in.
///
/// # Errors
///
/// [`PurchasesServiceProvider`](crate::PurchasesServiceProvider) isn't registered.
pub async fn purchases() -> Result<Inject<dyn PurchasesApi>> {
    Ok(laravel::resolve::<dyn PurchasesApi>().await?)
}
