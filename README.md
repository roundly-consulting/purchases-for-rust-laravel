<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/purchases-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=purchases-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/purchases-for-rust-laravel/main/art/hero.png" alt="Purchases for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/purchases-for-rust-laravel"><img src="https://img.shields.io/crates/v/purchases-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/purchases-for-rust-laravel"><img src="https://img.shields.io/docsrs/purchases-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/purchases-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/purchases-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/purchases-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/purchases-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=purchases-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Purchases for Rust Laravel

One API for Apple App Store, Google Play and Stripe purchases and subscriptions. It verifies
every store's webhooks natively, records purchases, subscriptions and refunds as models, fires
lifecycle events, and bills through Stripe (customers, per-seat and metered subscriptions,
invoice previews, the customer portal), all with no third-party SDKs.

## Installation

Requires Rust 1.99 and Laravel Rust 0.3.

```bash
cargo add purchases-for-rust-laravel
cargo add money-for-rust-laravel   # Money and its provider
```

The crate's `sqlite`, `postgres` and `mysql` features are for its standalone builds, tests and
docs.rs only: your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql` or
`database-sqlite`) completes the build. `ModelRef`, for owners, is re-exported at the crate root.
Owners keyed by UUID or ULID (`PURCHASES_KEY_TYPE`) take a key feature in `Cargo.toml`:

```toml
purchases-for-rust-laravel = { version = "0.1", features = ["uuid-keys"] } # or "ulid-keys"
```

```bash
laravel purchases:install --providers   # appends the providers' .env keys
laravel migrate
```

Fill in each provider's credentials (Stripe needs both `PURCHASES_STRIPE_SECRET` and
`PURCHASES_STRIPE_WEBHOOK_SECRET`) and set `PURCHASES_ROUTES_ENABLED=true` to receive webhooks at
`POST /purchases/webhooks/{provider}`.

## Usage

Register the providers. The bundled route verifies, records and fires events for you; from your
own handler it is one call:

```rust
use money_for_rust_laravel::MoneyServiceProvider;
use purchases_for_rust_laravel::{HasPurchases, ProviderRequest, PurchasesServiceProvider, purchases};

Application::configure().with_providers(|providers| {
    providers.add(MoneyServiceProvider);
    providers.add(PurchasesServiceProvider::new());
});

impl HasPurchases for Company {}

let recorded = purchases().await?.handle("stripe", &ProviderRequest::from_http(&request)).await?;
```

Bill a company through Stripe. The subscription is recorded for it right away, and every
webhook that follows keeps it in sync:

```rust
use purchases_for_rust_laravel::data::{CreateSubscription, CustomerData, SubscriptionPrice, TaxIdData};
use purchases_for_rust_laravel::providers::stripe::ProrationBehavior;
use purchases_for_rust_laravel::ModelRef;

let stripe = purchases().await?.stripe().await?;
let company = ModelRef::of(&acme);
stripe.customers().sync(&company, CustomerData::new()
    .name("Acme s.r.o.")
    .email("billing@acme.test")
    .tax_ids(vec![TaxIdData::new("eu_vat", "SK2020123456")]), None).await?;

let subscription = stripe.subscriptions().create(&company, CreateSubscription::new(vec![
    SubscriptionPrice::licensed("price_seats", 10),
    SubscriptionPrice::metered("price_storage"),
]).name("team").trial_days(7), None).await?;

if let Some(seats) = subscription.item_for("price_seats").await? {
    stripe.subscriptions().update_quantity(&seats, 11, ProrationBehavior::default(), None).await?;
}
stripe.meters().report(&company, "storage_gb_days", 12.5, None, None).await?;
```

Then gate features on it:

```rust
acme.subscribed_to("team").await?;                 // true
acme.active_subscription(Some("team")).await?;     // Option<Subscription>
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/purchases-for-rust-laravel](https://roundly-consulting.com/open-source/docs/purchases-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=purchases-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=purchases-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=purchases-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
