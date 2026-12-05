//! The webhook route: `POST {prefix}/webhooks/{provider}` (the PHP `WebhookController`).

use laravel::http::{Request, StatusCode};
use laravel::routing::Params;

use crate::error::PurchasesError;
use crate::handle::purchases;
use crate::providers::ProviderRequest;

/// Verifies and records a store notification: `204` once recorded, `404` for an unknown
/// provider, `400` for one that fails verification, `409` while the same event is still being
/// processed (the store retries).
///
/// # Errors
///
/// A recording failure (the store retries a `5xx`).
pub async fn webhook(Params(provider): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let api = purchases().await?;
    if !api.has(&provider).await {
        return Ok(StatusCode::NOT_FOUND);
    }
    match api.handle(&provider, &ProviderRequest::from_http(&request)).await {
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(PurchasesError::Verification(_) | PurchasesError::UnknownProvider(_)) => Ok(StatusCode::BAD_REQUEST),
        Err(PurchasesError::EventInProgress { .. }) => Ok(StatusCode::CONFLICT),
        Err(error) => Err(crate::error::framework(error)),
    }
}
