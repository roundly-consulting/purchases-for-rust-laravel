//! The Stripe billing use cases (`Purchases::stripe()`): every write carries an idempotency key
//! (the caller's, else a fresh one), and every subscription Stripe answers with is recorded
//! through the same pipeline as a webhook.

mod cancel_stripe_subscription;
mod change_stripe_subscription;
mod create_stripe_checkout_session;
mod create_stripe_meter;
mod create_stripe_portal_session;
mod create_stripe_setup_session;
mod create_stripe_subscription;
mod find_stripe_default_payment_method;
mod find_stripe_last_payment_failure;
mod find_stripe_meter;
mod list_stripe_invoices;
mod preview_stripe_invoice;
mod record_stripe_subscription;
mod refresh_stripe_subscription;
mod report_stripe_meter_event;
mod resume_stripe_subscription;
mod schedule_stripe_cancellation;
mod set_stripe_default_payment_method;
mod start_stripe_subscription;
mod sync_stripe_customer;

pub use cancel_stripe_subscription::CancelStripeSubscription;
pub use change_stripe_subscription::ChangeStripeSubscription;
pub use create_stripe_checkout_session::CreateStripeCheckoutSession;
pub use create_stripe_meter::CreateStripeMeter;
pub use create_stripe_portal_session::CreateStripePortalSession;
pub use create_stripe_setup_session::CreateStripeSetupSession;
pub use create_stripe_subscription::CreateStripeSubscription;
pub use find_stripe_default_payment_method::FindStripeDefaultPaymentMethod;
pub use find_stripe_last_payment_failure::FindStripeLastPaymentFailure;
pub use find_stripe_meter::FindStripeMeter;
pub use list_stripe_invoices::ListStripeInvoices;
pub use preview_stripe_invoice::PreviewStripeInvoice;
pub(crate) use record_stripe_subscription::RecordStripeSubscription;
pub use refresh_stripe_subscription::RefreshStripeSubscription;
pub use report_stripe_meter_event::ReportStripeMeterEvent;
pub use resume_stripe_subscription::ResumeStripeSubscription;
pub use schedule_stripe_cancellation::ScheduleStripeCancellation;
pub(crate) use set_stripe_default_payment_method::SetStripeDefaultPaymentMethod;
pub use start_stripe_subscription::StartStripeSubscription;
pub use sync_stripe_customer::SyncStripeCustomer;

use serde_json::{Map, Value};

/// A JSON object as a request body.
pub(crate) fn params(map: Map<String, Value>) -> Value {
    Value::Object(map)
}

/// A non-empty string.
pub(crate) fn filled(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}
