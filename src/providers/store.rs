//! The shared rules for calling a store's API (the PHP `StoreApi`): ids as path segments, and
//! which refusals of a client-sent lookup blame the client's input.

use laravel::http::client::{Error as ClientError, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::error::{PurchasesError, Result};

/// PHP's `rawurlencode`: everything but `A-Z a-z 0-9 - _ . ~` is percent-encoded.
const RAWURLENCODE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// Statuses that are about the host's credentials or quota, never the client's input.
pub(crate) const NOT_ABOUT_THE_INPUT: [u16; 3] = [401, 403, 429];

/// `rawurlencode`.
pub(crate) fn rawurlencode(segment: &str) -> String {
    utf8_percent_encode(segment, RAWURLENCODE).to_string()
}

/// The segments, each percent-encoded so it stays one segment, joined by `/`. An empty, `.` or
/// `..` segment is refused with `malformed` before the store is called.
pub(crate) fn segments(malformed: &str, segments: &[&str]) -> Result<String> {
    if segments.iter().any(|segment| matches!(*segment, "" | "." | "..")) {
        return Err(PurchasesError::verification(malformed));
    }
    Ok(segments
        .iter()
        .map(|segment| rawurlencode(segment))
        .collect::<Vec<_>>()
        .join("/"))
}

/// A store call's failure as the package's error. A refused call keeps its status.
pub(crate) fn store_error(error: &ClientError) -> PurchasesError {
    PurchasesError::Store {
        status: error.response().map(|response| response.status().as_u16()),
        message: error.to_string(),
    }
}

/// `StoreApi::lookUp()`: a 4xx answer to a lookup of client-sent input is a verification
/// refusal with `rejected`; 401, 403, 429, a 5xx, an unreachable store, and a 4xx
/// `about_the_host` claims stay store errors.
pub(crate) fn look_up<T>(
    result: std::result::Result<T, ClientError>,
    rejected: &str,
    about_the_host: Option<fn(&Response) -> bool>,
) -> Result<T> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            if let Some(response) = error.response() {
                let status = response.status().as_u16();
                let about_the_input = response.client_error()
                    && !NOT_ABOUT_THE_INPUT.contains(&status)
                    && !about_the_host.is_some_and(|about| about(response));
                if about_the_input {
                    return Err(PurchasesError::verification(rejected));
                }
            }
            Err(store_error(&error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_encodes_like_rawurlencode() {
        assert_eq!(rawurlencode("sub a/b?c"), "sub%20a%2Fb%3Fc");
        assert_eq!(rawurlencode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(segments("bad", &["x", "y z"]).ok(), Some("x/y%20z".to_owned()));
        assert!(segments("bad", &["x", ".."]).is_err());
        assert!(segments("bad", &[""]).is_err());
    }
}
