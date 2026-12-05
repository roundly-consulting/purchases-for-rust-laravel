//! A decoded provider payload that remembers which keys were read (the PHP `DataSet`), so a value
//! object keeps only those keys as its raw snapshot — in the payload's own order.

use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::time;

/// A decoded JSON object with PHP's `Arr::get` dot-path reads and PHP's loose casts.
#[derive(Debug, Clone, Default)]
pub(crate) struct DataSet {
    raw: Map<String, Value>,
    retrieved: Vec<String>,
}

impl DataSet {
    pub(crate) fn new(raw: Map<String, Value>) -> Self {
        Self {
            raw,
            retrieved: Vec::new(),
        }
    }

    /// The payload's keys that were read, in the payload's order (`Arr::only`: a dot path
    /// keeps nothing of its own).
    pub(crate) fn retrieved(&self) -> Map<String, Value> {
        self.raw
            .iter()
            .filter(|(key, _)| self.retrieved.iter().any(|read| read == *key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    fn mark(&mut self, key: &str) {
        if !self.retrieved.iter().any(|read| read == key) {
            self.retrieved.push(key.to_owned());
        }
    }

    /// `Arr::get`: the value at a key or dot path.
    pub(crate) fn value(&mut self, key: &str) -> Option<Value> {
        self.mark(key);
        get(&self.raw, key).cloned()
    }

    /// The value as a string, when it is one.
    pub(crate) fn string(&mut self, key: &str) -> Option<String> {
        match self.value(key) {
            Some(Value::String(text)) => Some(text),
            _ => None,
        }
    }

    /// The value as a non-empty string.
    pub(crate) fn filled(&mut self, key: &str) -> Option<String> {
        self.string(key).filter(|text| !text.is_empty())
    }

    /// The value as PHP's `(int)` when present (even when null).
    pub(crate) fn int(&mut self, key: &str) -> Option<i64> {
        self.mark(key);
        if has(&self.raw, key) {
            return Some(php_int(get(&self.raw, key).unwrap_or(&Value::Null)));
        }
        None
    }

    /// A top-level string or integer, for an enum's `tryFrom`.
    pub(crate) fn scalar(&mut self, key: &str) -> Option<Scalar> {
        self.mark(key);
        match self.raw.get(key) {
            Some(Value::String(text)) => Some(Scalar::String(text.clone())),
            Some(Value::Number(number)) => number.as_i64().map(Scalar::Int),
            _ => None,
        }
    }

    /// PHP's `bool()`: the string `true` (any case) is true, another string false, else `(bool)`.
    pub(crate) fn bool(&mut self, key: &str) -> bool {
        self.mark(key);
        match get(&self.raw, key) {
            None => false,
            Some(Value::String(text)) => text.eq_ignore_ascii_case("true"),
            Some(value) => crate::result::php_truthy(value),
        }
    }

    /// A numeric value as epoch milliseconds.
    pub(crate) fn datetime(&mut self, key: &str) -> Option<Timestamp> {
        let value = self.value(key)?;
        if !is_numeric(&value) {
            return None;
        }
        time::from_epoch_ms(php_int(&value))
    }

    /// A non-empty string, parsed as a date.
    pub(crate) fn timestamp(&mut self, key: &str) -> Option<Timestamp> {
        self.filled(key).and_then(|text| time::parse_loose(&text))
    }

    /// `array_key_exists`: whether the top-level key is present (even when null).
    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.raw.contains_key(key)
    }

    /// `Arr::has`.
    pub(crate) fn has(&self, key: &str) -> bool {
        has(&self.raw, key)
    }

    /// The value at `key` as an object, when it is one (and marks it read).
    pub(crate) fn object(&mut self, key: &str) -> Option<Map<String, Value>> {
        match self.value(key) {
            Some(Value::Object(map)) => Some(map),
            _ => None,
        }
    }
}

/// A scalar an enum is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Scalar {
    String(String),
    Int(i64),
}

impl Scalar {
    /// The value an int-backed enum's `tryFrom` gets: an integer, or a string that is exactly an
    /// integer's text (`"1"`, never `"01"` or `" 1"`), as verifyReceipt sends its int enums.
    pub(crate) fn int_case(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            Self::String(text) => text.parse::<i64>().ok().filter(|value| value.to_string() == *text),
        }
    }

    /// The value a string-backed enum's `tryFrom` gets: a string, or an integer as its text.
    pub(crate) fn string_case(&self) -> String {
        match self {
            Self::String(text) => text.clone(),
            Self::Int(value) => value.to_string(),
        }
    }
}

/// `Arr::get`: an exact key first, then the dot path.
pub(crate) fn get<'a>(raw: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    if let Some(value) = raw.get(key) {
        return Some(value);
    }
    if !key.contains('.') {
        return None;
    }
    let mut segments = key.split('.');
    let mut current = raw.get(segments.next()?)?;
    for segment in segments {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(list) => list.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// `Arr::has`.
pub(crate) fn has(raw: &Map<String, Value>, key: &str) -> bool {
    get(raw, key).is_some()
}

/// PHP's `(int)` of a decoded JSON value.
pub(crate) fn php_int(value: &Value) -> i64 {
    match value {
        Value::Null | Value::Bool(false) => 0,
        Value::Bool(true) => 1,
        Value::Number(number) => number
            .as_i64()
            .unwrap_or_else(|| float_to_int(number.as_f64().unwrap_or(0.0))),
        Value::String(text) => string_to_int(text),
        Value::Array(list) => i64::from(!list.is_empty()),
        Value::Object(map) => i64::from(!map.is_empty()),
    }
}

// PHP truncates a float toward zero; an out-of-range one is undefined, saturated here.
#[allow(clippy::cast_possible_truncation)]
fn float_to_int(number: f64) -> i64 {
    if number.is_finite() { number.trunc() as i64 } else { 0 }
}

/// PHP's `(int)` of a string: a numeric string as a number, else its leading integer.
fn string_to_int(text: &str) -> i64 {
    let trimmed = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    if is_numeric_text(trimmed)
        && let Ok(number) = trimmed.trim_end().parse::<f64>()
    {
        if let Ok(int) = trimmed.trim_end().parse::<i64>() {
            return int;
        }
        return float_to_int(number);
    }
    let mut end = 0;
    for (index, byte) in trimmed.bytes().enumerate() {
        if byte.is_ascii_digit() || (index == 0 && (byte == b'-' || byte == b'+')) {
            end = index + 1;
        } else {
            break;
        }
    }
    trimmed[..end].parse::<i64>().unwrap_or(0)
}

/// PHP's `is_numeric` of a decoded JSON value.
pub(crate) fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => is_numeric_text(text.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])),
        _ => false,
    }
}

/// A PHP numeric string (leading whitespace already stripped): an optional sign, digits with an
/// optional fraction, an optional exponent, then optional trailing whitespace.
fn is_numeric_text(text: &str) -> bool {
    let text = text.trim_end_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let bytes = text.as_bytes();
    let mut index = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        index += 1;
    }
    let digits_before = bytes[index..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    index += digits_before;
    let mut digits_after = 0;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        digits_after = bytes[index..].iter().take_while(|byte| byte.is_ascii_digit()).count();
        index += digits_after;
    }
    if digits_before + digits_after == 0 {
        return false;
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        let exponent = bytes[index..].iter().take_while(|byte| byte.is_ascii_digit()).count();
        if exponent == 0 {
            return false;
        }
        index += exponent;
    }
    index == bytes.len()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_casts_like_php() {
        assert_eq!(php_int(&json!("12abc")), 12);
        assert_eq!(php_int(&json!(" 1e3")), 1000);
        assert_eq!(php_int(&json!("abc")), 0);
        assert_eq!(php_int(&json!(12.9)), 12);
        assert_eq!(php_int(&json!(true)), 1);
        assert!(is_numeric(&json!("1.5")));
        assert!(is_numeric(&json!(" 12 ")));
        assert!(!is_numeric(&json!(".")));
        assert!(!is_numeric(&json!("1e")));
    }

    #[test]
    fn enum_scalars_cross_types_as_the_php_data_set_does() {
        assert_eq!(Scalar::String("1".to_owned()).int_case(), Some(1));
        assert_eq!(Scalar::String("-3".to_owned()).int_case(), Some(-3));
        for text in ["01", " 1", "+1", "1.0", "soon", "99999999999999999999"] {
            assert_eq!(Scalar::String(text.to_owned()).int_case(), None, "{text}");
        }
        assert_eq!(Scalar::Int(5).string_case(), "5");
    }

    #[test]
    fn it_reads_dot_paths_and_keeps_the_read_keys_in_order() {
        let mut data = DataSet::new(
            json!({"b": 1, "a": {"c": 2}, "z": 3})
                .as_object()
                .cloned()
                .unwrap_or_default(),
        );
        assert_eq!(data.value("a.c"), Some(json!(2)));
        assert_eq!(data.int("z"), Some(3));
        assert_eq!(data.int("missing"), None);
        assert_eq!(data.value("b"), Some(json!(1)));
        assert_eq!(Value::Object(data.retrieved()), json!({"b": 1, "z": 3}));
    }
}
