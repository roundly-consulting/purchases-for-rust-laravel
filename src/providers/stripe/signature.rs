//! Stripe webhook signatures (the PHP `WebhookSignature`): HMAC-SHA256 over
//! `{timestamp}.{payload}`, compared in constant time, within a replay tolerance.

use crypto_for_rust_laravel::hash::{HashAlgorithm, Hmac, constant_time_equals};

use crate::error::{PurchasesError, Result};

/// Verifies a raw webhook body against its `Stripe-Signature` header at `now` (epoch seconds),
/// with the PHP twin's exact verdicts: a malformed header, a mismatch, or a timestamp more than
/// `tolerance` seconds from `now` (checked only when `tolerance > 0`) is refused.
///
/// # Errors
///
/// [`PurchasesError::Verification`] with the PHP message.
pub fn verify(payload: &[u8], header: &str, secret: &str, tolerance: i64, now: i64) -> Result<()> {
    let mut timestamp: Option<&str> = None;
    let mut signatures: Vec<&str> = Vec::new();
    for part in header.split(',') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        match key {
            "t" => timestamp = Some(value),
            "v1" => signatures.push(value),
            _ => {}
        }
    }
    let timestamp = match timestamp {
        Some(timestamp) if !timestamp.is_empty() && timestamp.bytes().all(|byte| byte.is_ascii_digit()) => timestamp,
        _ => return Err(PurchasesError::verification("Malformed Stripe-Signature header.")),
    };
    if signatures.is_empty() {
        return Err(PurchasesError::verification("Malformed Stripe-Signature header."));
    }
    let mut message = Vec::with_capacity(timestamp.len() + 1 + payload.len());
    message.extend_from_slice(timestamp.as_bytes());
    message.push(b'.');
    message.extend_from_slice(payload);
    let expected = Hmac::new(HashAlgorithm::Sha256)
        .sign_hex(&message, secret)
        .map_err(|_| PurchasesError::verification("Stripe webhook signature mismatch."))?;
    // Every candidate is compared, in constant time each, before the verdict.
    let matched = signatures.iter().fold(false, |matched, signature| {
        constant_time_equals(&expected, signature) | matched
    });
    if !matched {
        return Err(PurchasesError::verification("Stripe webhook signature mismatch."));
    }
    // PHP's `(int)` of a digit string saturates at PHP_INT_MAX.
    let signed_at = i128::from(timestamp.parse::<i64>().unwrap_or(i64::MAX));
    if tolerance > 0 && (i128::from(now) - signed_at).abs() > i128::from(tolerance) {
        return Err(PurchasesError::verification(
            "Stripe webhook timestamp is outside the tolerance zone.",
        ));
    }
    Ok(())
}
