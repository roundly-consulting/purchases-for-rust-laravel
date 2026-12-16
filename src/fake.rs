//! The test double (the PHP `PurchasesFake`): it records what the application handled, synced,
//! replayed and billed, plays queued results instead of verifying requests, and stubs the
//! billing reads.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{RecordProviderResult, ReplayProviderNotification, SyncProviderResult};
use crate::contract::PurchasesApi;
use crate::data::Recorded;
use crate::enums::ResultType;
use crate::error::Result;
use crate::events::SubscriptionStarted;
use crate::manager::PurchasesManager;
use crate::manager::stripe::{BillingCall, BillingHooks, StripeBilling};
use crate::models::PurchaseNotification;
use crate::providers::stripe::objects::{PaymentFailure, PaymentMethod};
use crate::providers::{Provider, ProviderRequest};
use crate::result::ProviderResult;

type Stub<T> = Arc<dyn Fn(&ModelRef) -> Option<T> + Send + Sync>;

#[derive(Default)]
struct State {
    handled: Vec<ProviderResult>,
    synced: Vec<ProviderResult>,
    replayed: Vec<(i64, ProviderResult)>,
    queued: HashMap<String, VecDeque<ProviderResult>>,
    started: Vec<SubscriptionStarted>,
    billed: Vec<BillingCall>,
    default_payment_method: Option<Stub<PaymentMethod>>,
    last_payment_failure: Option<Stub<PaymentFailure>>,
}

#[derive(Default, Clone)]
struct Shared(Arc<Mutex<State>>);

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl BillingHooks for Shared {
    fn record(&self, call: BillingCall) {
        self.state().billed.push(call);
    }

    fn default_payment_method(&self, owner: &ModelRef) -> Option<Option<PaymentMethod>> {
        let stub = self.state().default_payment_method.clone()?;
        Some(stub(owner))
    }

    fn last_payment_failure(&self, owner: &ModelRef) -> Option<Option<PaymentFailure>> {
        let stub = self.state().last_payment_failure.clone()?;
        Some(stub(owner))
    }
}

/// Swap it in for the [`PurchasesApi`]:
/// `let fake = Arc::new(PurchasesFake::new()); app.swap_as::<dyn PurchasesApi>(fake.clone());`.
/// Recording still writes the rows and fires the events; only provider verification is replaced
/// (by [`push`](Self::push)) and Stripe calls are recorded before they run. `handle` records the
/// result directly, without the audit log, deduplication or the queue.
#[derive(Default, Clone)]
pub struct PurchasesFake {
    shared: Shared,
}

impl std::fmt::Debug for PurchasesFake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PurchasesFake").finish_non_exhaustive()
    }
}

impl PurchasesFake {
    /// A fake that has seen nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }

    /// Queues `result` as the next one the provider `provider` maps a request into.
    pub fn push(&self, provider: &str, result: ProviderResult) -> &Self {
        self.state()
            .queued
            .entry(provider.to_owned())
            .or_default()
            .push_back(result);
        self
    }

    /// Answers `customers().default_payment_method()` with `method`.
    pub fn fake_default_payment_method(&self, method: Option<PaymentMethod>) -> &Self {
        self.state().default_payment_method = Some(Arc::new(move |_| method.clone()));
        self
    }

    /// Answers `customers().default_payment_method()` with what `answer` gives for the owner.
    pub fn fake_default_payment_method_using(
        &self,
        answer: impl Fn(&ModelRef) -> Option<PaymentMethod> + Send + Sync + 'static,
    ) -> &Self {
        self.state().default_payment_method = Some(Arc::new(answer));
        self
    }

    /// Answers `invoices().last_payment_failure()` with `failure`.
    pub fn fake_last_payment_failure(&self, failure: Option<PaymentFailure>) -> &Self {
        self.state().last_payment_failure = Some(Arc::new(move |_| failure.clone()));
        self
    }

    /// Answers `invoices().last_payment_failure()` with what `answer` gives for the owner.
    pub fn fake_last_payment_failure_using(
        &self,
        answer: impl Fn(&ModelRef) -> Option<PaymentFailure> + Send + Sync + 'static,
    ) -> &Self {
        self.state().last_payment_failure = Some(Arc::new(answer));
        self
    }

    /// The billing calls, in order.
    #[must_use]
    pub fn billing_calls(&self) -> Vec<BillingCall> {
        self.state().billed.clone()
    }

    /// The handled results, in order.
    #[must_use]
    pub fn handled_results(&self) -> Vec<ProviderResult> {
        self.state().handled.clone()
    }

    /// The synced results, in order.
    #[must_use]
    pub fn synced_results(&self) -> Vec<ProviderResult> {
        self.state().synced.clone()
    }

    /// The `SubscriptionStarted` events seen.
    #[must_use]
    pub fn started(&self) -> Vec<SubscriptionStarted> {
        self.state().started.clone()
    }

    /// Asserts a billing call `operation` (`subscriptions.create`) was made.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_billed(&self, operation: &str) {
        self.assert_billed_matching(operation, |_| true);
    }

    /// Asserts a billing call `operation` matching `matches` was made.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_billed_matching(&self, operation: &str, matches: impl Fn(&BillingCall) -> bool) {
        assert!(
            self.state()
                .billed
                .iter()
                .any(|call| call.operation() == operation && matches(call)),
            "Expected the billing call [{operation}]."
        );
    }

    /// Asserts no billing call `operation` was made.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_not_billed(&self, operation: &str) {
        assert!(
            !self.state().billed.iter().any(|call| call.operation() == operation),
            "Expected no billing call [{operation}]."
        );
    }

    /// Asserts no billing call was made.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_nothing_billed(&self) {
        assert!(self.state().billed.is_empty(), "Expected no billing calls.");
    }

    /// Asserts nothing was handled.
    ///
    /// # Panics
    ///
    /// When something was.
    pub fn assert_nothing_handled(&self) {
        assert!(
            self.state().handled.is_empty(),
            "Expected no provider notifications to be handled."
        );
    }

    /// Asserts a `provider` notification was handled.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_handled(&self, provider: &str) {
        assert!(
            self.state().handled.iter().any(|result| result.provider == provider),
            "Expected a [{provider}] notification to be handled."
        );
    }

    /// Asserts `count` notifications were handled.
    ///
    /// # Panics
    ///
    /// When another number was.
    pub fn assert_handled_count(&self, count: usize) {
        assert_eq!(
            self.state().handled.len(),
            count,
            "Expected {count} notification(s) to be handled."
        );
    }

    /// Asserts a result was synced, for `provider` when given.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_synced(&self, provider: Option<&str>) {
        let matched = self
            .state()
            .synced
            .iter()
            .any(|result| provider.is_none_or(|provider| result.provider == provider));
        let scope = provider.map_or_default(|provider| format!(" for [{provider}]"));
        assert!(matched, "Expected a result to be synced{scope}.");
    }

    /// Asserts nothing was synced.
    ///
    /// # Panics
    ///
    /// When something was.
    pub fn assert_nothing_synced(&self) {
        assert!(self.state().synced.is_empty(), "Expected no results to be synced.");
    }

    /// Asserts a notification was replayed, the one with key `id` when given.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_replayed(&self, id: Option<i64>) {
        let matched = self
            .state()
            .replayed
            .iter()
            .any(|(replayed, _)| id.is_none_or(|id| *replayed == id));
        match id {
            None => assert!(matched, "Expected a notification to be replayed."),
            Some(id) => assert!(matched, "Expected notification #{id} to be replayed."),
        }
    }

    /// Asserts nothing was replayed.
    ///
    /// # Panics
    ///
    /// When something was.
    pub fn assert_nothing_replayed(&self) {
        assert!(
            self.state().replayed.is_empty(),
            "Expected no notifications to be replayed."
        );
    }

    /// Asserts a purchase result was handled, synced or replayed, for `provider` when given.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_purchase_recorded(&self, provider: Option<&str>) {
        self.assert_recorded(ResultType::Purchase, provider, "Purchase");
    }

    /// Asserts a subscription result was handled, synced or replayed.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_subscription_recorded(&self, provider: Option<&str>) {
        self.assert_recorded(ResultType::Subscription, provider, "Subscription");
    }

    /// Asserts a refund result was handled, synced or replayed.
    ///
    /// # Panics
    ///
    /// When none was.
    pub fn assert_refund_recorded(&self, provider: Option<&str>) {
        self.assert_recorded(ResultType::Refund, provider, "PurchaseRefund");
    }

    /// Asserts `SubscriptionStarted` fired, for `provider` when given.
    ///
    /// # Panics
    ///
    /// When it didn't.
    pub fn assert_subscription_started(&self, provider: Option<&str>) {
        let matched = self
            .state()
            .started
            .iter()
            .any(|event| provider.is_none_or(|provider| event.result.provider == provider));
        let scope = provider.map_or_default(|provider| format!(" for [{provider}]"));
        assert!(matched, "Expected SubscriptionStarted to fire{scope}.");
    }

    fn assert_recorded(&self, kind: ResultType, provider: Option<&str>, label: &str) {
        let state = self.state();
        let matched = state
            .handled
            .iter()
            .chain(&state.synced)
            .chain(state.replayed.iter().map(|(_, result)| result))
            .any(|result| result.kind == kind && provider.is_none_or(|provider| result.provider == provider));
        let scope = provider.map_or_default(|provider| format!(" for [{provider}]"));
        assert!(matched, "Expected a {label} to be recorded{scope}.");
    }
}

#[async_trait]
impl PurchasesApi for PurchasesFake {
    async fn provider(&self, id: &str) -> Result<Arc<dyn Provider>> {
        PurchasesManager.provider(id).await
    }

    async fn has(&self, id: &str) -> bool {
        PurchasesManager.has(id).await
    }

    async fn providers(&self) -> Vec<Arc<dyn Provider>> {
        PurchasesManager.providers().await
    }

    async fn ids(&self) -> Vec<String> {
        PurchasesManager.ids().await
    }

    async fn result(&self, id: &str, request: &ProviderRequest) -> Result<ProviderResult> {
        let queued = self.state().queued.get_mut(id).and_then(VecDeque::pop_front);
        match queued {
            Some(result) => Ok(result),
            None => PurchasesManager.result(id, request).await,
        }
    }

    async fn handle(&self, id: &str, request: &ProviderRequest) -> Result<Recorded> {
        let result = self.result(id, request).await?;
        self.state().handled.push(result.clone());
        Ok(RecordProviderResult
            .execute(&result, None, true)
            .await?
            .unwrap_or(Recorded::Transient(result)))
    }

    async fn sync(&self, result: ProviderResult) -> Result<Option<Recorded>> {
        self.state().synced.push(result.clone());
        SyncProviderResult.execute(result).await
    }

    async fn sync_with_owner(&self, result: ProviderResult, owner: ModelRef) -> Result<Option<Recorded>> {
        self.state().synced.push(result.clone());
        SyncProviderResult.execute_with_owner(result, Some(owner)).await
    }

    async fn replay(&self, notification_id: i64) -> Result<Option<Recorded>> {
        let notification = PurchaseNotification::query()
            .filter(PurchaseNotification::id.eq(notification_id))
            .first()
            .await?;
        let recorded = ReplayProviderNotification.execute(notification_id).await?;
        if let Some(notification) = notification
            && let Some(result) = ProviderResult::from_snapshot(&notification.payload, &notification.provider)
        {
            self.state().replayed.push((notification_id, result));
        }
        Ok(recorded)
    }

    async fn can_bill(&self, id: &str) -> bool {
        PurchasesManager.can_bill(id).await
    }

    async fn stripe(&self) -> Result<StripeBilling> {
        PurchasesManager.stripe().await?;
        Ok(StripeBilling::new(Some(Arc::new(self.shared.clone()))))
    }

    fn observe_started(&self, event: &SubscriptionStarted) {
        self.state().started.push(event.clone());
    }
}
