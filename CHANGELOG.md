# Changelog

All notable changes to `purchases-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`), `package-toolkit-for-rust-laravel` 0.2,
  `money-for-rust-laravel` 0.2 and `crypto-for-rust-laravel` 0.2 (now on `aws-lc-rs`).
- **Breaking:** with `ulid-keys`, `OwnerKey` is `laravel::str::Ulid` (the toolkit's `LowerUlid` is
  gone). Owner ULIDs still bind, store and serialize lower case, and a mixed-case owner key is still
  refused (`UnsupportedKey`).

## 0.1.0 - 2026-12-16

### Added

- The Rust twin of `purchases-for-laravel` 2.3.0: Apple App Store (signed JWS notifications with
  the pinned Apple roots, verifyReceipt and the App Store Server API), Google Play (Pub/Sub push
  with OIDC push auth, the Android Publisher API) and Stripe (constant-time, replay-protected
  webhook signatures) providers, mapped into one result.
- The recording pipeline: an audit log of replayable snapshots, purchases, subscriptions (with
  items), refunds and chargebacks, the event order rules, row-locked writes with savepoint retries,
  per-event deduplication with claims, queued processing, `sync()` and `replay()`.
- Lifecycle events (`PurchaseCompleted`, `SubscriptionStarted`, `ChargebackReceived`, …).
- Stripe billing: customers (tax ids, `default_payment_method()`), subscriptions (create, start,
  Checkout, quantity, swap, add/remove items, change, cancel, `cancel_at`, resume, refresh,
  invoice previews), meters (create, find, report, queue), invoices (`list()`,
  `last_payment_failure()`), setup Checkout and the customer portal, with the PHP twin's exact
  request bodies.
- `purchases()`, `PurchasesApi`, `PurchasesFake` (with stubs for the payment method and failure),
  `HasPurchases` and `for_owner()`.
- The commands `purchases:install`, `purchases:providers`, `purchases:verify` and
  `purchases:replay`, and the webhook route.
- `PURCHASES_APPLE_ACCEPT_SANDBOX_RECEIPTS` (default off): lets a production host retry a `21007`
  verifyReceipt answer in the sandbox and accept it, for App Review and TestFlight.
- UUID and ULID owners, as in PHP: the `uuid-keys` / `ulid-keys` feature types the owner columns
  (`PURCHASES_KEY_TYPE`); `OwnerKey`, `owner_key_type()` and `parse_owner_key()` name the build's
  type, and the setting takes PHP's spellings.
- `PurchasesApi::sync_with_owner(result, owner)` (`SyncProviderResult::execute_with_owner`): links a
  synced purchase or subscription that has no owner yet, so an Apple or Google receipt verified for a
  signed-in user is owned without setting `owner_type`/`owner_id` by hand (PHP: `Purchases::sync($result, $owner)`).

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- With `ulid-keys`, `OwnerKey` is the toolkit's `LowerUlid`: owner ULIDs are bound, stored and
  printed lower case, as PHP's `HasUlids` writes them, so the rows PHP wrote are found. An owner key
  still reads in either case. Hosts with owner rows an earlier build stored upper case lower them
  once (`update purchases set owner_id = lower(owner_id)`, likewise `subscriptions` and
  `billing_customers`).

### Fixed

- **Security:** `Apple::callback()` (verifyReceipt) accepted a valid receipt from any app, and a
  production host accepted every sandbox receipt through the `21007` retry. A receipt must now name
  the configured bundle id and environment, and the sandbox retry is opt-in (as in the PHP twin).
  Breaking: `callback()` needs `PURCHASES_APPLE_BUNDLE_ID`.
- Apple signed payloads are capped at 64 KiB (the PHP twin's `JwsManager::MAX_ENCODED_BYTES`) and
  verified through crypto's `Jws::verify_with_max_bytes` instead of a local signature check.
- A `PURCHASES_AUDIT_CLAIM_TIMEOUT`, `PURCHASES_SUBSCRIPTION_LOCK_WAIT` or
  `PURCHASES_GOOGLE_PUSH_JWKS_CACHE_TTL` past jiff's span range, and a huge
  `Subscription::expiring()` / `is_expiring()` window, panicked; they now clamp.
- `PurchasesFake` missed a `SubscriptionStarted` while `event::fake()` was active (it saw starts
  only through a listener, which a faked dispatcher skips); the recorder now hands each start to
  the bound API directly.
- `Subscription::is_active()` / `on_trial()` / `days_until_renewal()` / `is_expiring()` and the
  `testing::FakeResult` builders panicked outside an application; they read the system clock there.
- `purchases:install --providers` overwrote `.env` with only the appended keys when it could not
  read the file as UTF-8 (or at all); it now keeps the file's bytes, returns any read error but a
  missing file, and finds `.env` in the application's base path instead of the working directory.

### Removed

- The recorders' inputs and outputs (`data::RecordPurchase`, `RecordSubscription`, `RecordRefund`,
  `RecordedPurchase`, `RecordedSubscription`, `RecordedRefund`) are crate-private: the recorders
  are internal, as in the PHP twin, so nothing could use them.
