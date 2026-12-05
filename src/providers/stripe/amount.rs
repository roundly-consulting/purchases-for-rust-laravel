//! Stripe amounts as money (the PHP `StripeAmount` and `StripeMoney`).

use money_for_rust_laravel::{Money, MoneyError};
use serde_json::Value;

use crate::data_set::DataSet;

/// Currency code → the decimals Stripe's integer amount carries where that differs from the
/// ISO 4217 exponent (<https://docs.stripe.com/currencies>, retrieved 2026-09-26): ISK and UGX
/// stay two-decimal at Stripe, MGA is zero-decimal there.
pub const SCALE_EXCEPTIONS: [(&str, u32); 3] = [("ISK", 2), ("MGA", 0), ("UGX", 2)];

/// A Stripe smallest-unit amount (an integer or an integer string) as money. A scale exception
/// is re-scaled, never rounded: an amount that doesn't re-scale exactly is an error.
///
/// # Errors
///
/// An unknown currency, or an amount that needs rounding.
pub fn to_money(amount: &str, currency: &str) -> Result<Money, MoneyError> {
    let currency = currency.to_ascii_uppercase();
    match SCALE_EXCEPTIONS.iter().find(|(code, _)| *code == currency) {
        Some((_, scale)) => Money::of_scaled(amount, *scale, currency.as_str(), None),
        None => Money::of_minor(amount, currency.as_str()),
    }
}

/// `StripeMoney::fromDataSet()`: the amount at `amount_key` in the currency at `currency_key`,
/// or `None` when the amount is not an integer (a float or `"12.5"` is refused, never
/// truncated), the currency is missing, or money refuses them.
pub(crate) fn stripe_money(data: &mut DataSet, amount_key: &str, currency_key: &str) -> Option<Money> {
    let amount = data.value(amount_key);
    let currency = data.value(currency_key);
    let amount = integer_text(amount.as_ref()?)?;
    let currency = match currency {
        Some(Value::String(currency)) if !currency.is_empty() => currency,
        _ => return None,
    };
    to_money(&amount, &currency).ok()
}

/// An integer JSON number, or a string of `-?\d+`, as text.
pub(crate) fn integer_text(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => number.as_i64().map(|int| int.to_string()),
        Value::String(text) if is_integer_text(text) => Some(text.clone()),
        _ => None,
    }
}

fn is_integer_text(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}
