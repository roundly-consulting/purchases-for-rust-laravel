//! Outside a running application the helper returns an error, never a panic.

use package_toolkit_for_rust_laravel::app::NoApplication;
use purchases_for_rust_laravel::{PurchasesError, purchases};

#[tokio::test]
async fn the_helper_errors_outside_an_application() {
    match purchases().await {
        Err(PurchasesError::Framework(error)) => assert!(error.downcast_ref::<NoApplication>().is_some()),
        Err(other) => panic!("expected NoApplication, got {other:?}"),
        Ok(_) => panic!("resolved outside an application"),
    }
}
