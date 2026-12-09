#![forbid(unsafe_code)]

//! A transport-neutral, installation-local supervisor for durable operations.
//!
//! The supervisor claims one due operation, checks a trusted project grant,
//! dispatches only to an explicitly registered handler, and records the
//! handler's result or retryable failure. It does not create threads, run a
//! polling loop, start a network listener, resolve secrets, or contact providers.
//!
//! The caller is a trusted host component. It must authenticate the operator
//! or service principal before constructing ExecutionGrant, generate lease
//! tokens from a cryptographically secure random source, and provide a
//! trustworthy clock. Never construct grants directly from HTTP request data.

use std::collections::{BTreeMap, BTreeSet};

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
            validate_identifier("capability", &capability)?;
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandlerFailure {
    message: String,
    retry_after_ms: Option<u64>,
}

impl HandlerFailure {
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry_after_ms: None,
        }
    }

    pub fn retry_after(message: impl Into<String>, delay_ms: u64) -> Self {
        Self {
            message: message.into(),
            retry_after_ms: Some(delay_ms),
        }
    }
}

/// Implement this for a bounded unit of local application work.
///
/// Handlers must be deterministic about their own side effects and use the
/// provider or downstream system's idempotency mechanism where available.
/// The supervisor does not claim exactly-once external execution.
pub trait OperationHandler: Send + Sync {
    fn execute(&self, operation: &OperationContext) -> Result<Value, HandlerFailure>;
}

/// The one item of work observed by a single supervisor poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TickOutcome {
    Idle,
    Succeeded(Operation),
    RetryScheduled(Operation),
    Failed(Operation),
    Rejected {
        operation: Operation,
        reason: RejectionReason,
    },
}

/// Fail-closed reasons a claimed operation was not dispatched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectionReason {
    KindNotAllowed,
    HandlerNotRegistered,
    CapabilityNotGranted,
}

/// Parameters supplied by the authenticated local host for one poll.
#[derive(Clone, Copy, Debug)]
pub struct TickRequest<'a> {
    pub grant: &'a ExecutionGrant,
    pub worker_id: &'a str,
    pub lease_token: &'a str,
    pub now_ms: u64,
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
        let kind = kind.into();
        validate_identifier("operation kind", &kind)?;

        let mut required = BTreeSet::new();
        for capability in required_capabilities {
            let capability = capability.into();
            validate_identifier("required capability", &capability)?;
            required.insert(capability);
        }

        if self.handlers.contains_key(&kind) {
            return Err(SupervisorError::DuplicateHandler);
        }

        self.handlers.insert(
            kind,
            HandlerEntry {
                required_capabilities: required,
                handler: Box::new(handler),
            },
        );
        Ok(())
    }

    /// Claim and process at most one due operation in the supplied project scope.
    ///
    /// The grant must be built by a trusted host after authentication and
    /// authorization. The lease token must be generated by a CSPRNG and must
    /// not be reused for another claim.
    pub fn tick(&self, request: TickRequest<'_>) -> Result<TickOutcome, SupervisorError> {
        let operation = match self.queue.claim_next(
            request.grant.scope(),
            request.worker_id,
            request.lease_token,
            request.now_ms,
            self.config.lease_duration_ms,
        )? {
            Some(operation) => operation,
            None => return Ok(TickOutcome::Idle),
        };

        if !request.grant.allows_kind(operation.kind()) {
            return self.reject(
                &operation,
                request,
                RejectionReason::KindNotAllowed,
                "operation kind is not allowed for this project",
            );
        }

        let Some(entry) = self.handlers.get(operation.kind()) else {
            return self.reject(
                &operation,
                request,
                RejectionReason::HandlerNotRegistered,
                "no operation handler is registered for this kind",
            );
        };

        if entry
            .required_capabilities
            .iter()
            .any(|capability| !request.grant.has_capability(capability))
        {
            return self.reject(
                &operation,
                request,
                RejectionReason::CapabilityNotGranted,
                "required operation capability was not granted",
            );
        }

        let context = OperationContext::from_operation(&operation);
        match entry.handler.execute(&context) {
            Ok(result) => {
                let completed = self.queue.complete(
                    operation.scope(),
                    operation.id(),
                    request.worker_id,
                    request.lease_token,
                    request.now_ms,
                    result,
                )?;
                Ok(TickOutcome::Succeeded(completed))
            }
            Err(failure) => {
                let message = safe_failure_message(&failure.message);
                let retry_at_ms = failure
                    .retry_after_ms
                    .map(|delay| {
                        delay
                            .max(MIN_LEASE_DURATION_MS)
                            .min(self.config.max_retry_delay_ms)
                    })
                    .and_then(|delay| request.now_ms.checked_add(delay));

                let failed = self.queue.fail(FailureRequest {
                    scope: operation.scope().to_owned(),
                    id: operation.id().to_owned(),
                    worker_id: request.worker_id.to_owned(),
                    lease_token: request.lease_token.to_owned(),
                    now_ms: request.now_ms,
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

    fn reject(
        &self,
        operation: &Operation,
        request: TickRequest<'_>,
        reason: RejectionReason,
        message: &str,
    ) -> Result<TickOutcome, SupervisorError> {
        let failed = self.queue.fail(FailureRequest {
            scope: operation.scope().to_owned(),
            id: operation.id().to_owned(),
            worker_id: request.worker_id.to_owned(),
            lease_token: request.lease_token.to_owned(),
            now_ms: request.now_ms,
            error: message.to_owned(),
            retry_at_ms: None,
        })?;

        Ok(TickOutcome::Rejected {
            operation: failed,
            reason,
        })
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
        sync::{Mutex, MutexGuard},
    };

    use super::*;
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

    fn request<'a>(grant: &'a ExecutionGrant, now_ms: u64) -> TickRequest<'a> {
        TickRequest {
            grant,
            worker_id: "worker-one",
            lease_token: LEASE_TOKEN,
            now_ms,
        }
    }

    struct EchoHandler;

    impl OperationHandler for EchoHandler {
        fn execute(&self, operation: &OperationContext) -> Result<Value, HandlerFailure> {
            Ok(serde_json::json!({
                "operation_id": operation.id(),
                "attempt": operation.attempt(),
                "payload": operation.payload(),
            }))
        }
    }

    struct RetryHandler;

    impl OperationHandler for RetryHandler {
        fn execute(&self, _operation: &OperationContext) -> Result<Value, HandlerFailure> {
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
        let outcome = supervisor
            .tick(request(&allowed, 100))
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
    fn supervisor_rejects_a_kind_not_granted_to_the_project() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.echo");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.echo", std::iter::empty::<String>(), EchoHandler)
            .expect("handler should register");

        let denied = grant(&["demo.other"], &[]);
        let outcome = supervisor
            .tick(request(&denied, 100))
            .expect("rejection should be recorded");

        let TickOutcome::Rejected { operation, reason } = outcome else {
            panic!("operation should be rejected");
        };
        assert_eq!(reason, RejectionReason::KindNotAllowed);
        assert_eq!(operation.status(), OperationStatus::Failed);
        assert_eq!(
            operation.last_error(),
            Some("operation kind is not allowed for this project")
        );
    }

    #[test]
    fn supervisor_checks_handler_capabilities_before_dispatch() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.admin");

        let mut supervisor = OperationSupervisor::new(&store);
        supervisor
            .register("demo.admin", ["demo.records.write"], EchoHandler)
            .expect("handler should register");

        let denied = grant(&["demo.admin"], &[]);
        let outcome = supervisor
            .tick(request(&denied, 100))
            .expect("rejection should be recorded");

        let TickOutcome::Rejected { operation, reason } = outcome else {
            panic!("operation should be rejected");
        };
        assert_eq!(reason, RejectionReason::CapabilityNotGranted);
        assert_eq!(operation.status(), OperationStatus::Failed);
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
        let outcome = supervisor
            .tick(request(&allowed, 100))
            .expect("retry should be recorded");

        let TickOutcome::RetryScheduled(operation) = outcome else {
            panic!("operation should be queued for retry");
        };
        assert_eq!(operation.status(), OperationStatus::Queued);
        assert_eq!(operation.available_at_ms(), 5_100);
        assert_eq!(operation.last_error(), Some("temporary local failure"));
    }

    #[test]
    fn supervisor_fails_closed_when_no_handler_is_registered() {
        let store = MemoryStore::default();
        enqueue(&store, "job-1", "demo.missing");

        let supervisor = OperationSupervisor::new(&store);
        let allowed = grant(&["demo.missing"], &[]);
        let outcome = supervisor
            .tick(request(&allowed, 100))
            .expect("missing handler should be recorded");

        let TickOutcome::Rejected { operation, reason } = outcome else {
            panic!("operation should be rejected");
        };
        assert_eq!(reason, RejectionReason::HandlerNotRegistered);
        assert_eq!(operation.status(), OperationStatus::Failed);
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
        assert_eq!(
            supervisor.tick(request(&allowed, 100)).unwrap(),
            TickOutcome::Succeeded(
                OperationQueue::new(&store)
                    .get("project.demo", "job-1")
                    .unwrap()
                    .unwrap()
            )
        );
        assert_eq!(
            supervisor.tick(request(&allowed, 200)).unwrap(),
            TickOutcome::Idle
        );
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
