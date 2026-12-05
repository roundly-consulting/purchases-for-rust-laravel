//! A Play Developer API `Money` as money (the PHP `GoogleMoney`): `units` (an int64, as a JSON
//! string) plus `nanos` billionths, added as money so the only rounding is the nanos down to the
//! currency's minor unit, once, half away from zero. A missing part is zero.

use money_for_rust_laravel::{Money, RoundingMode};
use serde_json::Value;

use crate::providers::stripe::amount::integer_text;

const MAX_NANOS: i64 = 999_999_999;

/// The money `value` describes, or `None` when it is not a well-formed `Money` object or money
/// refuses it.
#[must_use]
pub fn from_money(value: &Value) -> Option<Money> {
    let Value::Object(value) = value else {
        return None;
    };
    let currency = match value.get("currencyCode") {
        Some(Value::String(code)) if !code.is_empty() => code.clone(),
        _ => return None,
    };
    let units = match value.get("units") {
        None | Some(Value::Null) => "0".to_owned(),
        Some(units) => integer_text(units)?,
    };
    let nanos = match value.get("nanos") {
        None | Some(Value::Null) => 0,
        Some(nanos) => nanos.as_i64()?,
    };
    if nanos.abs() > MAX_NANOS {
        return None;
    }
    let units = Money::of_scaled(units.as_str(), 0, currency.as_str(), None).ok()?;
    let nanos = Money::of_scaled(nanos, 9, currency.as_str(), Some(RoundingMode::HalfAwayFromZero)).ok()?;
    units.add(&nanos).ok()
}
