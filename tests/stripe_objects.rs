//! Stripe's billing objects as PHP reads them: a preview's lines, an invoice page's cursor and a
//! card's expiry.

use laravel::time::Timestamp;
use purchases_for_rust_laravel::providers::stripe::{InvoiceList, InvoicePreview, PaymentMethod};
use serde_json::{Map, Value, json};

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn a_preview_reads_its_totals_and_the_lines_that_prorate() {
    let preview = InvoicePreview::from_raw(object(&json!({
        "id": "upcoming_in_1", "object": "invoice", "currency": "eur",
        "amount_due": 13550, "total": 13550, "subtotal": 13200,
        "period_start": 1_793_491_200, "period_end": 1_796_083_200, "next_payment_attempt": 1_796_086_800,
        "lines": {"object": "list", "data": [
            {"id": "il_1", "amount": 830, "currency": "eur", "description": "Remaining time on 1 × Seat", "quantity": 1,
             "period": {"start": 1_794_312_000, "end": 1_796_083_200},
             "pricing": {"type": "price_details", "price_details": {"price": "price_seats", "product": "prod_seats"}},
             "parent": {"type": "subscription_item_details", "subscription_item_details": {"subscription_item": "si_seats", "proration": true}}},
            {"id": "il_2", "amount": 13200, "currency": "eur", "description": "11 × Seat", "quantity": 11,
             "price": {"id": "price_seats"}, "proration": false, "subscription_item": "si_seats"},
        ]},
    })));
    let minor = |money: Option<&money_for_rust_laravel::Money>| money.map(money_for_rust_laravel::Money::minor);
    assert_eq!(minor(preview.amount_due.as_ref()).as_deref(), Some("13550"));
    assert_eq!(minor(preview.subtotal.as_ref()).as_deref(), Some("13200"));
    assert_eq!(preview.currency.as_deref(), Some("EUR"));
    assert_eq!(preview.period_end, Some(at("2026-12-01T00:00:00Z")));
    assert!(preview.next_payment_attempt.is_some());
    assert_eq!(preview.lines.len(), 2);
    let prorations = preview.prorations();
    assert_eq!(prorations.len(), 1);
    assert_eq!(minor(prorations[0].amount.as_ref()).as_deref(), Some("830"));
    assert_eq!(prorations[0].price_id.as_deref(), Some("price_seats"));
    assert_eq!(prorations[0].subscription_item.as_deref(), Some("si_seats"));
    assert_eq!(
        (preview.lines[1].quantity, preview.lines[1].proration),
        (Some(11), false)
    );
    assert_eq!(preview.lines[1].price_id.as_deref(), Some("price_seats"));

    let keyed = InvoicePreview::from_raw(object(
        &json!({"lines": {"data": {"a": {"amount": 1, "currency": "eur"}}}}),
    ));
    assert_eq!(keyed.lines.len(), 1);
    assert_eq!(InvoicePreview::from_raw(Map::new()).lines.len(), 0);
}

#[test]
fn an_invoice_page_hands_out_the_next_cursor_only_when_there_is_more() {
    let page = InvoiceList::from_raw(&object(
        &json!({"has_more": true, "data": [{"id": "in_2"}, {"id": "in_1"}]}),
    ));
    assert_eq!(page.next_cursor().as_deref(), Some("in_1"));
    let last = InvoiceList::from_raw(&object(&json!({"has_more": false, "data": {"0": {"id": "in_0"}}})));
    assert_eq!((last.next_cursor(), last.is_empty()), (None, false));
    assert!(InvoiceList::from_raw(&Map::new()).is_empty());
}

#[test]
fn a_card_is_good_through_the_last_day_of_its_expiry_month_utc() {
    let card = PaymentMethod::from_raw(object(&json!({
        "id": "pm_card", "object": "payment_method", "type": "card",
        "card": {"brand": "visa", "last4": "4242", "exp_month": 8, "exp_year": 2027, "funding": "credit"},
    })));
    assert!(card.is_card());
    assert_eq!(card.expires_at(), Some(at("2027-09-01T00:00:00Z")));
    for (moment, expired) in [
        ("2027-07-31T23:59:59Z", false),
        ("2027-08-31T23:59:59Z", false),
        ("2027-09-01T00:00:00Z", true),
        ("2028-08-01T00:00:00Z", true),
        ("2027-09-01T01:00:00+02:00", false),
    ] {
        assert_eq!(card.is_expired(Some(at(moment))), expired, "{moment}");
    }
    let broken = PaymentMethod::from_raw(object(
        &json!({"id": "pm_x", "type": "card", "card": {"exp_month": 13, "exp_year": "2027"}}),
    ));
    assert_eq!((broken.exp_month, broken.exp_year), (None, None));
    assert!(!broken.is_expired(None) && broken.expires_at().is_none());
    let sepa = PaymentMethod::from_raw(object(
        &json!({"id": "pm_s", "type": "sepa_debit", "sepa_debit": {"last4": "3000"}}),
    ));
    assert_eq!(
        (sepa.brand.as_deref(), sepa.last4.as_deref(), sepa.is_card()),
        (None, Some("3000"), false)
    );
    assert_eq!(PaymentMethod::from_raw(object(&json!({"id": "pm_y"}))).kind, "unknown");
}
