//! Stripe's form encoding (the PHP `BillingApi::encode()` + `http_build_query`): a boolean is
//! `true` / `false`, a null is left out, nested values are `key[sub]`, and a list is
//! `key[0]`. A POST body is RFC 1738 (`+` for a space, as PHP's form encoding); a query string
//! is RFC 3986 (`%20`, as Guzzle builds it).

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Map, Value};

use crate::providers::store::rawurlencode;

/// PHP's `urlencode`: `A-Z a-z 0-9 - _ .` stay, a space becomes `+`, the rest is encoded.
const URLENCODE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.');

fn urlencode(text: &str) -> String {
    text.split(' ')
        .map(|part| utf8_percent_encode(part, URLENCODE).to_string())
        .collect::<Vec<_>>()
        .join("+")
}

/// Which encoding to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// RFC 1738, for a form body.
    Form,
    /// RFC 3986, for a query string.
    Query,
}

/// `http_build_query(BillingApi::encode($params))`.
pub(crate) fn build(params: &Map<String, Value>, encoding: Encoding) -> String {
    let mut pairs = Vec::new();
    for (key, value) in params {
        let key = encode(key, encoding);
        push(&mut pairs, &key, value, encoding);
    }
    pairs.join("&")
}

fn encode(text: &str, encoding: Encoding) -> String {
    match encoding {
        Encoding::Form => urlencode(text),
        Encoding::Query => rawurlencode(text),
    }
}

fn push(pairs: &mut Vec<String>, key: &str, value: &Value, encoding: Encoding) {
    match value {
        Value::Null => {}
        Value::Bool(flag) => pairs.push(format!("{key}={}", if *flag { "true" } else { "false" })),
        Value::Number(number) => pairs.push(format!("{key}={}", encode(&number.to_string(), encoding))),
        Value::String(text) => pairs.push(format!("{key}={}", encode(text, encoding))),
        Value::Array(list) => {
            for (index, item) in list.iter().enumerate() {
                push(pairs, &format!("{key}%5B{index}%5D"), item, encoding);
            }
        }
        Value::Object(map) => {
            for (sub, item) in map {
                push(pairs, &format!("{key}%5B{}%5D", encode(sub, encoding)), item, encoding);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_builds_a_form_body_like_php() {
        let params = json!({
            "name": "Fresh & Co",
            "email": "a+b@fresh.test",
            "skip": null,
            "address": {"line1": "Main St 1", "line2": null},
            "expand": ["tax_ids"],
            "flag": true,
            "empty": [],
            "tilde": "a~b",
        });
        let Value::Object(params) = params else { unreachable!() };
        assert_eq!(
            build(&params, Encoding::Form),
            "name=Fresh+%26+Co&email=a%2Bb%40fresh.test&address%5Bline1%5D=Main+St+1&expand%5B0%5D=tax_ids&flag=true&tilde=a%7Eb"
        );
        assert_eq!(
            build(&params, Encoding::Query),
            "name=Fresh%20%26%20Co&email=a%2Bb%40fresh.test&address%5Bline1%5D=Main%20St%201&expand%5B0%5D=tax_ids&flag=true&tilde=a~b"
        );
    }
}
