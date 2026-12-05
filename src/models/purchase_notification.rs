//! The `purchase_notifications` row (the audit log) and its factory.

use laravel::db::{Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::enums::NotificationOrigin;

/// One audited notification (`purchase_notifications`): a replayable snapshot of a verified
/// result.
#[model(table = "purchase_notifications")]
pub struct PurchaseNotification {
    /// The key.
    pub id: i64,
    /// The provider.
    pub provider: String,
    /// The result type (`purchase`, `subscription`, …).
    #[column("type")]
    pub kind: Option<String>,
    /// Whether the package verified it (a host's `sync()` did not).
    #[default]
    pub signature_verified: bool,
    /// The snapshot.
    pub payload: Value,
    /// When it was recorded.
    pub processed_at: Option<Timestamp>,
    /// When it was made.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The provider's event id, written when deduplication is on.
    pub event_id: Option<String>,
    /// When a delivery last took the event on.
    pub claimed_at: Option<Timestamp>,
}

impl PurchaseNotification {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("purchase_notifications.deleted_at").is_null()
    }

    /// Of `provider` (`scopeForProvider`).
    #[must_use]
    pub fn for_provider(provider: &str) -> Condition {
        Self::provider.eq(provider.to_owned())
    }

    /// Not yet recorded (`scopePending`).
    #[must_use]
    pub fn pending() -> Condition {
        Self::processed_at.is_null()
    }

    /// Where it came from: the snapshot's `origin`, a store notification when it names none.
    #[must_use]
    pub fn origin(&self) -> NotificationOrigin {
        self.payload
            .get("origin")
            .and_then(Value::as_str)
            .and_then(NotificationOrigin::parse)
            .unwrap_or_default()
    }

    /// The provider's event id: the column, else the snapshot's.
    #[must_use]
    pub fn resolved_event_id(&self) -> Option<String> {
        self.event_id
            .clone()
            .or_else(|| self.payload.get("event_id").and_then(Value::as_str).map(str::to_owned))
            .filter(|id| !id.is_empty())
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

/// Builds notifications like the PHP factory: a verified Stripe `payment_intent.succeeded`.
#[factory(PurchaseNotification)]
pub struct PurchaseNotificationFactory;

impl PurchaseNotificationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<PurchaseNotification> {
        create!(PurchaseNotification {
            provider: "stripe",
            kind: Some("payment_intent.succeeded".to_owned()),
            signature_verified: true,
            payload: json!({ "id": fake.uuid().to_string() }),
            processed_at: None::<Timestamp>,
            event_id: None::<String>,
            claimed_at: None::<Timestamp>,
        })
    }
}
