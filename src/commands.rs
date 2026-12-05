//! The console commands, with the PHP twin's names: `purchases:install`, `purchases:providers`,
//! `purchases:verify` and `purchases:replay`.

use laravel::console::{Console, command};

use crate::error::PurchasesError;
use crate::handle::purchases;
use crate::models::PurchaseNotification;

/// The env keys `--providers` appends, per provider (the PHP `InstallCommand::ENV_KEYS`).
pub(crate) const ENV_KEYS: [(&str, &[&str]); 3] = [
    (
        "apple",
        &[
            "# Apple: the app notifications are accepted for (the Apple ID is required in production)",
            "PURCHASES_APPLE_BUNDLE_ID=",
            "PURCHASES_APPLE_APP_APPLE_ID=",
            "PURCHASES_APPLE_SANDBOX=false",
            "# Apple App Store Server API credentials",
            "PURCHASES_APPLE_KEY_ID=",
            "PURCHASES_APPLE_ISSUER_ID=",
            "PURCHASES_APPLE_PRIVATE_KEY=",
            "PURCHASES_APPLE_PASSWORD=",
        ],
    ),
    (
        "google",
        &[
            "# Google Play Developer API service-account credentials",
            "PURCHASES_GOOGLE_PACKAGE_NAME=",
            "PURCHASES_GOOGLE_CLIENT_EMAIL=",
            "PURCHASES_GOOGLE_PRIVATE_KEY=",
            "# Google Pub/Sub push authentication: the OIDC audience and service account, and/or a URL token",
            "PURCHASES_GOOGLE_PUSH_AUDIENCE=",
            "PURCHASES_GOOGLE_PUSH_SERVICE_ACCOUNT=",
            "PURCHASES_GOOGLE_PUSH_TOKEN=",
        ],
    ),
    (
        "stripe",
        &[
            "# Stripe API and webhook credentials",
            "PURCHASES_STRIPE_SECRET=",
            "PURCHASES_STRIPE_WEBHOOK_SECRET=",
        ],
    ),
];

/// Explains the setup and, with `--providers`, appends the chosen providers' env keys to `.env`.
#[command("purchases:install")]
pub async fn install(
    /// Interactively choose providers and append their env keys.
    #[arg(long)]
    providers: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    console.info("Purchases needs nothing published: its settings are PURCHASES_* env keys and its migrations run with `laravel migrate`.");
    if providers {
        let chosen = console
            .multiselect(
                "Which providers would you like to enable?",
                ENV_KEYS.map(|(provider, _)| provider),
            )
            .await?;
        if chosen.is_empty() {
            return Ok(0);
        }
        let existing = tokio::fs::read_to_string(".env").await.unwrap_or_default();
        match env_append(&existing, &chosen) {
            None => console.info("Every provider environment key is already in .env."),
            Some(contents) => {
                tokio::fs::write(".env", contents).await?;
                console.info("Appended provider environment keys to .env.");
            }
        }
    }
    Ok(0)
}

/// The new `.env` with the chosen providers' missing keys appended, or `None` when every key is
/// already defined.
pub(crate) fn env_append(existing: &str, providers: &[String]) -> Option<String> {
    let defined = defined_keys(existing);
    let mut lines: Vec<String> = vec![String::new()];
    for provider in providers {
        let Some((_, template)) = ENV_KEYS.iter().find(|(id, _)| id == provider) else {
            continue;
        };
        let block = missing_lines(template, &defined);
        if !block.is_empty() {
            lines.extend(block);
            lines.push(String::new());
        }
    }
    if lines.len() == 1 {
        return None;
    }
    Some(format!("{}\n{}\n", existing.trim_end(), lines.join("\n")))
}

fn missing_lines(template: &[&str], defined: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut heading = None;
    for line in template {
        if line.starts_with('#') {
            heading = Some(*line);
            continue;
        }
        let key = line.split_once('=').map_or(*line, |(key, _)| key);
        if defined.iter().any(|defined| defined == key) {
            continue;
        }
        if let Some(heading) = heading.take() {
            lines.push(heading.to_owned());
        }
        lines.push((*line).to_owned());
    }
    lines
}

/// `/^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_.]*)\s*=/m`.
fn defined_keys(contents: &str) -> Vec<String> {
    let pattern = regex::Regex::new(r"(?m)^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_.]*)\s*=");
    pattern.map_or_else(
        |_| Vec::new(),
        |pattern| {
            pattern
                .captures_iter(contents)
                .filter_map(|captures| captures.get(1).map(|key| key.as_str().to_owned()))
                .collect()
        },
    )
}

/// Lists the registered providers and whether their settings are filled in.
#[command("purchases:providers")]
pub async fn providers(console: &mut Console) -> laravel::Result<u8> {
    let providers = purchases().await?.providers().await;
    if providers.is_empty() {
        console.warn("No providers are registered in config/purchases.php.");
        return Ok(0);
    }
    let rows: Vec<[String; 2]> = providers
        .iter()
        .map(|provider| {
            let configured = if provider.is_configured() {
                "yes"
            } else {
                "missing config"
            };
            [provider.id(), configured.to_owned()]
        })
        .collect();
    console.table(["Provider", "Configured"], rows);
    Ok(0)
}

/// Checks each provider's credentials against its store (exit 1 when one fails).
#[command("purchases:verify")]
pub async fn verify(
    /// Limit the check to one provider.
    provider: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let api = purchases().await?;
    let only = provider.filter(|provider| !provider.is_empty());
    let mut rows: Vec<[String; 3]> = Vec::new();
    let mut failures = 0;
    for id in api.ids().await {
        if only.as_ref().is_some_and(|only| *only != id) {
            continue;
        }
        let provider = api.provider(&id).await?;
        match provider.verify_connectivity().await {
            None => rows.push([id, "skipped".to_owned(), "No connectivity check available.".to_owned()]),
            Some(result) => {
                if !result.ok {
                    failures += 1;
                }
                rows.push([id, if result.ok { "ok" } else { "failed" }.to_owned(), result.message]);
            }
        }
    }
    if rows.is_empty() {
        console.warn("No matching providers to verify.");
        return Ok(0);
    }
    console.table(["Provider", "Status", "Detail"], rows);
    Ok(u8::from(failures > 0))
}

/// Re-runs stored notifications through the recording pipeline, oldest first.
#[command("purchases:replay")]
pub async fn replay(
    /// A single notification id to replay.
    id: Option<String>,
    /// Only replay notifications from this provider.
    #[arg(long)]
    provider: Option<String>,
    /// Only replay notifications recorded on or after this date.
    #[arg(long)]
    since: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut query = PurchaseNotification::query().filter(PurchaseNotification::not_trashed());
    if let Some(id) = id {
        // `whereKey()` with a key that is not a number matches nothing; so does a non-canonical
        // one (`05`, `+5`, ` 5`).
        if let Some(id) = package_toolkit_for_rust_laravel::reference::parse_int_key(&id) {
            query = query.filter(PurchaseNotification::id.eq(id));
        } else {
            console.warn("No notifications matched the given filters.");
            return Ok(0);
        }
    }
    if let Some(provider) = provider.filter(|provider| !provider.is_empty()) {
        query = query.filter(PurchaseNotification::provider.eq(provider));
    }
    if let Some(since) = since.filter(|since| !since.is_empty()) {
        let Some(at) = crate::time::parse_loose(&since) else {
            console.error(format!("The --since option [{since}] is not a date."));
            return Ok(1);
        };
        query = query.filter(PurchaseNotification::created_at.ge(Some(at)));
    }
    let notifications = query.order_by(PurchaseNotification::id.asc()).get().await?;
    if notifications.is_empty() {
        console.warn("No notifications matched the given filters.");
        return Ok(0);
    }
    let api = purchases().await?;
    let mut replayed = 0;
    for notification in notifications {
        match api.replay(notification.id).await {
            Ok(_) => replayed += 1,
            Err(PurchasesError::InvalidNotification(message)) => console.warn(format!("Skipped: {message}")),
            Err(error) => return Err(crate::error::framework(error)),
        }
    }
    console.info(format!("Replayed {replayed} notification(s)."));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn count(contents: &str, key: &str) -> usize {
        defined_keys(contents).iter().filter(|defined| *defined == key).count()
    }

    #[test]
    fn it_appends_the_chosen_providers_keys() {
        let contents = env_append("APP_NAME=Test\n", &chosen(&["apple", "stripe"])).unwrap_or_default();
        assert!(contents.starts_with("APP_NAME=Test\n"));
        assert!(contents.contains("PURCHASES_APPLE_KEY_ID="));
        assert!(contents.contains("PURCHASES_STRIPE_SECRET="));
        assert!(!contents.contains("PURCHASES_GOOGLE_PACKAGE_NAME="));
    }

    #[test]
    fn it_never_appends_a_key_the_env_file_already_defines() {
        let existing = "APP_NAME=Test\nPURCHASES_APPLE_SANDBOX=true\nPURCHASES_STRIPE_SECRET=sk_live_real\nexport PURCHASES_STRIPE_WEBHOOK_SECRET=whsec_real\n";
        let contents = env_append(existing, &chosen(&["apple", "stripe"])).unwrap_or_default();
        for key in [
            "PURCHASES_APPLE_SANDBOX",
            "PURCHASES_STRIPE_SECRET",
            "PURCHASES_STRIPE_WEBHOOK_SECRET",
            "PURCHASES_APPLE_KEY_ID",
        ] {
            assert_eq!(count(&contents, key), 1, "{key}");
        }
        // Stripe's keys were both there, so its heading is not appended alone either.
        assert!(!contents.contains("# Stripe API and webhook credentials"));
    }

    #[test]
    fn it_leaves_the_env_file_alone_when_every_key_is_there() {
        let once = env_append("APP_NAME=Test\n", &chosen(&["google", "nope"])).unwrap_or_default();
        assert_eq!(env_append(&once, &chosen(&["google"])), None);
        assert_eq!(env_append("", &chosen(&["nope"])), None);
    }
}
