//! Apple's signed payloads (the PHP `JwsManager` + `JwsVerifier`): ES256 compact JWS whose `x5c`
//! chain must end in Apple's pinned intermediate and root, be linked, be within its validity
//! (with the configured clock skew), and carry Apple's policy markers.

use std::time::Duration;

use crypto_for_rust_laravel::codec::base64url;
use crypto_for_rust_laravel::hash::HashAlgorithm;
use crypto_for_rust_laravel::jose::Jws;
use crypto_for_rust_laravel::signature::keys::PublicKey;
use crypto_for_rust_laravel::signature::{Algorithm, Es};
use crypto_for_rust_laravel::x509::{Certificate, Chain};
use serde_json::{Map, Value};

use crate::config::PurchasesConfig;
use crate::error::{PurchasesError, Result};
use crate::time;

/// The SHA-1 fingerprints of Apple's WWDR intermediate (G6) and Apple Root CA - G3.
pub const APPLE_CERTIFICATE_FINGERPRINTS: [&str; 2] = [
    "0be38bfe21fd434d8cc51cbe0e2bc7758ddbf97b",
    "b52cb02fd567e0359fe8fa4d4c41037970fe01b0",
];
const CHAIN_LENGTH: usize = 3;
const LEAF_OID: &str = "1.2.840.113635.100.6.11.1";
const INTERMEDIATE_OID: &str = "1.2.840.113635.100.6.2.1";
const SUPPORTED_ALGORITHM: &str = "ES256";
/// The longest signed payload decoded (the PHP `JwsManager::MAX_ENCODED_BYTES`). A real
/// notification is about 25 KiB (three certificates in each header, the signed transaction and
/// renewal info nested inside), past crypto's 8 KiB bearer-token default, so the bound is this
/// provider's own.
pub(crate) const MAX_ENCODED_BYTES: usize = 65_536;

/// A parsed (not yet verified) compact JWS.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DecodedToken {
    pub header: Map<String, Value>,
    pub claims: Map<String, Value>,
    pub compact: String,
}

impl DecodedToken {
    fn certificate_chain(&self) -> Vec<String> {
        match self.header.get("x5c") {
            Some(Value::Array(list)) => list.iter().map(php_strval).collect(),
            Some(Value::Object(map)) => map.values().map(php_strval).collect(),
            _ => Vec::new(),
        }
    }
}

fn php_strval(value: &Value) -> String {
    crate::result::php_string(value).unwrap_or_default()
}

/// Parses a compact JWS: three segments, a JSON-object header and payload, `alg` ES256.
pub(crate) fn parse(payload: &str) -> Result<DecodedToken> {
    if payload.len() > MAX_ENCODED_BYTES {
        return Err(PurchasesError::verification(format!(
            "Malformed JWS payload; it exceeds {MAX_ENCODED_BYTES} bytes."
        )));
    }
    let segments: Vec<&str> = payload.split('.').collect();
    let [header, claims, _] = segments.as_slice() else {
        return Err(PurchasesError::verification(
            "Malformed JWS payload; expected three segments.",
        ));
    };
    let header = decode_segment(header, "header")?;
    let claims = decode_segment(claims, "payload")?;
    if header.get("alg").and_then(Value::as_str) != Some(SUPPORTED_ALGORITHM) {
        return Err(PurchasesError::verification(
            "Unsupported JWS algorithm; only ES256 is supported.",
        ));
    }
    Ok(DecodedToken {
        header,
        claims,
        compact: payload.to_owned(),
    })
}

fn decode_segment(segment: &str, label: &str) -> Result<Map<String, Value>> {
    let json = base64url::decode(segment).map_err(|_| PurchasesError::verification("Invalid base64url segment."))?;
    // PHP's `is_array(json_decode(...))`: a JSON list is an array too, read here as an object
    // keyed by position.
    match serde_json::from_slice::<Value>(&json) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(Value::Array(list)) => Ok(list
            .into_iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect()),
        _ => Err(PurchasesError::verification(format!(
            "Malformed JWS {label}; expected a JSON object."
        ))),
    }
}

/// Verifies Apple-signed JWS. The pinned fingerprints can be replaced (the PHP twin's
/// `fingerprints()` seam), for a test chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppleJwsVerifier {
    fingerprints: Vec<String>,
}

impl Default for AppleJwsVerifier {
    fn default() -> Self {
        Self {
            fingerprints: APPLE_CERTIFICATE_FINGERPRINTS
                .iter()
                .map(|print| (*print).to_owned())
                .collect(),
        }
    }
}

impl AppleJwsVerifier {
    /// A verifier pinned to `fingerprints` (lower-case SHA-1 hex of the intermediate, then the
    /// root) instead of Apple's.
    #[must_use]
    pub fn with_fingerprints<S: Into<String>>(fingerprints: impl IntoIterator<Item = S>) -> Self {
        Self {
            fingerprints: fingerprints.into_iter().map(Into::into).collect(),
        }
    }

    /// Parses and verifies a signed payload.
    pub(crate) fn verify_compact(&self, payload: &str) -> Result<DecodedToken> {
        let token = parse(payload)?;
        if !self.verify(&token)? {
            return Err(PurchasesError::verification("Payload verification failed."));
        }
        Ok(token)
    }

    /// Whether the token is Apple's; a certificate outside its validity is an error of its own.
    fn verify(&self, token: &DecodedToken) -> Result<bool> {
        let x5c = token.certificate_chain();
        if x5c.len() != CHAIN_LENGTH {
            return Ok(false);
        }
        let chain = Chain::from_x5c(&x5c)
            .map_err(|_| PurchasesError::verification("Unable to read certificate from JWS header."))?;
        if chain.fingerprints(HashAlgorithm::Sha1).get(1..) != Some(self.fingerprints.as_slice()) {
            return Ok(false);
        }
        if !chain.is_linked() {
            return Ok(false);
        }
        assert_within_validity(&chain)?;
        let markers = chain.leaf().extension(LEAF_OID).is_some()
            && chain
                .get(1)
                .is_ok_and(|intermediate| intermediate.extension(INTERMEDIATE_OID).is_some());
        if !markers {
            return Ok(false);
        }
        Ok(verify_signature(token, chain.leaf()))
    }
}

fn assert_within_validity(chain: &Chain) -> Result<()> {
    let leeway = Duration::from_secs(PurchasesConfig::current().apple_clock_skew()?.unsigned_abs());
    let now = Some(time::now());
    for certificate in chain {
        let name = certificate.common_name().unwrap_or("unknown");
        if certificate.is_expired_at(now, leeway) {
            return Err(PurchasesError::verification(format!(
                "Apple certificate [{name}] expired at {}; the notification's certificate chain is outside its validity period.",
                time::iso(certificate.not_after())
            )));
        }
        if certificate.is_not_yet_valid_at(now, leeway) {
            return Err(PurchasesError::verification(format!(
                "Apple certificate [{name}] is not valid before {}; the notification's certificate chain is outside its validity period.",
                time::iso(certificate.not_before())
            )));
        }
    }
    Ok(())
}

// Through crypto's verifier, with this provider's cap instead of its 8 KiB bearer-token default:
// it pins ES256, refuses `crit` and checks the signature over the token's own segments.
fn verify_signature(token: &DecodedToken, certificate: &Certificate) -> bool {
    let Ok(PublicKey::Ec(key)) = certificate.public_key() else {
        return false;
    };
    Jws.verify_with_max_bytes(&token.compact, &Es::new(key), Algorithm::ES256, MAX_ENCODED_BYTES)
        .is_ok()
}
