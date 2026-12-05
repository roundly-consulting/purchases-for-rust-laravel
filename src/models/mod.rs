//! The package's tables, each model with its factory below it.

mod billing_customer;
mod purchase;
mod purchase_item;
mod purchase_notification;
mod purchase_refund;
mod subscription;
mod subscription_item;

pub use billing_customer::{BillingCustomer, BillingCustomerFactory};
pub use purchase::{Purchase, PurchaseFactory};
pub use purchase_item::{PurchaseItem, PurchaseItemFactory};
pub use purchase_notification::{PurchaseNotification, PurchaseNotificationFactory};
pub use purchase_refund::{PurchaseRefund, PurchaseRefundFactory};
pub use subscription::{Subscription, SubscriptionFactory};
pub use subscription_item::{SubscriptionItem, SubscriptionItemFactory};

use laravel::numeric::Decimal;
use money_for_rust_laravel::{Money, MoneyColumns};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::{PurchasesError, Result};

/// An owner's integer key: the owner columns hold `bigint` keys.
pub(crate) fn owner_key(owner: &ModelRef) -> Result<i64> {
    match &owner.id {
        RefKey::Int(id) => Ok(*id),
        RefKey::String(_) => Err(PurchasesError::UnsupportedKey(owner.clone())),
    }
}

/// The owner of a row's `owner_type` / `owner_id` columns.
pub(crate) fn owner_ref(kind: Option<&String>, id: Option<i64>) -> Option<ModelRef> {
    match (kind, id) {
        (Some(kind), Some(id)) => Some(ModelRef {
            kind: kind.clone(),
            id: RefKey::Int(id),
        }),
        _ => None,
    }
}

/// A money column pair, read.
pub(crate) fn read_money(key: &str, amount: Option<&Decimal>, currency: Option<&String>) -> Result<Option<Money>> {
    Ok(MoneyColumns::read(key, amount, currency.map(String::as_str))?)
}

/// A money value as its column pair.
pub(crate) fn write_money(key: &str, money: Option<&Money>) -> Result<(Option<Decimal>, Option<String>)> {
    match money {
        Some(money) => {
            let (amount, currency) = MoneyColumns::write(key, money)?;
            Ok((Some(amount), Some(currency)))
        }
        None => Ok((None, None)),
    }
}

/// The factories' price: 0.99–999.99 USD minor units.
pub(crate) fn factory_price(minor: i64) -> Decimal {
    Decimal::from(minor)
}
