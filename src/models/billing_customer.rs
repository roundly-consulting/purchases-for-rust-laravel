//! The `billing_customers` row and its factory.

use laravel::db::{Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// An owner's provider customer (`billing_customers`): one per owner and provider, and one owner
/// per customer. A link the host soft-deleted is not used; linking the owner again restores it.
#[model(table = "billing_customers")]
pub struct BillingCustomer {
    /// The key.
    pub id: i64,
    /// The owner's morph type.
    pub owner_type: String,
    /// The owner's key.
    pub owner_id: i64,
    /// The provider (`stripe`).
    pub provider: String,
    /// The provider's customer id (a Stripe `cus_…`).
    pub provider_id: String,
    /// When it was made.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

impl BillingCustomer {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("billing_customers.deleted_at").is_null()
    }

    /// The owner, as a `{type, id}` reference.
    #[must_use]
    pub fn owner(&self) -> ModelRef {
        ModelRef {
            kind: self.owner_type.clone(),
            id: RefKey::Int(self.owner_id),
        }
    }
}

/// Builds links like the PHP factory: an `owner` of no model in particular, a Stripe `cus_…`.
#[factory(BillingCustomer)]
pub struct BillingCustomerFactory;

impl BillingCustomerFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<BillingCustomer> {
        create!(BillingCustomer {
            owner_type: "owner",
            owner_id: fake.number(1_i64..=i64::MAX),
            provider: "stripe",
            provider_id: format!("cus_{}", fake.alphanumeric(14)),
        })
    }

    /// Owned by `owner` (an integer key; any other key keeps the random owner).
    #[must_use]
    pub fn owned_by(self, owner: &ModelRef) -> Self {
        let kind = owner.kind.clone();
        match owner.id {
            RefKey::Int(id) => self.state(move |row, _| row.owner_type(kind.clone()).owner_id(id)),
            RefKey::String(_) => self,
        }
    }
}
