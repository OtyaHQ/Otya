#![forbid(unsafe_code)]

//! A transport-neutral, installation-local supervisor for durable operations.
//!
//! The supervisor claims one due operation, checks a trusted project grant,
//! dispatches only to an explicitly registered handler, and records the
//! handler's result or retryable failure. The one-shot supervisor does not
//! run a polling loop or start a network listener. Its optional WorkerRunner
//! uses bounded standard-library scoped threads; no async runtime is required.
//!
//! The caller is a trusted host component. It must authenticate the operator
//! or service principal before constructing ExecutionGrant, generate lease
//! tokens from a cryptographically secure random source, and provide a
//! trustworthy clock. Never construct grants directly from HTTP request data.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use otya_engine_contracts::CapabilityId;
use otya_engine_core::Storage;
use otya_engine_operations::{
    FailureRequest, Operation, OperationError, OperationQueue, OperationStatus,
};
use serde_json::Value;

/// Default lease for one synchronous handler invocation.
pub const DEFAULT_LEASE_DURATION_MS: u64 = 30_000;
/// Default upper bound for a handler-requested retry delay.
pub const DEFAULT_MAX_RETRY_DELAY_MS: u64 = 15 * 60 * 1_000;
/// Absolute supported lease duration bounds, shared with the operation journal.
pub const MIN_LEASE_DURATION_MS: u64 = 1_000;
pub const MAX_LEASE_DURATION_MS: u64 = 24 * 60 * 60 * 1_000;

/// Settings for one local supervisor instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupervisorConfig {
    lease_duration_ms: u64,
    max_retry_delay_ms: u64,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            lease_duration_ms: DEFAULT_LEASE_DURATION_MS,
            max_retry_delay_ms: DEFAULT_MAX_RETRY_DELAY_MS,
        }
    }
}

impl SupervisorConfig {
    pub fn new(lease_duration_ms: u64, max_retry_delay_ms: u64) -> Result<Self, SupervisorError> {
        if !(MIN_LEASE_DURATION_MS..=MAX_LEASE_DURATION_MS).contains(&lease_duration_ms) {
            return Err(SupervisorError::InvalidConfiguration(
                "lease duration must be between 1 second and 24 hours",
            ));
        }
        if !(MIN_LEASE_DURATION_MS..=MAX_LEASE_DURATION_MS).contains(&max_retry_delay_ms) {
            return Err(SupervisorError::InvalidConfiguration(
                "maximum retry delay must be between 1 second and 24 hours",
            ));
        }

        Ok(Self {
            lease_duration_ms,
            max_retry_delay_ms,
        })
    }

    pub fn lease_duration_ms(&self) -> u64 {
        self.lease_duration_ms
    }

    pub fn max_retry_delay_ms(&self) -> u64 {
        self.max_retry_delay_ms
    }
}

/// A verified, project-scoped permission grant supplied by the trusted host.
///
/// The grant is intentionally explicit: a scope can run only the listed
/// operation kinds, and each handler must also receive all its required
/// capabilities. Empty sets grant no operations or capabilities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionGrant {
    scope: String,
    allowed_kinds: BTreeSet<String>,
    capabilities: BTreeSet<String>,
}

impl ExecutionGrant {
    pub fn new<K, C>(
        scope: impl Into<String>,
        allowed_kinds: K,
        capabilities: C,
    ) -> Result<Self, SupervisorError>
    where
        K: IntoIterator,
        K::Item: Into<String>,
        C: IntoIterator,
        C::Item: Into<String>,
    {
        let scope = scope.into();
        validate_identifier("scope", &scope)?;

        let mut allowed = BTreeSet::new();
        for kind in allowed_kinds {
            let kind = kind.into();
            validate_identifier("operation kind", &kind)?;
            allowed.insert(kind);
        }

        let mut granted = BTreeSet::new();
        for capability in capabilities {
            let capability = capability.into();
            CapabilityId::new(capability.clone())
                .map_err(|_| SupervisorError::InvalidIdentifier("capability"))?;
            granted.insert(capability);
        }

        Ok(Self {
            scope,
            allowed_kinds: allowed,
            capabilities: granted,
        })
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn allows_kind(&self, kind: &str) -> bool {
        self.allowed_kinds.contains(kind)
    }

    pub fn has_capability(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
    }
}

/// The immutable, bounded input given to one registered operation handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationContext {
    id: String,
    scope: String,
    kind: String,
    payload: Value,
    attempt: u32,
    max_attempts: u32,
}

impl OperationContext {
    fn from_operation(operation: &Operation) -> Self {
        Self {
            id: operation.id().to_owned(),
            scope: operation.scope().to_owned(),
            kind: operation.kind().to_owned(),
            payload: operation.payload().clone(),
            attempt: operation.attempts(),
            max_attempts: operation.max_attempts(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }

    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }
}

/// A handler's controlled failure response.
///
/// A retry delay is a request, not a command: the supervisor clamps it to its
/// configured maximum and the operation journal still enforces max_attempts.
#[derive(Debug, PartialEq, Eq)]
pub struct HandlerFailure {
    message: String,
    retry_after_ms: Option<u64>,
    control_error: Option<OperationError>,
}

impl HandlerFailure {
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry_after_ms: None,
            control_error: None,
        }
    }

    pub fn retry_after(message: impl Into<String>, delay_ms: u64) -> Self {
        Self {
            message: message.into(),
            retry_after_ms: Some(delay_ms),
            control_error: None,
        }
    }

    fn control(error: OperationError) -> Self {
        Self {
            message: "handler control operation failed".to_owned(),
            retry_after_ms: None,
            control_error: Some(error),
        }
    }
}

/// Implement this for a unit of local application work.
///
/// Handlers with long-running loops must call `control.checkpoint()`
/// regularly. Checkpoints renew the lease when due and let the handler
/// cooperate with graceful shutdown. No runtime or async dependency is used.
/// Handlers must use downstream idempotency for external side effects.
pub trait OperationHandler: Send + Sync {
    fn execute(
        &self,
        operation: &OperationContext,
        control: &mut HandlerControl<'_, '_>,
    ) -> Result<Value, HandlerFailure>;
}

/// A stop signal shared by the host, worker runner and in-flight handlers.
#[derive(Clone, Debug, Default)]
pub struct ShutdownHandle {
    requested: Arc<AtomicBool>,
}

impl ShutdownHandle {
    pub fn request_shutdown(&self) {
        self.requested.store(true, Ordering::Release);
    }

    pub fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
}

/// Result of a cooperative handler checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointStatus {
    Continue,
    ShutdownRequested,
}

/// Cooperative execution controls for one leased operation.
///
/// Long-running handlers should call `checkpoint` regularly. It renews the
/// lease approximately every third of its configured duration and signals
/// when the host has requested graceful shutdown.
pub struct HandlerControl<'a, 'storage> {
    queue: &'a OperationQueue<'storage>,
    scope: &'a str,
    operation_id: &'a str,
    worker_id: &'a str,
    lease_token: &'a str,
    clock: &'a dyn SupervisorClock,
    shutdown: ShutdownHandle,
    lease_duration_ms: u64,
    heartbeat_interval_ms: u64,
    next_heartbeat_at_ms: u64,
}

impl HandlerControl<'_, '_> {
    /// Renew this operation's lease immediately.
    pub fn heartbeat(&mut self) -> Result<(), HandlerFailure> {
        let now_ms = self.clock.now_ms();
        self.renew_at(now_ms).map_err(HandlerFailure::control)
    }

    /// Check for shutdown and renew the lease when a heartbeat is due.
    pub fn checkpoint(&mut self) -> Result<CheckpointStatus, HandlerFailure> {
        if self.shutdown.is_requested() {
            return Ok(CheckpointStatus::ShutdownRequested);
        }

        let now_ms = self.clock.now_ms();
        if now_ms >= self.next_heartbeat_at_ms {
            self.renew_at(now_ms).map_err(HandlerFailure::control)?;
        }

        if self.shutdown.is_requested() {
            Ok(CheckpointStatus::ShutdownRequested)
        } else {
            Ok(CheckpointStatus::Continue)
        }
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown.is_requested()
    }

    fn renew_at(&mut self, now_ms: u64) -> Result<(), OperationError> {
        self.queue.renew_lease(
            self.scope,
            self.operation_id,
            self.worker_id,
            self.lease_token,
            now_ms,
            self.lease_duration_ms,
        )?;
        self.next_heartbeat_at_ms = now_ms.saturating_add(self.heartbeat_interval_ms);
        Ok(())
    }
}

/// A host-supplied worker identity and fresh lease token for one invocation.
#[derive(Clone, Copy, Debug)]
pub struct WorkerLease<'a> {
    pub worker_id: &'a str,
    pub lease_token: &'a str,
}

/// Bounds one synchronous worker batch. The runner uses standard-library
/// scoped threads only and never creates more threads than this limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerRunnerConfig {
    max_concurrency: usize,
}

impl Default for WorkerRunnerConfig {
    fn default() -> Self {
        Self { max_concurrency: 1 }
    }
}

impl WorkerRunnerConfig {
    pub fn new(max_concurrency: usize) -> Result<Self, SupervisorError> {
        if !(1..=64).contains(&max_concurrency) {
            return Err(SupervisorError::InvalidWorkerConfiguration);
        }
        Ok(Self { max_concurrency })
    }

    pub fn max_concurrency(&self) -> usize {
        self.max_concurrency
    }
}

/// Outcome for one worker slot in a bounded batch.
#[derive(Debug)]
pub struct WorkerResult {
    worker_id: String,
    outcome: Result<TickOutcome, SupervisorError>,
}

impl WorkerResult {
    pub fn worker_id(&self) -> &str {
        &self.worker_id
    }

    pub fn outcome(&self) -> &Result<TickOutcome, SupervisorError> {
        &self.outcome
    }
}

/// Summary of one bounded batch. A host may start another batch with fresh
/// lease tokens while shutdown has not been requested.
#[derive(Debug)]
pub struct WorkerBatchReport {
    results: Vec<WorkerResult>,
    skipped_workers: usize,
    shutdown_requested: bool,
}

impl WorkerBatchReport {
    pub fn results(&self) -> &[WorkerResult] {
        &self.results
    }

    pub fn skipped_workers(&self) -> usize {
        self.skipped_workers
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown_requested
    }
}

/// A bounded, synchronous worker runner.
///
/// `run_batch` executes at most `max_concurrency` invocations in parallel.
/// Each slot handles at most one operation and supplies a fresh lease token.
/// The host owns the outer scheduling loop and token generation.
pub struct WorkerRunner {
    config: WorkerRunnerConfig,
    shutdown: ShutdownHandle,
}

impl WorkerRunner {
    pub fn new(config: WorkerRunnerConfig) -> Self {
        Self {
            config,
            shutdown: ShutdownHandle::default(),
        }
    }

    pub fn config(&self) -> WorkerRunnerConfig {
        self.config
    }

    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown.clone()
    }

    pub fn run_batch(
        &self,
        supervisor: &OperationSupervisor<'_>,
        grant: &ExecutionGrant,
        clock: &dyn SupervisorClock,
        workers: &[WorkerLease<'_>],
    ) -> Result<WorkerBatchReport, SupervisorError> {
        if workers.len() > self.config.max_concurrency {
            return Err(SupervisorError::TooManyWorkers);
        }

        let mut worker_ids = BTreeSet::new();
        let mut lease_tokens = BTreeSet::new();
        for worker in workers {
            validate_identifier("worker ID", worker.worker_id)?;
            if !worker_ids.insert(worker.worker_id) {
                return Err(SupervisorError::DuplicateWorkerIdentity);
            }
            if !lease_tokens.insert(worker.lease_token) {
                return Err(SupervisorError::DuplicateLeaseToken);
            }
        }

        let (results, started) = thread::scope(|scope| {
            let mut handles = Vec::new();
            for worker in workers {
                if self.shutdown.is_requested() {
                    break;
                }

                let request = TickRequest {
                    grant,
                    worker_id: worker.worker_id,
                    lease_token: worker.lease_token,
                    clock,
                    shutdown: self.shutdown.clone(),
                };
                let worker_id = worker.worker_id.to_owned();
                handles.push((worker_id, scope.spawn(move || supervisor.tick(request))));
            }

            let started = handles.len();
            let results = handles
                .into_iter()
                .map(|(worker_id, handle)| {
                    let outcome = handle
                        .join()
                        .unwrap_or(Err(SupervisorError::WorkerPanicked));
                    WorkerResult { worker_id, outcome }
                })
                .collect::<Vec<_>>();
            (results, started)
        });

        Ok(WorkerBatchReport {
            results,
            skipped_workers: workers.len().saturating_sub(started),
            shutdown_requested: self.shutdown.is_requested(),
        })
    }
}

/// The one item of work observed by a single supervisor poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TickOutcome {
    Idle,
    ShutdownRequested,
    Succeeded(Operation),
    RetryScheduled(Operation),
    Failed(Operation),
}

/// Trusted millisecond clock supplied by the local host.
///
/// The clock is read before claiming and again after the handler returns, so
/// lease expiry is checked against completion time rather than a stale poll
/// timestamp.
pub trait SupervisorClock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// Parameters supplied by the authenticated local host for one poll.
#[derive(Clone)]
pub struct TickRequest<'a> {
    pub grant: &'a ExecutionGrant,
    pub worker_id: &'a str,
    pub lease_token: &'a str,
    pub clock: &'a dyn SupervisorClock,
    pub shutdown: ShutdownHandle,
}

/// Typed configuration, registration and journal errors.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SupervisorError {
    #[error("operation journal error: {0}")]
    Operation(#[from] OperationError),
    #[error("invalid supervisor configuration: {0}")]
    InvalidConfiguration(&'static str),
    #[error("invalid supervisor {0}")]
    InvalidIdentifier(&'static str),
    #[error("an operation handler for this kind is already registered")]
    DuplicateHandler,
    #[error("worker concurrency must be between 1 and 64")]
    InvalidWorkerConfiguration,
    #[error("worker batch exceeds the configured concurrency limit")]
    TooManyWorkers,
    #[error("worker IDs must be unique within a batch")]
    DuplicateWorkerIdentity,
    #[error("lease tokens must be unique within a batch")]
    DuplicateLeaseToken,
    #[error("a worker thread panicked while executing an operation")]
    WorkerPanicked,
}

/// One registered handler and its installation-wide capability requirements.
struct HandlerEntry {
    required_capabilities: BTreeSet<String>,
    handler: Box<dyn OperationHandler>,
}

/// Runs one due operation per call; the host owns the event loop and lifecycle.
pub struct OperationSupervisor<'a> {
    queue: OperationQueue<'a>,
    config: SupervisorConfig,
    handlers: BTreeMap<String, HandlerEntry>,
}

impl<'a> OperationSupervisor<'a> {
    pub fn new(storage: &'a dyn Storage) -> Self {
        Self::with_config(storage, SupervisorConfig::default())
            .expect("the default supervisor configuration is valid")
    }

    pub fn with_config(
        storage: &'a dyn Storage,
        config: SupervisorConfig,
    ) -> Result<Self, SupervisorError> {
        // Revalidate even if a config value was constructed through a future
        // deserialization or FFI boundary.
        let config = SupervisorConfig::new(config.lease_duration_ms, config.max_retry_delay_ms)?;

        Ok(Self {
            queue: OperationQueue::new(storage),
            config,
            handlers: BTreeMap::new(),
        })
    }

    pub fn config(&self) -> SupervisorConfig {
        self.config
    }

    /// Register one exact operation kind. Duplicate names are rejected.
    pub fn register<H, C>(
        &mut self,
        kind: impl Into<String>,
        required_capabilities: C,
        handler: H,
    ) -> Result<(), SupervisorError>
    where
        H: OperationHandler + 'static,
        C: IntoIterator,
        C::Item: Into<String>,
    {
        self.register_boxed_many(std::iter::once((
            kind.into(),
            required_capabilities.into_iter().map(Into::into).collect(),
            Box::new(handler) as Box<dyn OperationHandler>,
        )))
    }

    /// Register a batch atomically. The complete set is validated before the
    /// supervisor changes, preventing partial module handler installation.
    pub fn register_boxed_many<I>(&mut self, registrations: I) -> Result<(), SupervisorError>
    where
        I: IntoIterator<Item = (String, Vec<String>, Box<dyn OperationHandler>)>,
    {
        let mut pending = BTreeMap::new();
        for (kind, capabilities, handler) in registrations {
            validate_identifier("operation kind", &kind)?;
            if self.handlers.contains_key(&kind) || pending.contains_key(&kind) {
                return Err(SupervisorError::DuplicateHandler);
            }

            let mut required = BTreeSet::new();
            for capability in capabilities {
                validate_identifier("required capability", &capability)?;
                required.insert(capability);
            }

            pending.insert(
                kind,
                HandlerEntry {
                    required_capabilities: required,
                    handler,
                },
            );
        }

        self.handlers.append(&mut pending);
        Ok(())
    }

    /// Claim and process at most one due operation in the supplied project scope.
    ///
    /// The grant must be built by a trusted host after authentication and
    /// authorization. The lease token must be generated by a CSPRNG and must
    /// not be reused for another claim.
    pub fn tick(&self, request: TickRequest<'_>) -> Result<TickOutcome, SupervisorError> {
        if request.shutdown.is_requested() {
            return Ok(TickOutcome::ShutdownRequested);
        }
        let claimed_at_ms = request.clock.now_ms();
        let eligible_kinds: Vec<String> = self
            .handlers
            .iter()
            .filter(|(kind, entry)| {
                request.grant.allows_kind(kind)
                    && entry
                        .required_capabilities
                        .iter()
                        .all(|capability| request.grant.has_capability(capability))
            })
            .map(|(kind, _)| kind.clone())
            .collect();

        if request.shutdown.is_requested() {
            return Ok(TickOutcome::ShutdownRequested);
        }

        let operation = match self.queue.claim_next_for_kinds(
            request.grant.scope(),
            request.worker_id,
            request.lease_token,
            claimed_at_ms,
            self.config.lease_duration_ms,
            &eligible_kinds,
        )? {
            Some(operation) => operation,
            None => return Ok(TickOutcome::Idle),
        };

        // The filtered queue API only returns a kind from this exact handler
        // registry and grant intersection, so the entry must still exist.
        let entry = self
            .handlers
            .get(operation.kind())
            .expect("filtered claim must match a registered eligible handler");

        let context = OperationContext::from_operation(&operation);
        let mut control = HandlerControl {
            queue: &self.queue,
            scope: operation.scope(),
            operation_id: operation.id(),
            worker_id: request.worker_id,
            lease_token: request.lease_token,
            clock: request.clock,
            shutdown: request.shutdown,
            lease_duration_ms: self.config.lease_duration_ms,
            heartbeat_interval_ms: (self.config.lease_duration_ms / 3).max(1),
            next_heartbeat_at_ms: claimed_at_ms
                .saturating_add((self.config.lease_duration_ms / 3).max(1)),
        };
        match entry.handler.execute(&context, &mut control) {
            Ok(result) => {
                let completed_at_ms = request.clock.now_ms();
                let completed = self.queue.complete(
                    operation.scope(),
                    operation.id(),
                    request.worker_id,
                    request.lease_token,
                    completed_at_ms,
                    result,
                )?;
                Ok(TickOutcome::Succeeded(completed))
            }
            Err(failure) => {
                if let Some(error) = failure.control_error {
                    return Err(SupervisorError::Operation(error));
                }
                let failed_at_ms = request.clock.now_ms();
                let message = safe_failure_message(&failure.message);
                let retry_at_ms = failure
                    .retry_after_ms
                    .map(|delay| {
                        delay
                            .max(MIN_LEASE_DURATION_MS)
                            .min(self.config.max_retry_delay_ms)
                    })
                    .and_then(|delay| failed_at_ms.checked_add(delay));

                let failed = self.queue.fail(FailureRequest {
                    scope: operation.scope().to_owned(),
                    id: operation.id().to_owned(),
                    worker_id: request.worker_id.to_owned(),
                    lease_token: request.lease_token.to_owned(),
                    now_ms: failed_at_ms,
                    error: message,
                    retry_at_ms,
                })?;

                if failed.status() == OperationStatus::Queued {
                    Ok(TickOutcome::RetryScheduled(failed))
                } else {
                    Ok(TickOutcome::Failed(failed))
                }
            }
        }
    }
}

fn validate_identifier(field: &'static str, value: &str) -> Result<(), SupervisorError> {
    if value.is_empty()
        || value.len() > 128
        || !value.is_ascii()
        || value.bytes().any(|byte| {
            !byte.is_ascii_lowercase()
                && !byte.is_ascii_digit()
                && !matches!(byte, b'.' | b'_' | b'-')
        })
    {
        return Err(SupervisorError::InvalidIdentifier(field));
    }
    Ok(())
}

fn safe_failure_message(message: &str) -> String {
    if !message.is_empty()
        && message.len() <= 1_024
        && message.is_ascii()
        && !message.chars().any(char::is_control)
    {
        message.to_owned()
    } else {
        "handler returned an invalid failure message".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{
            Arc, Barrier, Mutex, MutexGuard,
            atomic::{AtomicU64, AtomicUsize, Ordering},
        },
    };

    use super::*;
    use otya_engine_contracts::CapabilityId;
    use otya_engine_core::{
        MAX_STORAGE_SCAN_LIMIT, StorageEntry, StorageError, StorageTransaction,
    };
    use otya_engine_operations::EnqueueRequest;

    type Entries = BTreeMap<(String, Vec<u8>), Vec<u8>>;

    #[derive(Default)]
    struct MemoryStore {
        entries: Mutex<Entries>,
    }

    impl Storage for MemoryStore {
        fn begin(&self) -> Result<Box<dyn StorageTransaction + '_>, StorageError> {
            let guard = self.entries.lock().map_err(|_| {
                StorageError::Backend("memory storage lock was poisoned".to_owned())
            })?;
            let working = guard.clone();
            Ok(Box::new(MemoryTransaction { guard, working }))
        }

        fn health_check(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    struct MemoryTransaction<'a> {
        guard: MutexGuard<'a, Entries>,
        working: Entries,
    }

    impl StorageTransaction for MemoryTransaction<'_> {
        fn get(&mut self, namespace: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StorageError> {
            Ok(self
                .working
                .get(&(namespace.to_owned(), key.to_vec()))
                .cloned())
        }

        fn put(&mut self, namespace: &str, key: &[u8], value: &[u8]) -> Result<(), StorageError> {
            if key.len() > otya_engine_core::MAX_STORAGE_KEY_BYTES {
                return Err(StorageError::KeyTooLarge);
            }
            if value.len() > otya_engine_core::MAX_STORAGE_VALUE_BYTES {
                return Err(StorageError::ValueTooLarge);
            }
            self.working
                .insert((namespace.to_owned(), key.to_vec()), value.to_vec());
            Ok(())
        }

        fn delete(&mut self, namespace: &str, key: &[u8]) -> Result<bool, StorageError> {
            Ok(self
                .working
                .remove(&(namespace.to_owned(), key.to_vec()))
                .is_some())
        }

        fn scan_prefix(
            &mut self,
            namespace: &str,
            prefix: &[u8],
            limit: usize,
        ) -> Result<Vec<StorageEntry>, StorageError> {
            if !(1..=MAX_STORAGE_SCAN_LIMIT).contains(&limit) {
                return Err(StorageError::InvalidScanLimit);
            }

            Ok(self
                .working
                .iter()
                .filter(|((entry_namespace, key), _)| {
                    entry_namespace.as_str() == namespace && key.starts_with(prefix)
                })
                .take(limit)
                .map(|((_, key), value)| StorageEntry {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect())
        }

        fn commit(mut self: Box<Self>) -> Result<(), StorageError> {
            *self.guard = std::mem::take(&mut self.working);
            Ok(())
        }
    }

    const LEASE_TOKEN: &str = "0123456789abcdef0123456789abcdef";
    const LEASE_TOKEN_TWO: &str = "abcdef0123456789abcdef0123456789";

    fn enqueue(store: &MemoryStore, id: &str, kind: &str) {
        OperationQueue::new(store)
            .enqueue(
                EnqueueRequest {
                    id: id.to_owned(),
                    scope: "project.demo".to_owned(),
                    kind: kind.to_owned(),
                    idempotency_key: format!("request-{id}"),
                    payload: serde_json::json!({"message": "hello"}),
                    available_at_ms: 0,
                    max_attempts: 3,
                },
                10,
            )
            .expect("operation should enqueue");
    }

    fn grant(kinds: &[&str], capabilities: &[&str]) -> ExecutionGrant {
        ExecutionGrant::new(
            "project.demo",
            kinds.iter().copied(),
            capabilities.iter().copied(),
        )
        .expect("execution grant should be valid")
    }

    #[derive(Clone, Default)]
    struct TestClock(Arc<AtomicU64>);

    impl TestClock {
        fn new(now_ms: u64) -> Self {
            Self(Arc::new(AtomicU64::new(now_ms)))
        }

        fn set(&self, now_ms: u64) {
            self.0.store(now_ms, Ordering::SeqCst);
        }
    }

    impl SupervisorClock for TestClock {
        fn now_ms(&self) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn request_with_token<'a>(
        grant: &'a ExecutionGrant,
        clock: &'a TestClock,
        lease_token: &'a str,
    ) -> TickRequest<'a> {
        TickRequest {
            grant,
            worker_id: "worker-one",
            lease_token,
            clock,
            shutdown: ShutdownHandle::default(),
        }
    }

    fn request<'a>(grant: &'a ExecutionGrant, clock: &'a TestClock) -> TickRequest<'a> {
        request_with_token(grant, clock, LEASE_TOKEN)
    }

    struct EchoHandler;

    impl OperationHandler for EchoHandler {
        fn execute(
            &self,
            operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            Ok(serde_json::json!({
                "operation_id": operation.id(),
                "attempt": operation.attempt(),
                "payload": operation.payload(),
            }))
        }
    }

    struct RetryHandler;

    impl OperationHandler for RetryHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            Err(HandlerFailure::retry_after(
                "temporary local failure",
                5_000,
            ))
        }
    }

    #[test]
    fn supervisor_dispatches_registered_handler_and_records_success() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.echo");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
            .expect("handler should register");

        let allowed = grant(&["demo.echo"], &[]);
        let clock = TestClock::new(100);
        let outcome = supervisor
            .tick(request(&allowed, &clock))
            .expect("tick should succeed");

        let TickOutcome::Succeeded(operation) = outcome else {
            panic!("operation should succeed");
        };
        assert_eq!(operation.status(), OperationStatus::Succeeded);
        assert_eq!(
            operation.result(),
            Some(&serde_json::json!({
                "operation_id": "job-1",
                "attempt": 1,
                "payload": {"message": "hello"},
            }))
        );
    }

    #[test]
    fn supervisor_leaves_ungranted_work_queued_for_an_eligible_worker() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.echo");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
            .expect("handler should register");

        let denied = grant(&["demo.other"], &[]);
        let clock = TestClock::new(100);
        assert_eq!(
            supervisor.tick(request(&denied, &clock)).unwrap(),
            TickOutcome::Idle
        );

        let untouched = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(untouched.status(), OperationStatus::Queued);
        assert_eq!(untouched.attempts(), 0);

        clock.set(200);
        let authorized = grant(&["demo.echo"], &[]);
        let outcome = supervisor
            .tick(request(&authorized, &clock))
            .expect("authorized worker should claim the job");
        let TickOutcome::Succeeded(operation) = outcome else {
            panic!("eligible worker should execute the queued job");
        };
        assert_eq!(operation.status(), OperationStatus::Succeeded);
    }

    #[test]
    fn supervisor_does_not_claim_work_without_required_capabilities() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.admin");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.admin", ["demo.records.write"], EchoHandler)
            .expect("handler should register");

        let denied = grant(&["demo.admin"], &[]);
        let clock = TestClock::new(100);
        assert_eq!(
            supervisor.tick(request(&denied, &clock)).unwrap(),
            TickOutcome::Idle
        );

        let untouched = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(untouched.status(), OperationStatus::Queued);
        assert_eq!(untouched.attempts(), 0);

        clock.set(200);
        let authorized = grant(&["demo.admin"], &["demo.records.write"]);
        let outcome = supervisor
            .tick(request(&authorized, &clock))
            .expect("grant with required capability should dispatch");
        assert!(matches!(outcome, TickOutcome::Succeeded(_)));
    }

    #[test]
    fn supervisor_records_retryable_handler_failures() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.retry");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.retry", std::iter::empty::<String>(), RetryHandler)
            .expect("handler should register");

        let allowed = grant(&["demo.retry"], &[]);
        let clock = TestClock::new(100);
        let outcome = supervisor
            .tick(request(&allowed, &clock))
            .expect("retry should be recorded");

        let TickOutcome::RetryScheduled(operation) = outcome else {
            panic!("operation should be queued for retry");
        };
        assert_eq!(operation.status(), OperationStatus::Queued);
        assert_eq!(operation.available_at_ms(), 5_100);
        assert_eq!(operation.last_error(), Some("temporary local failure"));
    }

    #[test]
    fn missing_handler_does_not_consume_or_fail_queued_work() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.missing");

        let empty_supervisor = OperationSupervisor::new(&store);
        let allowed = grant(&["demo.missing"], &[]);
        let clock = TestClock::new(100);
        assert_eq!(
            empty_supervisor.tick(request(&allowed, &clock)).unwrap(),
            TickOutcome::Idle
        );

        let untouched = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(untouched.status(), OperationStatus::Queued);
        assert_eq!(untouched.attempts(), 0);

        clock.set(200);
        let mut capable_supervisor = OperationSupervisor::new(&store);
        capable_supervisor
            .register("demo.missing", std::iter::empty::<String>(), EchoHandler)
            .expect("handler should register");
        assert!(matches!(
            capable_supervisor.tick(request(&allowed, &clock)).unwrap(),
            TickOutcome::Succeeded(_)
        ));
    }

    struct DelayedRetryHandler {
        clock: TestClock,
    }

    impl OperationHandler for DelayedRetryHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            self.clock.set(250);
            Err(HandlerFailure::retry_after(
                "delayed transient failure",
                5_000,
            ))
        }
    }

    #[test]
    fn retry_time_is_based_on_the_handler_failure_timestamp() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.delayed-retry");
        let clock = TestClock::new(100);

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register(
                "demo.delayed-retry",
                std::iter::empty::<String>(),
                DelayedRetryHandler {
                    clock: clock.clone(),
                },
            )
            .expect("handler should register");

        let allowed = grant(&["demo.delayed-retry"], &[]);
        let outcome = supervisor
            .tick(request(&allowed, &clock))
            .expect("failure should schedule a retry");

        let TickOutcome::RetryScheduled(operation) = outcome else {
            panic!("operation should be queued for retry");
        };
        assert_eq!(operation.available_at_ms(), 5_250);
    }

    struct ExpiresFirstRun {
        clock: TestClock,
        calls: AtomicU64,
    }

    impl OperationHandler for ExpiresFirstRun {
        fn execute(
            &self,
            _operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                self.clock.set(30_100);
            }
            Ok(serde_json::json!({"ok": true}))
        }
    }

    #[test]
    fn completion_uses_fresh_time_and_rejects_an_expired_lease() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.expire");
        let clock = TestClock::new(100);

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register(
                "demo.expire",
                std::iter::empty::<String>(),
                ExpiresFirstRun {
                    clock: clock.clone(),
                    calls: AtomicU64::new(0),
                },
            )
            .expect("handler should register");

        let allowed = grant(&["demo.expire"], &[]);
        let first = supervisor.tick(request(&allowed, &clock));
        assert!(matches!(
            first,
            Err(SupervisorError::Operation(OperationError::LeaseExpired))
        ));

        let still_leased = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(still_leased.status(), OperationStatus::Running);
        assert_eq!(still_leased.attempts(), 1);

        clock.set(30_101);
        let recovered = supervisor
            .tick(request_with_token(&allowed, &clock, LEASE_TOKEN_TWO))
            .expect("expired operation should be recovered and retried");
        assert!(matches!(recovered, TickOutcome::Succeeded(_)));
    }

    #[test]
    fn supervisor_returns_idle_when_no_operation_is_due() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.echo");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
            .expect("handler should register");

        let allowed = grant(&["demo.echo"], &[]);
        let clock = TestClock::new(100);
        assert_eq!(
            supervisor.tick(request(&allowed, &clock)).unwrap(),
            TickOutcome::Succeeded(
                OperationQueue::new(&store)
                    .get("project.demo", "job-1")
                    .unwrap()
                    .unwrap()
            )
        );
        clock.set(200);
        assert_eq!(
            supervisor.tick(request(&allowed, &clock)).unwrap(),
            TickOutcome::Idle
        );
    }

    struct HeartbeatHandler {
        clock: TestClock,
    }

    impl OperationHandler for HeartbeatHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            self.clock.set(20_000);
            assert_eq!(control.checkpoint()?, CheckpointStatus::Continue);
            self.clock.set(40_000);
            Ok(serde_json::json!({"heartbeat": "renewed"}))
        }
    }

    #[test]
    fn cooperative_checkpoint_renews_lease_during_long_handler() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.heartbeat");
        let clock = TestClock::new(100);

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register(
                "demo.heartbeat",
                std::iter::empty::<String>(),
                HeartbeatHandler {
                    clock: clock.clone(),
                },
            )
            .expect("handler should register");

        let allowed = grant(&["demo.heartbeat"], &[]);
        let result = supervisor
            .tick(request(&allowed, &clock))
            .expect("renewed operation should complete after its original lease window");
        let TickOutcome::Succeeded(operation) = result else {
            panic!("heartbeat handler should succeed");
        };
        assert_eq!(operation.status(), OperationStatus::Succeeded);
        assert_eq!(operation.updated_at_ms(), 40_000);
    }

    struct ConcurrentHandler {
        barrier: Arc<Barrier>,
        active: Arc<AtomicUsize>,
        peak: Arc<AtomicUsize>,
    }

    impl OperationHandler for ConcurrentHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            self.barrier.wait();
            self.active.fetch_sub(1, Ordering::SeqCst);
            Ok(serde_json::json!({"concurrent": true}))
        }
    }

    #[test]
    fn worker_runner_runs_only_the_configured_number_of_slots_concurrently() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.concurrent");
        enqueue(&store, "job-2", "demo.concurrent");

        let barrier = Arc::new(Barrier::new(2));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register(
                "demo.concurrent",
                std::iter::empty::<String>(),
                ConcurrentHandler {
                    barrier: barrier.clone(),
                    active: active.clone(),
                    peak: peak.clone(),
                },
            )
            .expect("handler should register");

        let runner = WorkerRunner::new(WorkerRunnerConfig::new(2).unwrap());
        let workers = [
            WorkerLease {
                worker_id: "worker-a",
                lease_token: LEASE_TOKEN,
            },
            WorkerLease {
                worker_id: "worker-b",
                lease_token: LEASE_TOKEN_TWO,
            },
        ];
        let clock = TestClock::new(100);
        let allowed = grant(&["demo.concurrent"], &[]);
        let report = runner
            .run_batch(&supervisor, &allowed, &clock, &workers)
            .expect("bounded batch should run");

        assert_eq!(report.results().len(), 2);
        assert_eq!(report.skipped_workers(), 0);
        assert!(!report.shutdown_requested());
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert!(
            report
                .results()
                .iter()
                .all(|result| matches!(result.outcome(), Ok(TickOutcome::Succeeded(_))))
        );
    }

    struct StopDuringHandler {
        shutdown: ShutdownHandle,
    }

    impl OperationHandler for StopDuringHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            control: &mut HandlerControl<'_, '_>,
        ) -> Result<Value, HandlerFailure> {
            self.shutdown.request_shutdown();
            assert_eq!(control.checkpoint()?, CheckpointStatus::ShutdownRequested);
            Err(HandlerFailure::retry_after(
                "worker is shutting down",
                1_000,
            ))
        }
    }

    #[test]
    fn worker_runner_stops_cooperatively_and_requeues_in_flight_work() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.stop");
        let runner = WorkerRunner::new(WorkerRunnerConfig::new(2).unwrap());
        let shutdown = runner.shutdown_handle();

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register(
                "demo.stop",
                std::iter::empty::<String>(),
                StopDuringHandler {
                    shutdown: shutdown.clone(),
                },
            )
            .expect("handler should register");

        let workers = [WorkerLease {
            worker_id: "worker-stop",
            lease_token: LEASE_TOKEN,
        }];
        let clock = TestClock::new(100);
        let allowed = grant(&["demo.stop"], &[]);
        let report = runner
            .run_batch(&supervisor, &allowed, &clock, &workers)
            .expect("worker batch should stop cleanly");

        assert!(report.shutdown_requested());
        assert_eq!(report.results().len(), 1);
        assert!(matches!(
            report.results()[0].outcome(),
            Ok(TickOutcome::RetryScheduled(_))
        ));

        let queued = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(queued.status(), OperationStatus::Queued);
        assert_eq!(queued.attempts(), 1);

        let next_batch = runner
            .run_batch(&supervisor, &allowed, &clock, &workers)
            .expect("stopped runner should decline another batch");
        assert!(next_batch.results().is_empty());
        assert_eq!(next_batch.skipped_workers(), 1);
    }

    #[test]
    fn worker_runner_enforces_batch_bounds_and_unique_credentials() {
        let store = MemoryStore::default();
        let supervisor = OperationSupervisor::new(&store);
        let runner = WorkerRunner::new(WorkerRunnerConfig::new(1).unwrap());
        let allowed = grant(&["demo.echo"], &[]);
        let clock = TestClock::new(100);

        let two_workers = [
            WorkerLease {
                worker_id: "worker-a",
                lease_token: LEASE_TOKEN,
            },
            WorkerLease {
                worker_id: "worker-b",
                lease_token: LEASE_TOKEN_TWO,
            },
        ];
        assert_eq!(
            runner
                .run_batch(&supervisor, &allowed, &clock, &two_workers)
                .unwrap_err(),
            SupervisorError::TooManyWorkers
        );

        let duplicate_tokens = [
            WorkerLease {
                worker_id: "worker-a",
                lease_token: LEASE_TOKEN,
            },
            WorkerLease {
                worker_id: "worker-b",
                lease_token: LEASE_TOKEN,
            },
        ];
        let parallel_runner = WorkerRunner::new(WorkerRunnerConfig::new(2).unwrap());
        assert_eq!(
            parallel_runner
                .run_batch(&supervisor, &allowed, &clock, &duplicate_tokens)
                .unwrap_err(),
            SupervisorError::DuplicateLeaseToken
        );
    }

    #[test]
    fn shutdown_requested_before_a_batch_prevents_all_new_claims() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.echo");
        let supervisor = OperationSupervisor::new(&store);
        let runner = WorkerRunner::new(WorkerRunnerConfig::new(2).unwrap());
        runner.shutdown_handle().request_shutdown();

        let workers = [WorkerLease {
            worker_id: "worker-a",
            lease_token: LEASE_TOKEN,
        }];
        let allowed = grant(&["demo.echo"], &[]);
        let clock = TestClock::new(100);
        let report = runner
            .run_batch(&supervisor, &allowed, &clock, &workers)
            .unwrap();

        assert!(report.shutdown_requested());
        assert_eq!(report.skipped_workers(), 1);
        assert!(report.results().is_empty());

        let queued = OperationQueue::new(&store)
            .get("project.demo", "job-1")
            .unwrap()
            .unwrap();
        assert_eq!(queued.status(), OperationStatus::Queued);
        assert_eq!(queued.attempts(), 0);
    }

    #[test]
    fn invalid_grants_and_duplicate_handlers_are_rejected() {
        assert!(
            ExecutionGrant::new("Project.Demo", ["demo.echo"], std::iter::empty::<String>())
                .is_err()
        );

        let store = MemoryStore::default();
        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
            .expect("first handler should register");
        assert_eq!(
            supervisor
                .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
                .unwrap_err(),
            SupervisorError::DuplicateHandler
        );
    }
}
