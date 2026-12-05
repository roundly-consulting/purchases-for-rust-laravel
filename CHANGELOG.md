# Changelog

All notable changes to `purchases-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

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
