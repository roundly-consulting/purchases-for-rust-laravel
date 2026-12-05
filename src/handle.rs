//! The `purchases()` helper: the bound [`PurchasesApi`].

use laravel::container::Inject;

use crate::contract::PurchasesApi;
use crate::error::Result;

/// The bound [`PurchasesApi`]: the manager, or the fake a test swapped in.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application, or [`PurchasesServiceProvider`](crate::PurchasesServiceProvider) isn't registered.
pub async fn purchases() -> Result<Inject<dyn PurchasesApi>> {
    Ok(package_toolkit_for_rust_laravel::app::resolve::<dyn PurchasesApi>().await?)
}
