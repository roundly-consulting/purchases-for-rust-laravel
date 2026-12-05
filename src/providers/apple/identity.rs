//! Whose App Store data is accepted (the PHP `AppIdentity`): only the configured app, in the
//! configured environment, and in production only under the configured app Apple id. Receipts
//! are bound to the app and environment too.

use serde_json::{Map, Value};

use super::enums::Environment;
use super::objects::{ReceiptResponse, ServerNotification, TransactionInfo};
use crate::config::{PurchasesConfig, filled};
use crate::error::{PurchasesError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppIdentity {
    bundle_id: String,
    environment: Environment,
    app_apple_id: Option<String>,
}

impl AppIdentity {
    pub(crate) fn from_config() -> Result<Self> {
        let config = PurchasesConfig::current();
        let bundle_id = filled(config.apple_bundle_id.as_deref()).ok_or_else(|| {
            PurchasesError::verification(
                "Apple bundle id is not configured: set purchases.settings.apple.bundle_id (PURCHASES_APPLE_BUNDLE_ID). App Store data is only accepted for your own app.",
            )
        })?;
        Ok(Self {
            bundle_id: bundle_id.to_owned(),
            environment: if config.apple_sandbox {
                Environment::Sandbox
            } else {
                Environment::Production
            },
            app_apple_id: filled(config.apple_app_apple_id.as_deref()).map(str::to_owned),
        })
    }

    pub(crate) fn assert_notification(&self, payload: &ServerNotification) -> Result<()> {
        if self.environment == Environment::Production && self.app_apple_id.is_none() {
            return Err(PurchasesError::verification(
                "Apple app id is not configured: set purchases.settings.apple.app_apple_id (PURCHASES_APPLE_APP_APPLE_ID). Production notifications are bound to it.",
            ));
        }
        if let Some(metadata) = &payload.app_metadata {
            self.assert_app(
                metadata.bundle_id.as_deref(),
                metadata.environment.map(Environment::as_str),
                metadata.app_apple_id.as_deref(),
            )?;
        } else {
            let (block, environment): (&Map<String, Value>, Option<String>) = if let Some(summary) = &payload.summary {
                (summary, string(summary.get("environment")))
            } else if let Some(app_data) = &payload.app_data {
                (app_data, string(app_data.get("environment")))
            } else if let Some(token) = &payload.external_purchase_token {
                (token, Some(self.environment.as_str().to_owned()))
            } else {
                return Err(PurchasesError::verification("Apple notification names no app."));
            };
            self.assert_app(
                string(block.get("bundleId")).as_deref(),
                environment.as_deref(),
                string(block.get("appAppleId")).as_deref(),
            )?;
        }
        if let Some(transaction) = &payload.transaction_info {
            self.assert_transaction(transaction)?;
        }
        if let Some(renewal) = &payload.renewal_info
            && renewal.environment != Some(self.environment)
        {
            return Err(PurchasesError::verification(
                "Apple renewal info is for another environment.",
            ));
        }
        Ok(())
    }

    pub(crate) fn assert_transaction(&self, transaction: &TransactionInfo) -> Result<()> {
        if transaction.bundle_id.as_deref() != Some(self.bundle_id.as_str()) {
            return Err(PurchasesError::verification("Apple transaction is for another app."));
        }
        if transaction.environment != Some(self.environment) {
            return Err(PurchasesError::verification(
                "Apple transaction is for another environment.",
            ));
        }
        Ok(())
    }

    /// Refuses a verifyReceipt answer for another app or environment (the PHP
    /// `assertReceipt()`): Apple validates every app's receipts, so a status 0 proves nothing
    /// about whose app bought it. A Sandbox receipt passes a production host only when it opted
    /// in to them.
    pub(crate) fn assert_receipt(&self, response: &ReceiptResponse, accept_sandbox: bool) -> Result<()> {
        let bundle_id = response
            .receipt
            .as_ref()
            .and_then(|receipt| receipt.bundle_id.as_deref());
        if bundle_id != Some(self.bundle_id.as_str()) {
            return Err(PurchasesError::verification("Apple receipt is for another app."));
        }
        let environment = response.environment;
        if environment != Some(self.environment) && !(accept_sandbox && environment == Some(Environment::Sandbox)) {
            return Err(PurchasesError::verification(
                "Apple receipt is for another environment.",
            ));
        }
        Ok(())
    }

    fn assert_app(&self, bundle_id: Option<&str>, environment: Option<&str>, app_apple_id: Option<&str>) -> Result<()> {
        if bundle_id != Some(self.bundle_id.as_str()) {
            return Err(PurchasesError::verification("Apple notification is for another app."));
        }
        if environment != Some(self.environment.as_str()) {
            return Err(PurchasesError::verification(
                "Apple notification is for another environment.",
            ));
        }
        if self.environment == Environment::Production && app_apple_id != self.app_apple_id.as_deref() {
            return Err(PurchasesError::verification(
                "Apple notification is for another app id.",
            ));
        }
        Ok(())
    }
}

/// An integer, or a non-empty string, as text.
fn string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => Some(number.to_string()),
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}
