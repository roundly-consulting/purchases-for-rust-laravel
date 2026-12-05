//! Creates or updates the owner's Stripe customer (the PHP `SyncStripeCustomerAction`).

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use super::params;
use crate::billing::{customers, derive_key, exists, idempotency_key};
use crate::data::{CustomerData, TaxIdData};
use crate::error::{PurchasesError, Result};
use crate::providers::stripe::api::BillingApi;
use crate::providers::stripe::objects::{Customer, TaxId};

/// The first sync creates the customer (with its tax ids) and links it to the owner; a later
/// one updates it and, when tax ids are given, makes Stripe's set exactly that list. Each tax id
/// call carries a key derived from the sync's, so retrying the sync replays every step.
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncStripeCustomer;

impl SyncStripeCustomer {
    /// Syncs the owner's customer.
    ///
    /// # Errors
    ///
    /// An unsaved owner, invalid data, a bad idempotency key, or Stripe refused.
    pub async fn execute(
        &self,
        owner: &ModelRef,
        data: &CustomerData,
        idempotency_key: Option<&str>,
    ) -> Result<Customer> {
        if !exists(owner) {
            return Err(PurchasesError::unsaved_owner(owner));
        }
        let mut body = data.to_params()?;
        let key = self::idempotency_key(idempotency_key)?;
        let store = customers().await;
        body.insert("expand".to_owned(), json!(["tax_ids"]));
        let Some(existing) = store.customer_id(owner, "stripe").await? else {
            if let Some(tax_ids) = data.tax_ids.as_ref().filter(|tax_ids| !tax_ids.is_empty()) {
                let tax_id_data: Vec<Value> = tax_ids
                    .iter()
                    .map(|tax_id| json!({"type": tax_id.kind, "value": tax_id.value}))
                    .collect();
                body.insert("tax_id_data".to_owned(), Value::Array(tax_id_data));
            }
            let customer = Customer::from_raw(BillingApi::post("/customers", params(body), Some(&key)).await?.body);
            store.remember(owner, "stripe", &customer.id).await?;
            return Ok(customer);
        };
        let customer = Customer::from_raw(
            BillingApi::post(&BillingApi::path(&["customers", &existing])?, params(body), Some(&key))
                .await?
                .body,
        );
        match &data.tax_ids {
            None => Ok(customer),
            Some(wanted) => reconcile(customer, wanted, &key).await,
        }
    }
}

async fn reconcile(mut customer: Customer, wanted: &[TaxIdData], key: &str) -> Result<Customer> {
    let mut kept: Vec<TaxId> = Vec::new();
    for held in &customer.tax_ids {
        if wanted.iter().any(|tax_id| tax_id.matches(&held.kind, &held.value)) {
            kept.push(held.clone());
            continue;
        }
        BillingApi::delete(
            &BillingApi::path(&["customers", &customer.id, "tax_ids", &held.id])?,
            Value::Null,
            &derive_key(key, &format!("tax_id.delete.{}", held.id))?,
        )
        .await?;
    }
    for (index, tax_id) in wanted.iter().enumerate() {
        if kept.iter().any(|held| tax_id.matches(&held.kind, &held.value)) {
            continue;
        }
        let created = BillingApi::post(
            &BillingApi::path(&["customers", &customer.id, "tax_ids"])?,
            json!({"type": tax_id.kind, "value": tax_id.value}),
            Some(&derive_key(key, &format!("tax_id.{index}"))?),
        )
        .await?;
        if let Some(created) = TaxId::try_from_raw(&created.body) {
            kept.push(created);
        }
    }
    customer.tax_ids = kept;
    Ok(customer)
}
