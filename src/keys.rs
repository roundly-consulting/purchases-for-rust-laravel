//! Owner keys (the PHP twin's `purchases.key_type`): the type of the `owner_id` columns on
//! `purchases`, `subscriptions` and `billing_customers`, chosen at build time because a model's
//! field types can't follow runtime config.
//!
//! The default build stores integers (`PURCHASES_KEY_TYPE=bigint`). The `uuid-keys` feature
//! stores UUIDs (`uuid`), the `ulid-keys` feature ULIDs (`ulid`); `PURCHASES_KEY_TYPE` must name
//! the build's type or the boot stops. The package's own keys stay integers, as in PHP.

use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::{PurchasesError, Result};

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// An owner's key as the `owner_id` columns store it: an integer, or a ULID / UUID with the
/// `ulid-keys` / `uuid-keys` feature (`PURCHASES_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type OwnerKey = i64;
/// An owner's key (the `ulid-keys` feature): the toolkit's [`LowerUlid`], bound, stored and printed
/// lower case as PHP's `HasUlids` writes it.
///
/// [`LowerUlid`]: package_toolkit_for_rust_laravel::ulid::LowerUlid
#[cfg(feature = "ulid-keys")]
pub type OwnerKey = package_toolkit_for_rust_laravel::ulid::LowerUlid;
/// An owner's key (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type OwnerKey = laravel::str::Uuid;

/// The owner key type this build stores (`bigint`, `ulid` or `uuid`): what `PURCHASES_KEY_TYPE`
/// must say.
#[must_use]
pub const fn owner_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The key type in an error message: `integer`, `ULID` or `UUID`.
pub(crate) const fn described() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ULID"
    } else if cfg!(feature = "uuid-keys") {
        "UUID"
    } else {
        "integer"
    }
}

/// `key` as an owner key, only in a canonical spelling, so one row never answers to many keys: an
/// integer as `5` or `"5"` (never `"05"`, `"+5"`, `" 5"`); a UUID in its lowercase hyphenated form;
/// a ULID in its 26 characters, all lower case (as PHP's `HasUlids` and this build store it) or all
/// upper case (as `Str::ulid()` prints it).
#[must_use]
pub fn parse_owner_key(key: &RefKey) -> Option<OwnerKey> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "uuid-keys")]
    {
        match key {
            RefKey::String(id) => id.parse::<OwnerKey>().ok().filter(|uuid| uuid.to_string() == *id),
            RefKey::Int(_) => None,
        }
    }
    #[cfg(feature = "ulid-keys")]
    {
        match key {
            RefKey::String(id) if *id == id.to_ascii_uppercase() || *id == id.to_ascii_lowercase() => id
                .parse::<OwnerKey>()
                .ok()
                .filter(|ulid| ulid.to_string().eq_ignore_ascii_case(id)),
            _ => None,
        }
    }
}

/// The owner key of `owner`.
///
/// # Errors
///
/// [`PurchasesError::UnsupportedKey`] for a key the owner columns don't store.
pub(crate) fn owner_key(owner: &ModelRef) -> Result<OwnerKey> {
    parse_owner_key(&owner.id).ok_or_else(|| PurchasesError::UnsupportedKey(owner.clone()))
}

/// The reference of a stored owner.
pub(crate) fn owner_ref(kind: &str, id: OwnerKey) -> ModelRef {
    ModelRef::new(kind.to_owned(), id)
}

/// A random owner key for a factory row.
pub(crate) fn random(fake: &mut laravel::model::Faker) -> OwnerKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        fake.number(1_i64..=i64::MAX)
    }
    #[cfg(feature = "ulid-keys")]
    {
        let _ = fake;
        OwnerKey::generate()
    }
    #[cfg(feature = "uuid-keys")]
    {
        let _ = fake;
        laravel::str::uuid7()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_keys_are_canonical() {
        assert_eq!(parse_owner_key(&RefKey::Int(7)), Some(7));
        assert_eq!(parse_owner_key(&RefKey::String("7".into())), Some(7));
        for spelling in ["05", "+5", " 5", "abc", "01HZY3M5Q8V2N4K6R9T0W1X2Y3"] {
            assert_eq!(parse_owner_key(&RefKey::String(spelling.into())), None, "{spelling}");
        }
        assert_eq!((owner_key_type(), described()), ("bigint", "integer"));
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_keys_are_canonical() {
        let spelled = "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192";
        let parsed = parse_owner_key(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse_owner_key(&RefKey::String(spelled.to_uppercase())), None);
        assert_eq!(parse_owner_key(&RefKey::Int(5)), None);
        assert_eq!((owner_key_type(), described()), ("uuid", "UUID"));
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_keys_are_canonical() {
        let spelled = "01hzy3m5q8v2n4k6r9t0w1x2y3";
        let parsed = parse_owner_key(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse_owner_key(&RefKey::String(spelled.to_uppercase())), parsed);
        assert_eq!(
            parse_owner_key(&RefKey::String("01HZY3M5Q8V2N4K6R9T0W1x2y3".into())),
            None
        );
        assert_eq!(parse_owner_key(&RefKey::Int(5)), None);
        assert_eq!((owner_key_type(), described()), ("ulid", "ULID"));
    }
}
