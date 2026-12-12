//! In-app purchases and subscriptions for Laravel Rust, the twin of `purchases-for-laravel`.
//!
//! One API for Apple App Store, Google Play and Stripe: every store's webhooks are verified
//! natively, then recorded as [`Purchase`], [`Subscription`] and [`PurchaseRefund`] rows (with an
//! audit log of replayable snapshots), lifecycle [`events`] fire, and Stripe bills outbound
//! through [`PurchasesApi::stripe`].
//!
//! ```no_run
//! use purchases_for_rust_laravel::{ProviderRequest, purchases};
//!
//! async fn stripe_webhook(request: &laravel::http::Request) -> laravel::Result<()> {
//!     let recorded = purchases().await?.handle("stripe", &ProviderRequest::from_http(request)).await?;
//!     if let Some(purchase) = recorded.purchase() {
//!         println!("recorded purchase {}", purchase.id);
//!     }
//!     Ok(())
//! }
//! ```

pub mod actions;
mod billing;
mod commands;
mod config;
mod contract;
pub mod data;
mod data_set;
mod enums;
mod error;
pub mod event_order;
pub mod events;
mod fake;
mod handle;
mod http;
pub mod jobs;
mod keys;
mod listeners;
mod manager;
pub mod models;
mod owner;
mod provider;
pub mod providers;
mod result;
pub mod testing;
pub mod time;
mod traits;

pub use billing::{BillingCustomers, DatabaseBillingCustomers, ItemRef, SubscriptionRef};
pub use config::PurchasesConfig;
pub use contract::PurchasesApi;
pub use data::{Recorded, StartedSubscription};
pub use enums::{NotificationOrigin, ResultType, Signal, Status};
pub use error::{PurchasesError, Result, StripeError, StripeErrorKind};
pub use fake::PurchasesFake;
pub use handle::purchases;
pub use http::webhook;
pub use keys::{OwnerKey, owner_key_type, parse_owner_key};
pub use manager::PurchasesManager;
pub use manager::stripe::{
    BillingCall, MeterCustomer, StripeBilling, StripeCheckout, StripeCustomers, StripeInvoices, StripeMeters,
    StripeSubscriptions,
};
pub use models::*;
pub use owner::OwnerPurchases;
/// Re-exported for your own `Provider`, `BillingCustomers` and listeners, so hosts need no
/// separate `async-trait` line.
pub use package_toolkit_for_rust_laravel::async_trait;
/// Re-exported: owners are passed as a [`ModelRef`].
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
pub use provider::PurchasesServiceProvider;
pub use providers::{Provider, ProviderRequest, Providers};
pub use result::{ConnectivityResult, ProviderResult, ResultItem};
pub use traits::HasPurchases;
