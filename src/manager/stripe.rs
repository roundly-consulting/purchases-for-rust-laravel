//! The Stripe billing handles (`purchases.stripe()?`): customers, subscriptions, meters,
//! invoices, Checkout and the customer portal. Each method runs one action; under the fake every
//! call is recorded first as a [`BillingCall`].

use std::sync::Arc;

use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::stripe::{
    CancelStripeSubscription, ChangeStripeSubscription, CreateStripeCheckoutSession, CreateStripeMeter,
    CreateStripePortalSession, CreateStripeSetupSession, CreateStripeSubscription, FindStripeDefaultPaymentMethod,
    FindStripeLastPaymentFailure, FindStripeMeter, ListStripeInvoices, PreviewStripeInvoice, RefreshStripeSubscription,
    ReportStripeMeterEvent, ResumeStripeSubscription, ScheduleStripeCancellation, StartStripeSubscription,
    SyncStripeCustomer,
};
use crate::billing::{ItemRef, SubscriptionRef, customers, stripe_customer};
use crate::data::{
    CancelTime, CheckoutSubscription, CreateSubscription, CustomerData, ItemChange, MeterData, MeterEventData,
    MeterValue, StartedSubscription, SubscriptionChange,
};
use crate::error::Result;
use crate::jobs;
use crate::models::Subscription;
use crate::providers::stripe::enums::ProrationBehavior;
use crate::providers::stripe::objects::{
    CheckoutSession, Customer, InvoiceList, InvoicePreview, Meter, MeterEvent, PaymentFailure, PaymentMethod,
    PortalSession,
};

/// One billing call, as the fake records it (`PurchasesFake::billingCalls()`), with its
/// arguments. [`operation`](Self::operation) is the PHP twin's name (`subscriptions.create`).
// Each variant's fields are its method's arguments, under the same names.
#[allow(missing_docs)]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum BillingCall {
    /// `customers().sync()`.
    CustomersSync {
        owner: ModelRef,
        data: Box<CustomerData>,
        idempotency_key: Option<String>,
    },
    /// `customers().default_payment_method()`.
    CustomersDefaultPaymentMethod { owner: ModelRef },
    /// `subscriptions().create()`.
    SubscriptionsCreate {
        owner: ModelRef,
        data: Box<CreateSubscription>,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().start()`.
    SubscriptionsStart {
        owner: ModelRef,
        data: Box<CreateSubscription>,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().checkout()`.
    SubscriptionsCheckout {
        owner: ModelRef,
        data: Box<CheckoutSubscription>,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().update_quantity()`.
    SubscriptionsUpdateQuantity {
        item: ItemRef,
        quantity: i64,
        proration: ProrationBehavior,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().swap()`.
    SubscriptionsSwap {
        item: ItemRef,
        price: String,
        quantity: Option<i64>,
        proration: ProrationBehavior,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().add_item()`.
    SubscriptionsAddItem {
        subscription: SubscriptionRef,
        price: String,
        quantity: Option<i64>,
        proration: ProrationBehavior,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().remove_item()`.
    SubscriptionsRemoveItem {
        item: ItemRef,
        proration: ProrationBehavior,
        clear_usage: bool,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().change()`.
    SubscriptionsChange {
        subscription: Option<SubscriptionRef>,
        change: SubscriptionChange,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().cancel()`.
    SubscriptionsCancel {
        subscription: SubscriptionRef,
        invoice_now: bool,
        prorate: bool,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().cancel_at_period_end()`.
    SubscriptionsCancelAtPeriodEnd {
        subscription: SubscriptionRef,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().cancel_at()`.
    SubscriptionsCancelAt {
        subscription: SubscriptionRef,
        at: CancelTime,
        proration: Option<ProrationBehavior>,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().resume()`.
    SubscriptionsResume {
        subscription: SubscriptionRef,
        idempotency_key: Option<String>,
    },
    /// `subscriptions().refresh()`.
    SubscriptionsRefresh { subscription: SubscriptionRef },
    /// `meters().create()`.
    MetersCreate {
        data: MeterData,
        idempotency_key: Option<String>,
    },
    /// `meters().report()`.
    MetersReport { event: MeterEventData },
    /// `meters().queue()`.
    MetersQueue { event: MeterEventData },
    /// `invoices().last_payment_failure()`.
    InvoicesLastPaymentFailure { owner: ModelRef },
    /// `checkout().setup()`.
    CheckoutSetup {
        owner: ModelRef,
        success_url: String,
        cancel_url: String,
        currency: Option<String>,
        idempotency_key: Option<String>,
    },
    /// `portal()`.
    Portal {
        owner: ModelRef,
        return_url: Option<String>,
        configuration: Option<String>,
        idempotency_key: Option<String>,
    },
}

impl BillingCall {
    /// The PHP twin's operation name.
    #[must_use]
    pub fn operation(&self) -> &'static str {
        match self {
            Self::CustomersSync { .. } => "customers.sync",
            Self::CustomersDefaultPaymentMethod { .. } => "customers.defaultPaymentMethod",
            Self::SubscriptionsCreate { .. } => "subscriptions.create",
            Self::SubscriptionsStart { .. } => "subscriptions.start",
            Self::SubscriptionsCheckout { .. } => "subscriptions.checkout",
            Self::SubscriptionsUpdateQuantity { .. } => "subscriptions.updateQuantity",
            Self::SubscriptionsSwap { .. } => "subscriptions.swap",
            Self::SubscriptionsAddItem { .. } => "subscriptions.addItem",
            Self::SubscriptionsRemoveItem { .. } => "subscriptions.removeItem",
            Self::SubscriptionsChange { .. } => "subscriptions.change",
            Self::SubscriptionsCancel { .. } => "subscriptions.cancel",
            Self::SubscriptionsCancelAtPeriodEnd { .. } => "subscriptions.cancelAtPeriodEnd",
            Self::SubscriptionsCancelAt { .. } => "subscriptions.cancelAt",
            Self::SubscriptionsResume { .. } => "subscriptions.resume",
            Self::SubscriptionsRefresh { .. } => "subscriptions.refresh",
            Self::MetersCreate { .. } => "meters.create",
            Self::MetersReport { .. } => "meters.report",
            Self::MetersQueue { .. } => "meters.queue",
            Self::InvoicesLastPaymentFailure { .. } => "invoices.lastPaymentFailure",
            Self::CheckoutSetup { .. } => "checkout.setup",
            Self::Portal { .. } => "portal",
        }
    }
}

/// What the fake plugs into the handles: the call recorder and the read stubs.
pub(crate) trait BillingHooks: Send + Sync {
    fn record(&self, call: BillingCall);

    /// A stubbed answer to `customers().default_payment_method()`, `None` when not stubbed.
    // The outer option is "stubbed or not", the inner one the stubbed answer.
    #[allow(clippy::option_option)]
    fn default_payment_method(&self, owner: &ModelRef) -> Option<Option<PaymentMethod>>;

    /// A stubbed answer to `invoices().last_payment_failure()`, `None` when not stubbed.
    #[allow(clippy::option_option)]
    fn last_payment_failure(&self, owner: &ModelRef) -> Option<Option<PaymentFailure>>;
}

type Hooks = Option<Arc<dyn BillingHooks>>;

fn record(hooks: &Hooks, call: impl FnOnce() -> BillingCall) {
    if let Some(hooks) = hooks {
        hooks.record(call());
    }
}

fn key(idempotency_key: Option<&str>) -> Option<String> {
    idempotency_key.map(str::to_owned)
}

/// Outbound Stripe billing (`Purchases::stripe()`), for a registered Stripe provider.
#[derive(Clone)]
pub struct StripeBilling {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeBilling {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeBilling")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeBilling {
    pub(crate) fn new(hooks: Hooks) -> Self {
        Self { hooks }
    }

    /// The owner's Stripe customer.
    #[must_use]
    pub fn customers(&self) -> StripeCustomers {
        StripeCustomers {
            hooks: self.hooks.clone(),
        }
    }

    /// Subscriptions.
    #[must_use]
    pub fn subscriptions(&self) -> StripeSubscriptions {
        StripeSubscriptions {
            hooks: self.hooks.clone(),
        }
    }

    /// Usage-based billing meters.
    #[must_use]
    pub fn meters(&self) -> StripeMeters {
        StripeMeters {
            hooks: self.hooks.clone(),
        }
    }

    /// Invoices.
    #[must_use]
    pub fn invoices(&self) -> StripeInvoices {
        StripeInvoices {
            hooks: self.hooks.clone(),
        }
    }

    /// Checkout sessions that collect a payment method.
    #[must_use]
    pub fn checkout(&self) -> StripeCheckout {
        StripeCheckout {
            hooks: self.hooks.clone(),
        }
    }

    /// A customer-portal session for the owner, returning to `return_url`.
    ///
    /// # Errors
    ///
    /// As [`CreateStripePortalSession`].
    pub async fn portal(
        &self,
        owner: &ModelRef,
        return_url: Option<&str>,
        configuration: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<PortalSession> {
        record(&self.hooks, || BillingCall::Portal {
            owner: owner.clone(),
            return_url: return_url.map(str::to_owned),
            configuration: configuration.map(str::to_owned),
            idempotency_key: key(idempotency_key),
        });
        CreateStripePortalSession
            .execute(owner, return_url, configuration, idempotency_key)
            .await
    }
}

/// Stripe customers.
#[derive(Clone)]
pub struct StripeCustomers {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeCustomers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeCustomers")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeCustomers {
    /// Creates or updates the owner's Stripe customer.
    ///
    /// # Errors
    ///
    /// As [`SyncStripeCustomer`].
    pub async fn sync(&self, owner: &ModelRef, data: CustomerData, idempotency_key: Option<&str>) -> Result<Customer> {
        record(&self.hooks, || BillingCall::CustomersSync {
            owner: owner.clone(),
            data: Box::new(data.clone()),
            idempotency_key: key(idempotency_key),
        });
        SyncStripeCustomer.execute(owner, &data, idempotency_key).await
    }

    /// The owner's default payment method (a stub under the fake when one is set).
    ///
    /// # Errors
    ///
    /// As [`FindStripeDefaultPaymentMethod`].
    pub async fn default_payment_method(&self, owner: &ModelRef) -> Result<Option<PaymentMethod>> {
        record(&self.hooks, || BillingCall::CustomersDefaultPaymentMethod {
            owner: owner.clone(),
        });
        if let Some(stubbed) = self
            .hooks
            .as_ref()
            .and_then(|hooks| hooks.default_payment_method(owner))
        {
            return Ok(stubbed);
        }
        FindStripeDefaultPaymentMethod.execute(owner).await
    }

    /// The owner's Stripe customer id.
    ///
    /// # Errors
    ///
    /// The customer store failed.
    pub async fn id(&self, owner: &ModelRef) -> Result<Option<String>> {
        customers().await.customer_id(owner, "stripe").await
    }

    /// The owner of a Stripe customer.
    ///
    /// # Errors
    ///
    /// The customer store failed.
    pub async fn owner(&self, customer_id: &str) -> Result<Option<ModelRef>> {
        customers().await.owner("stripe", customer_id).await
    }
}

/// Stripe subscriptions. Every change records Stripe's answer, as a webhook would.
#[derive(Clone)]
pub struct StripeSubscriptions {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeSubscriptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeSubscriptions")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeSubscriptions {
    /// Creates a subscription for the owner.
    ///
    /// # Errors
    ///
    /// As [`CreateStripeSubscription`].
    pub async fn create(
        &self,
        owner: &ModelRef,
        data: CreateSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        record(&self.hooks, || BillingCall::SubscriptionsCreate {
            owner: owner.clone(),
            data: Box::new(data.clone()),
            idempotency_key: key(idempotency_key),
        });
        // Boxed, like `start`: the creation future is large enough to trip a host's `large_futures`.
        Box::pin(CreateStripeSubscription.execute(owner, &data, idempotency_key)).await
    }

    /// Starts a subscription and hands back how to pay its first invoice.
    ///
    /// # Errors
    ///
    /// As [`StartStripeSubscription`].
    pub async fn start(
        &self,
        owner: &ModelRef,
        data: CreateSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<StartedSubscription> {
        record(&self.hooks, || BillingCall::SubscriptionsStart {
            owner: owner.clone(),
            data: Box::new(data.clone()),
            idempotency_key: key(idempotency_key),
        });
        Box::pin(StartStripeSubscription.execute(owner, &data, idempotency_key)).await
    }

    /// A subscription Checkout for the owner.
    ///
    /// # Errors
    ///
    /// As [`CreateStripeCheckoutSession`].
    pub async fn checkout(
        &self,
        owner: &ModelRef,
        data: CheckoutSubscription,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutSession> {
        record(&self.hooks, || BillingCall::SubscriptionsCheckout {
            owner: owner.clone(),
            data: Box::new(data.clone()),
            idempotency_key: key(idempotency_key),
        });
        CreateStripeCheckoutSession.execute(owner, &data, idempotency_key).await
    }

    /// Sets an item's quantity.
    ///
    /// # Errors
    ///
    /// As [`ChangeStripeSubscription`].
    pub async fn update_quantity(
        &self,
        item: impl Into<ItemRef>,
        quantity: i64,
        proration: ProrationBehavior,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let item = item.into();
        record(&self.hooks, || BillingCall::SubscriptionsUpdateQuantity {
            item: item.clone(),
            quantity,
            proration,
            idempotency_key: key(idempotency_key),
        });
        let change = SubscriptionChange::new(vec![ItemChange::quantity(item, quantity)?]).proration(proration);
        ChangeStripeSubscription.execute(None, &change, idempotency_key).await
    }

    /// Swaps an item to another price.
    ///
    /// # Errors
    ///
    /// As [`ChangeStripeSubscription`].
    pub async fn swap(
        &self,
        item: impl Into<ItemRef>,
        price: &str,
        quantity: Option<i64>,
        proration: ProrationBehavior,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let item = item.into();
        record(&self.hooks, || BillingCall::SubscriptionsSwap {
            item: item.clone(),
            price: price.to_owned(),
            quantity,
            proration,
            idempotency_key: key(idempotency_key),
        });
        let change = SubscriptionChange::new(vec![ItemChange::swap(item, price, quantity)?]).proration(proration);
        ChangeStripeSubscription.execute(None, &change, idempotency_key).await
    }

    /// Adds a price to a subscription.
    ///
    /// # Errors
    ///
    /// As [`ChangeStripeSubscription`].
    pub async fn add_item(
        &self,
        subscription: impl Into<SubscriptionRef>,
        price: &str,
        quantity: Option<i64>,
        proration: ProrationBehavior,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let subscription = subscription.into();
        record(&self.hooks, || BillingCall::SubscriptionsAddItem {
            subscription: subscription.clone(),
            price: price.to_owned(),
            quantity,
            proration,
            idempotency_key: key(idempotency_key),
        });
        let change = SubscriptionChange::new(vec![ItemChange::add(price, quantity)]).proration(proration);
        ChangeStripeSubscription
            .execute(Some(subscription), &change, idempotency_key)
            .await
    }

    /// Removes an item.
    ///
    /// # Errors
    ///
    /// As [`ChangeStripeSubscription`].
    pub async fn remove_item(
        &self,
        item: impl Into<ItemRef>,
        proration: ProrationBehavior,
        clear_usage: bool,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let item = item.into();
        record(&self.hooks, || BillingCall::SubscriptionsRemoveItem {
            item: item.clone(),
            proration,
            clear_usage,
            idempotency_key: key(idempotency_key),
        });
        let change = SubscriptionChange::new(vec![ItemChange::remove(item, clear_usage)?]).proration(proration);
        ChangeStripeSubscription.execute(None, &change, idempotency_key).await
    }

    /// Applies a change; without a subscription, the first named item's.
    ///
    /// # Errors
    ///
    /// As [`ChangeStripeSubscription`].
    pub async fn change(
        &self,
        subscription: Option<SubscriptionRef>,
        change: SubscriptionChange,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        record(&self.hooks, || BillingCall::SubscriptionsChange {
            subscription: subscription.clone(),
            change: change.clone(),
            idempotency_key: key(idempotency_key),
        });
        ChangeStripeSubscription
            .execute(subscription, &change, idempotency_key)
            .await
    }

    /// Cancels now, optionally invoicing pending usage and prorating.
    ///
    /// # Errors
    ///
    /// As [`CancelStripeSubscription`].
    pub async fn cancel(
        &self,
        subscription: impl Into<SubscriptionRef>,
        invoice_now: bool,
        prorate: bool,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let subscription = subscription.into();
        record(&self.hooks, || BillingCall::SubscriptionsCancel {
            subscription: subscription.clone(),
            invoice_now,
            prorate,
            idempotency_key: key(idempotency_key),
        });
        CancelStripeSubscription
            .execute(subscription, false, invoice_now, prorate, idempotency_key)
            .await
    }

    /// Cancels at the end of the current period.
    ///
    /// # Errors
    ///
    /// As [`CancelStripeSubscription`].
    pub async fn cancel_at_period_end(
        &self,
        subscription: impl Into<SubscriptionRef>,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let subscription = subscription.into();
        record(&self.hooks, || BillingCall::SubscriptionsCancelAtPeriodEnd {
            subscription: subscription.clone(),
            idempotency_key: key(idempotency_key),
        });
        CancelStripeSubscription
            .execute(subscription, true, false, false, idempotency_key)
            .await
    }

    /// Cancels at a future or named moment.
    ///
    /// # Errors
    ///
    /// As [`ScheduleStripeCancellation`].
    pub async fn cancel_at(
        &self,
        subscription: impl Into<SubscriptionRef>,
        at: impl Into<CancelTime>,
        proration: Option<ProrationBehavior>,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let subscription = subscription.into();
        let at = at.into();
        record(&self.hooks, || BillingCall::SubscriptionsCancelAt {
            subscription: subscription.clone(),
            at,
            proration,
            idempotency_key: key(idempotency_key),
        });
        ScheduleStripeCancellation
            .execute(subscription, at, proration, idempotency_key)
            .await
    }

    /// Withdraws a scheduled cancellation.
    ///
    /// # Errors
    ///
    /// As [`ResumeStripeSubscription`].
    pub async fn resume(
        &self,
        subscription: impl Into<SubscriptionRef>,
        idempotency_key: Option<&str>,
    ) -> Result<Subscription> {
        let subscription = subscription.into();
        record(&self.hooks, || BillingCall::SubscriptionsResume {
            subscription: subscription.clone(),
            idempotency_key: key(idempotency_key),
        });
        ResumeStripeSubscription.execute(subscription, idempotency_key).await
    }

    /// Re-reads the subscription from Stripe and records it.
    ///
    /// # Errors
    ///
    /// As [`RefreshStripeSubscription`].
    pub async fn refresh(&self, subscription: impl Into<SubscriptionRef>) -> Result<Subscription> {
        let subscription = subscription.into();
        record(&self.hooks, || BillingCall::SubscriptionsRefresh {
            subscription: subscription.clone(),
        });
        RefreshStripeSubscription.execute(subscription).await
    }

    /// The next invoice, with `change` applied when given.
    ///
    /// # Errors
    ///
    /// As [`PreviewStripeInvoice`].
    pub async fn preview(
        &self,
        subscription: impl Into<SubscriptionRef>,
        change: Option<&SubscriptionChange>,
    ) -> Result<InvoicePreview> {
        PreviewStripeInvoice.execute(subscription, change).await
    }
}

/// Whom a usage event is for: an owner (its Stripe customer) or a Stripe customer id.
#[derive(Debug, Clone)]
pub enum MeterCustomer {
    /// An owner with a Stripe customer.
    Owner(ModelRef),
    /// A Stripe `cus_…` id.
    Id(String),
}

impl From<ModelRef> for MeterCustomer {
    fn from(owner: ModelRef) -> Self {
        Self::Owner(owner)
    }
}

impl From<&ModelRef> for MeterCustomer {
    fn from(owner: &ModelRef) -> Self {
        Self::Owner(owner.clone())
    }
}

impl From<&str> for MeterCustomer {
    fn from(id: &str) -> Self {
        Self::Id(id.to_owned())
    }
}

impl From<String> for MeterCustomer {
    fn from(id: String) -> Self {
        Self::Id(id)
    }
}

/// Usage-based billing meters.
#[derive(Clone)]
pub struct StripeMeters {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeMeters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeMeters")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeMeters {
    /// Creates a meter.
    ///
    /// # Errors
    ///
    /// As [`CreateStripeMeter`].
    pub async fn create(&self, data: MeterData, idempotency_key: Option<&str>) -> Result<Meter> {
        record(&self.hooks, || BillingCall::MetersCreate {
            data: data.clone(),
            idempotency_key: key(idempotency_key),
        });
        CreateStripeMeter.execute(&data, idempotency_key).await
    }

    /// The active meter reporting under `event_name`.
    ///
    /// # Errors
    ///
    /// As [`FindStripeMeter`].
    pub async fn find(&self, event_name: &str) -> Result<Option<Meter>> {
        FindStripeMeter.execute(event_name).await
    }

    /// The meter reporting under the data's event name, created when there is none.
    ///
    /// # Errors
    ///
    /// As [`find`](Self::find) and [`create`](Self::create).
    pub async fn find_or_create(&self, data: MeterData, idempotency_key: Option<&str>) -> Result<Meter> {
        match self.find(&data.event_name).await? {
            Some(meter) => Ok(meter),
            None => self.create(data, idempotency_key).await,
        }
    }

    /// Reports usage now.
    ///
    /// # Errors
    ///
    /// No Stripe customer for an owner, an invalid event, or Stripe refused.
    pub async fn report(
        &self,
        customer: impl Into<MeterCustomer>,
        event_name: &str,
        value: impl Into<MeterValue>,
        timestamp: Option<Timestamp>,
        identifier: Option<String>,
    ) -> Result<MeterEvent> {
        let event = Self::event(customer.into(), event_name, value.into(), timestamp, identifier).await?;
        record(&self.hooks, || BillingCall::MetersReport { event: event.clone() });
        ReportStripeMeterEvent.execute(&event).await
    }

    /// Queues the usage report (stamped now when no time is given) and returns the event.
    ///
    /// # Errors
    ///
    /// No Stripe customer for an owner, an invalid event, or the queue refused it.
    pub async fn queue(
        &self,
        customer: impl Into<MeterCustomer>,
        event_name: &str,
        value: impl Into<MeterValue>,
        timestamp: Option<Timestamp>,
        identifier: Option<String>,
    ) -> Result<MeterEventData> {
        let at = timestamp.unwrap_or_else(crate::time::now);
        let event = Self::event(customer.into(), event_name, value.into(), Some(at), identifier).await?;
        record(&self.hooks, || BillingCall::MetersQueue { event: event.clone() });
        jobs::dispatch_meter_event(event.clone()).await?;
        Ok(event)
    }

    async fn event(
        customer: MeterCustomer,
        event_name: &str,
        value: MeterValue,
        timestamp: Option<Timestamp>,
        identifier: Option<String>,
    ) -> Result<MeterEventData> {
        let customer = match customer {
            MeterCustomer::Owner(owner) => stripe_customer(&owner).await?,
            MeterCustomer::Id(id) => id,
        };
        MeterEventData::new(event_name, customer, value, timestamp, identifier)
    }
}

/// Invoices.
#[derive(Clone)]
pub struct StripeInvoices {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeInvoices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeInvoices")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeInvoices {
    /// A page of the owner's invoices, newest first.
    ///
    /// # Errors
    ///
    /// As [`ListStripeInvoices`].
    pub async fn list(&self, owner: &ModelRef, limit: i64, starting_after: Option<&str>) -> Result<InvoiceList> {
        ListStripeInvoices.execute(owner, limit, starting_after).await
    }

    /// The owner's latest unresolved payment failure (a stub under the fake when one is set).
    ///
    /// # Errors
    ///
    /// As [`FindStripeLastPaymentFailure`].
    pub async fn last_payment_failure(&self, owner: &ModelRef) -> Result<Option<PaymentFailure>> {
        record(&self.hooks, || BillingCall::InvoicesLastPaymentFailure {
            owner: owner.clone(),
        });
        if let Some(stubbed) = self.hooks.as_ref().and_then(|hooks| hooks.last_payment_failure(owner)) {
            return Ok(stubbed);
        }
        FindStripeLastPaymentFailure.execute(owner).await
    }
}

/// Checkout sessions that collect a payment method.
#[derive(Clone)]
pub struct StripeCheckout {
    hooks: Hooks,
}

impl std::fmt::Debug for StripeCheckout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeCheckout")
            .field("faked", &self.hooks.is_some())
            .finish()
    }
}

impl StripeCheckout {
    /// A setup Checkout: the method it collects becomes the owner's default.
    ///
    /// # Errors
    ///
    /// As [`CreateStripeSetupSession`].
    pub async fn setup(
        &self,
        owner: &ModelRef,
        success_url: &str,
        cancel_url: &str,
        currency: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutSession> {
        record(&self.hooks, || BillingCall::CheckoutSetup {
            owner: owner.clone(),
            success_url: success_url.to_owned(),
            cancel_url: cancel_url.to_owned(),
            currency: currency.map(str::to_owned),
            idempotency_key: key(idempotency_key),
        });
        CreateStripeSetupSession
            .execute(owner, success_url, cancel_url, currency, idempotency_key)
            .await
    }
}
