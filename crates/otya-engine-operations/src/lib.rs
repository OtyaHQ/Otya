#![forbid(unsafe_code)]

//! Durable, installation-local operations for Otya Engine.
//!
//! This crate provides a storage-backed operation journal with idempotent
//! enqueue, time-ordered and kind-filtered claiming, expiring worker leases,
//! retries and terminal states. It deliberately does not spawn workers or
//! execute jobs.
//! A trusted host supervisor supplies the clock and cryptographically random
//! lease tokens, then invokes application handlers.
//!
//! Never place raw passwords, API keys, payment data or other secrets in an
//! operation payload. Store a reference to an operator-controlled secret
//! instead. The lease token is hashed before it is persisted.

use std::collections::BTreeSet;

use otya_engine_core::{MAX_STORAGE_SCAN_LIMIT, Storage, StorageError, StorageTransaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

const STORAGE_NAMESPACE: &str = "otya.operations.v1";
const MAX_SCOPE_BYTES: usize = 64;
const MAX_ID_BYTES: usize = 64;
const MAX_KIND_BYTES: usize = 96;
const MAX_IDEMPOTENCY_KEY_BYTES: usize = 128;
const MAX_WORKER_ID_BYTES: usize = 64;
const MIN_LEASE_TOKEN_BYTES: usize = 32;
const MAX_LEASE_TOKEN_BYTES: usize = 128;
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const MAX_RESULT_BYTES: usize = 256 * 1024;
const MAX_ERROR_BYTES: usize = 1_024;
const MAX_ATTEMPTS: u32 = 32;
const MIN_LEASE_DURATION_MS: u64 = 1_000;
const MAX_LEASE_DURATION_MS: u64 = 24 * 60 * 60 * 1_000;

const OPERATION_PREFIX: &str = "op/";
const IDEMPOTENCY_PREFIX: &str = "idem/";
const READY_PREFIX: &str = "ready/";
const READY_KIND_PREFIX: &str = "ready-kind/";
const LEASE_PREFIX: &str = "lease/";

/// The state of one durable operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// An operation snapshot safe to return to a host or application.
///
/// The persisted lease-token digest is intentionally never exposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    id: String,
    scope: String,
    kind: String,
    status: OperationStatus,
    payload: Value,
    created_at_ms: u64,
    updated_at_ms: u64,
    available_at_ms: u64,
    attempts: u32,
    max_attempts: u32,
    lease_worker_id: Option<String>,
    lease_expires_at_ms: Option<u64>,
    result: Option<Value>,
    last_error: Option<String>,
}

impl Operation {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The project or module scope that owns this operation.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn status(&self) -> OperationStatus {
        self.status
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }

    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }

    pub fn updated_at_ms(&self) -> u64 {
        self.updated_at_ms
    }

    pub fn available_at_ms(&self) -> u64 {
        self.available_at_ms
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    pub fn lease_worker_id(&self) -> Option<&str> {
        self.lease_worker_id.as_deref()
    }

    pub fn lease_expires_at_ms(&self) -> Option<u64> {
        self.lease_expires_at_ms
    }

    pub fn result(&self) -> Option<&Value> {
        self.result.as_ref()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

/// A new operation request.
///
/// The caller supplies a stable operation ID and idempotency key. Repeating
/// the same scope, idempotency key, kind and payload returns the original
/// operation instead of creating duplicate work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnqueueRequest {
    pub id: String,
    pub scope: String,
    pub kind: String,
    pub idempotency_key: String,
    pub payload: Value,
    pub available_at_ms: u64,
    pub max_attempts: u32,
}

/// Result of enqueueing an operation. The inserted flag is false for an
/// idempotent replay, where operation is the existing record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnqueueOutcome {
    pub operation: Operation,
    pub inserted: bool,
}

/// Inputs required to finish a leased operation as failed or schedule a retry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureRequest {
    pub scope: String,
    pub id: String,
    pub worker_id: String,
    pub lease_token: String,
    pub now_ms: u64,
    pub error: String,
    pub retry_at_ms: Option<u64>,
}

/// Durable operation journal backed by the Engine's storage contract.
///
/// The supplied Storage implementation must provide atomic transactions.
/// The SQLite adapter does so with an immediate write transaction.
pub struct OperationQueue<'a> {
    storage: &'a dyn Storage,
}

impl<'a> OperationQueue<'a> {
    pub fn new(storage: &'a dyn Storage) -> Self {
        Self { storage }
    }

    /// Create an operation or return the matching idempotent submission.
    pub fn enqueue(
        &self,
        request: EnqueueRequest,
        now_ms: u64,
    ) -> Result<EnqueueOutcome, OperationError> {
        validate_component("scope", &request.scope, MAX_SCOPE_BYTES, true)?;
        validate_component("operation ID", &request.id, MAX_ID_BYTES, false)?;
        validate_component("operation kind", &request.kind, MAX_KIND_BYTES, true)?;
        validate_component(
            "idempotency key",
            &request.idempotency_key,
            MAX_IDEMPOTENCY_KEY_BYTES,
            false,
        )?;
        validate_json_size(
            &request.payload,
            MAX_PAYLOAD_BYTES,
            OperationError::PayloadTooLarge,
        )?;

        if !(1..=MAX_ATTEMPTS).contains(&request.max_attempts) {
            return Err(OperationError::InvalidField("max_attempts"));
        }

        let mut transaction = self.storage.begin()?;
        let idempotency_key = idempotency_storage_key(&request.scope, &request.idempotency_key);

        if let Some(existing_id) = transaction.get(STORAGE_NAMESPACE, &idempotency_key)? {
            let existing_id =
                String::from_utf8(existing_id).map_err(|_| OperationError::CorruptRecord)?;
            let existing = load_required(&mut *transaction, &request.scope, &existing_id)?;

            if existing.idempotency_key != request.idempotency_key {
                return Err(OperationError::CorruptRecord);
            }
            if existing.kind != request.kind || existing.payload != request.payload {
                return Err(OperationError::IdempotencyConflict);
            }

            let operation = snapshot(&existing);
            transaction.commit()?;
            return Ok(EnqueueOutcome {
                operation,
                inserted: false,
            });
        }

        let operation_key = operation_storage_key(&request.scope, &request.id);
        if transaction
            .get(STORAGE_NAMESPACE, &operation_key)?
            .is_some()
        {
            return Err(OperationError::OperationIdConflict);
        }

        let record = StoredOperation {
            id: request.id.clone(),
            scope: request.scope.clone(),
            kind: request.kind,
            idempotency_key: request.idempotency_key,
            payload: request.payload,
            status: OperationStatus::Queued,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            available_at_ms: request.available_at_ms,
            attempts: 0,
            max_attempts: request.max_attempts,
            lease: None,
            result: None,
            last_error: None,
        };

        put_record(&mut *transaction, &record)?;
        transaction.put(STORAGE_NAMESPACE, &idempotency_key, request.id.as_bytes())?;
        transaction.put(
            STORAGE_NAMESPACE,
            &ready_storage_key(&record.scope, record.available_at_ms, &record.id),
            b"1",
        )?;
        transaction.put(
            STORAGE_NAMESPACE,
            &ready_kind_storage_key(
                &record.scope,
                &record.kind,
                record.available_at_ms,
                &record.id,
            ),
            b"1",
        )?;

        let operation = snapshot(&record);
        transaction.commit()?;

        Ok(EnqueueOutcome {
            operation,
            inserted: true,
        })
    }

    /// Read one operation in a project scope.
    pub fn get(&self, scope: &str, id: &str) -> Result<Option<Operation>, OperationError> {
        validate_scope_and_id(scope, id)?;

        let mut transaction = self.storage.begin()?;
        let record = load_optional(&mut *transaction, scope, id)?;
        transaction.commit()?;
        Ok(record.as_ref().map(snapshot))
    }

    /// Claim the earliest due operation in a scope.
    ///
    /// The caller must provide a cryptographically random lease token of at
    /// least 32 URL-safe ASCII characters. The same token is supplied to
    /// renew, complete or fail. Only its SHA-256 digest is stored.
    ///
    /// Expired leases are recovered in the same atomic transaction. A task
    /// that exhausted its attempts is marked failed instead of being retried.
    pub fn claim_next(
        &self,
        scope: &str,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        lease_duration_ms: u64,
    ) -> Result<Option<Operation>, OperationError> {
        validate_component("scope", scope, MAX_SCOPE_BYTES, true)?;
        validate_component("worker ID", worker_id, MAX_WORKER_ID_BYTES, false)?;
        let token_digest = validate_lease_token(lease_token)?;
        validate_lease_duration(lease_duration_ms)?;
        let expires_at_ms = now_ms
            .checked_add(lease_duration_ms)
            .ok_or(OperationError::TimestampOverflow)?;

        let mut transaction = self.storage.begin()?;
        recover_expired_leases(&mut *transaction, scope, now_ms)?;

        let ready_prefix = scoped_index_prefix(READY_PREFIX, scope);
        let entries =
            transaction.scan_prefix(STORAGE_NAMESPACE, &ready_prefix, MAX_STORAGE_SCAN_LIMIT)?;

        let mut claimed = None;

        for entry in entries {
            let (available_at_ms, id) = parse_index_key(&entry.key, &ready_prefix)?;
            if available_at_ms > now_ms {
                break;
            }

            let mut record = load_required(&mut *transaction, scope, id)?;
            if record.status != OperationStatus::Queued || record.available_at_ms != available_at_ms
            {
                // Remove an obsolete index entry without changing the record.
                transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
                continue;
            }

            transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
            transaction.delete(
                STORAGE_NAMESPACE,
                &ready_kind_storage_key(scope, &record.kind, record.available_at_ms, &record.id),
            )?;
            record.status = OperationStatus::Running;
            record.attempts += 1;
            record.updated_at_ms = now_ms;
            record.lease = Some(StoredLease {
                worker_id: worker_id.to_owned(),
                token_digest,
                expires_at_ms,
            });

            transaction.put(
                STORAGE_NAMESPACE,
                &lease_storage_key(scope, expires_at_ms, &record.id),
                b"1",
            )?;
            put_record(&mut *transaction, &record)?;
            claimed = Some(snapshot(&record));
            break;
        }

        transaction.commit()?;
        Ok(claimed)
    }

    /// Claim the earliest due operation whose kind is in the supplied allow-list.
    ///
    /// The kind-specific ready indexes allow a restricted worker to skip other
    /// work without claiming it, consuming an attempt or starving the eligible
    /// worker that owns it. Index reads and the claim happen in one transaction.
    pub fn claim_next_for_kinds(
        &self,
        scope: &str,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        lease_duration_ms: u64,
        allowed_kinds: &[String],
    ) -> Result<Option<Operation>, OperationError> {
        validate_component("scope", scope, MAX_SCOPE_BYTES, true)?;
        validate_component("worker ID", worker_id, MAX_WORKER_ID_BYTES, false)?;
        let token_digest = validate_lease_token(lease_token)?;
        validate_lease_duration(lease_duration_ms)?;
        let expires_at_ms = now_ms
            .checked_add(lease_duration_ms)
            .ok_or(OperationError::TimestampOverflow)?;

        let mut kinds = BTreeSet::new();
        for kind in allowed_kinds {
            validate_component("operation kind", kind, MAX_KIND_BYTES, true)?;
            kinds.insert(kind.as_str());
        }

        let mut transaction = self.storage.begin()?;
        recover_expired_leases(&mut *transaction, scope, now_ms)?;

        let mut candidate: Option<(u64, String, String)> = None;
        for kind in kinds {
            let kind_prefix = kind_ready_index_prefix(scope, kind);
            let entries =
                transaction.scan_prefix(STORAGE_NAMESPACE, &kind_prefix, MAX_STORAGE_SCAN_LIMIT)?;

            for entry in entries {
                let (available_at_ms, id) = parse_index_key(&entry.key, &kind_prefix)?;
                if available_at_ms > now_ms {
                    break;
                }

                let record = load_required(&mut *transaction, scope, id)?;
                if record.status != OperationStatus::Queued
                    || record.available_at_ms != available_at_ms
                    || record.kind != kind
                {
                    transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
                    continue;
                }

                let should_replace = match candidate.as_ref() {
                    Some((best_time, best_id, _)) => {
                        (available_at_ms, id) < (*best_time, best_id.as_str())
                    }
                    None => true,
                };
                if should_replace {
                    candidate = Some((available_at_ms, id.to_owned(), kind.to_owned()));
                }
                break;
            }
        }

        let Some((available_at_ms, id, kind)) = candidate else {
            transaction.commit()?;
            return Ok(None);
        };

        let mut record = load_required(&mut *transaction, scope, &id)?;
        if record.status != OperationStatus::Queued
            || record.available_at_ms != available_at_ms
            || record.kind != kind
        {
            return Err(OperationError::CorruptRecord);
        }

        transaction.delete(
            STORAGE_NAMESPACE,
            &ready_storage_key(scope, available_at_ms, &id),
        )?;
        transaction.delete(
            STORAGE_NAMESPACE,
            &ready_kind_storage_key(scope, &kind, available_at_ms, &id),
        )?;

        record.status = OperationStatus::Running;
        record.attempts += 1;
        record.updated_at_ms = now_ms;
        record.lease = Some(StoredLease {
            worker_id: worker_id.to_owned(),
            token_digest,
            expires_at_ms,
        });
        transaction.put(
            STORAGE_NAMESPACE,
            &lease_storage_key(scope, expires_at_ms, &record.id),
            b"1",
        )?;
        put_record(&mut *transaction, &record)?;

        let operation = snapshot(&record);
        transaction.commit()?;
        Ok(Some(operation))
    }

    /// Extend a worker's current lease without shortening its existing expiry.
    pub fn renew_lease(
        &self,
        scope: &str,
        id: &str,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        lease_duration_ms: u64,
    ) -> Result<Operation, OperationError> {
        validate_scope_and_id(scope, id)?;
        validate_component("worker ID", worker_id, MAX_WORKER_ID_BYTES, false)?;
        let token_digest = validate_lease_token(lease_token)?;
        validate_lease_duration(lease_duration_ms)?;
        let requested_expiry = now_ms
            .checked_add(lease_duration_ms)
            .ok_or(OperationError::TimestampOverflow)?;

        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, scope, id)?;
        let lease = verify_lease(&record, worker_id, &token_digest, now_ms)?;
        let old_expiry = lease.expires_at_ms;
        let new_expiry = old_expiry.max(requested_expiry);

        if new_expiry != old_expiry {
            transaction.delete(STORAGE_NAMESPACE, &lease_storage_key(scope, old_expiry, id))?;
            record.lease = Some(StoredLease {
                worker_id: worker_id.to_owned(),
                token_digest,
                expires_at_ms: new_expiry,
            });
            transaction.put(
                STORAGE_NAMESPACE,
                &lease_storage_key(scope, new_expiry, id),
                b"1",
            )?;
        }

        record.updated_at_ms = now_ms;
        put_record(&mut *transaction, &record)?;
        let operation = snapshot(&record);
        transaction.commit()?;
        Ok(operation)
    }

    /// Mark a leased operation as successfully completed.
    pub fn complete(
        &self,
        scope: &str,
        id: &str,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        result: Value,
    ) -> Result<Operation, OperationError> {
        validate_scope_and_id(scope, id)?;
        validate_component("worker ID", worker_id, MAX_WORKER_ID_BYTES, false)?;
        let token_digest = validate_lease_token(lease_token)?;
        validate_json_size(&result, MAX_RESULT_BYTES, OperationError::ResultTooLarge)?;

        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, scope, id)?;
        let lease = verify_lease(&record, worker_id, &token_digest, now_ms)?;

        transaction.delete(
            STORAGE_NAMESPACE,
            &lease_storage_key(scope, lease.expires_at_ms, id),
        )?;

        record.status = OperationStatus::Succeeded;
        record.updated_at_ms = now_ms;
        record.lease = None;
        record.result = Some(result);
        record.last_error = None;
        put_record(&mut *transaction, &record)?;

        let operation = snapshot(&record);
        transaction.commit()?;
        Ok(operation)
    }

    /// Record a failure. A retry is scheduled only when retry_at_ms is
    /// provided and the operation still has attempts remaining.
    pub fn fail(&self, request: FailureRequest) -> Result<Operation, OperationError> {
        validate_scope_and_id(&request.scope, &request.id)?;
        validate_component("worker ID", &request.worker_id, MAX_WORKER_ID_BYTES, false)?;
        let token_digest = validate_lease_token(&request.lease_token)?;
        validate_error(&request.error)?;

        if request
            .retry_at_ms
            .is_some_and(|retry_at| retry_at < request.now_ms)
        {
            return Err(OperationError::InvalidField("retry_at_ms"));
        }

        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, &request.scope, &request.id)?;
        let lease = verify_lease(&record, &request.worker_id, &token_digest, request.now_ms)?;

        transaction.delete(
            STORAGE_NAMESPACE,
            &lease_storage_key(&request.scope, lease.expires_at_ms, &request.id),
        )?;

        record.lease = None;
        record.updated_at_ms = request.now_ms;
        record.last_error = Some(request.error);

        if let Some(retry_at_ms) = request
            .retry_at_ms
            .filter(|_| record.attempts < record.max_attempts)
        {
            record.status = OperationStatus::Queued;
            record.available_at_ms = retry_at_ms;
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_storage_key(&request.scope, retry_at_ms, &request.id),
                b"1",
            )?;
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_kind_storage_key(
                    &request.scope,
                    &record.kind,
                    retry_at_ms,
                    &request.id,
                ),
                b"1",
            )?;
        } else {
            record.status = OperationStatus::Failed;
        }

        put_record(&mut *transaction, &record)?;
        let operation = snapshot(&record);
        transaction.commit()?;
        Ok(operation)
    }

    /// Cancel an operation that has not yet been claimed.
    ///
    /// Running work cannot be force-stopped safely by the journal. A future
    /// supervisor may add cooperative cancellation as a separate capability.
    pub fn cancel(&self, scope: &str, id: &str, now_ms: u64) -> Result<Operation, OperationError> {
        validate_scope_and_id(scope, id)?;

        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, scope, id)?;

        if record.status != OperationStatus::Queued {
            return Err(OperationError::InvalidTransition);
        }

        transaction.delete(
            STORAGE_NAMESPACE,
            &ready_storage_key(scope, record.available_at_ms, id),
        )?;
        transaction.delete(
            STORAGE_NAMESPACE,
            &ready_kind_storage_key(scope, &record.kind, record.available_at_ms, id),
        )?;
        record.status = OperationStatus::Cancelled;
        record.updated_at_ms = now_ms;
        put_record(&mut *transaction, &record)?;

        let operation = snapshot(&record);
        transaction.commit()?;
        Ok(operation)
    }
}

/// Typed errors for validation, idempotency, leases and durable state.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OperationError {
    #[error("storage operation failed: {0}")]
    Storage(#[from] StorageError),
    #[error("invalid operation field: {0}")]
    InvalidField(&'static str),
    #[error("operation payload exceeds the 256 KiB limit")]
    PayloadTooLarge,
    #[error("operation result exceeds the 256 KiB limit")]
    ResultTooLarge,
    #[error("operation error text must be 1-1024 printable UTF-8 bytes")]
    InvalidErrorText,
    #[error("operation serialization failed")]
    Serialization,
    #[error("operation storage record is missing or inconsistent")]
    CorruptRecord,
    #[error("idempotency key was already used for a different operation")]
    IdempotencyConflict,
    #[error("operation ID is already in use")]
    OperationIdConflict,
    #[error("operation does not exist")]
    NotFound,
    #[error("operation is not currently leased")]
    NotLeased,
    #[error("worker identity or lease token does not match")]
    LeaseMismatch,
    #[error("worker lease has expired")]
    LeaseExpired,
    #[error("operation cannot make the requested state transition")]
    InvalidTransition,
    #[error("lease duration must be between 1 second and 24 hours")]
    InvalidLeaseDuration,
    #[error("timestamp arithmetic overflowed")]
    TimestampOverflow,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredOperation {
    id: String,
    scope: String,
    kind: String,
    idempotency_key: String,
    payload: Value,
    status: OperationStatus,
    created_at_ms: u64,
    updated_at_ms: u64,
    available_at_ms: u64,
    attempts: u32,
    max_attempts: u32,
    lease: Option<StoredLease>,
    result: Option<Value>,
    last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredLease {
    worker_id: String,
    token_digest: [u8; 32],
    expires_at_ms: u64,
}

fn snapshot(record: &StoredOperation) -> Operation {
    Operation {
        id: record.id.clone(),
        scope: record.scope.clone(),
        kind: record.kind.clone(),
        status: record.status,
        payload: record.payload.clone(),
        created_at_ms: record.created_at_ms,
        updated_at_ms: record.updated_at_ms,
        available_at_ms: record.available_at_ms,
        attempts: record.attempts,
        max_attempts: record.max_attempts,
        lease_worker_id: record.lease.as_ref().map(|lease| lease.worker_id.clone()),
        lease_expires_at_ms: record.lease.as_ref().map(|lease| lease.expires_at_ms),
        result: record.result.clone(),
        last_error: record.last_error.clone(),
    }
}

fn validate_component(
    field: &'static str,
    value: &str,
    max_bytes: usize,
    lowercase: bool,
) -> Result<(), OperationError> {
    let valid_char = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-');

    if value.is_empty()
        || value.len() > max_bytes
        || !value.is_ascii()
        || !value.bytes().all(valid_char)
        || (lowercase && value.bytes().any(|byte| byte.is_ascii_uppercase()))
    {
        return Err(OperationError::InvalidField(field));
    }

    Ok(())
}

fn validate_scope_and_id(scope: &str, id: &str) -> Result<(), OperationError> {
    validate_component("scope", scope, MAX_SCOPE_BYTES, true)?;
    validate_component("operation ID", id, MAX_ID_BYTES, false)
}

fn validate_lease_token(token: &str) -> Result<[u8; 32], OperationError> {
    if !(MIN_LEASE_TOKEN_BYTES..=MAX_LEASE_TOKEN_BYTES).contains(&token.len())
        || !token.is_ascii()
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(OperationError::InvalidField("lease_token"));
    }

    let digest = Sha256::digest(token.as_bytes());
    let mut output = [0_u8; 32];
    output.copy_from_slice(&digest);
    Ok(output)
}

fn validate_lease_duration(duration_ms: u64) -> Result<(), OperationError> {
    if !(MIN_LEASE_DURATION_MS..=MAX_LEASE_DURATION_MS).contains(&duration_ms) {
        return Err(OperationError::InvalidLeaseDuration);
    }
    Ok(())
}

fn validate_json_size(
    value: &Value,
    max_bytes: usize,
    error: OperationError,
) -> Result<(), OperationError> {
    let encoded = serde_json::to_vec(value).map_err(|_| OperationError::Serialization)?;
    if encoded.len() > max_bytes {
        return Err(error);
    }
    Ok(())
}

fn validate_error(error: &str) -> Result<(), OperationError> {
    if error.is_empty() || error.len() > MAX_ERROR_BYTES || error.chars().any(char::is_control) {
        return Err(OperationError::InvalidErrorText);
    }
    Ok(())
}

fn operation_storage_key(scope: &str, id: &str) -> Vec<u8> {
    format!("{OPERATION_PREFIX}{scope}/{id}").into_bytes()
}

fn idempotency_storage_key(scope: &str, idempotency_key: &str) -> Vec<u8> {
    format!("{IDEMPOTENCY_PREFIX}{scope}/{idempotency_key}").into_bytes()
}

fn scoped_index_prefix(prefix: &str, scope: &str) -> Vec<u8> {
    format!("{prefix}{scope}/").into_bytes()
}

fn ready_storage_key(scope: &str, available_at_ms: u64, id: &str) -> Vec<u8> {
    format!("{READY_PREFIX}{scope}/{available_at_ms:020}/{id}").into_bytes()
}

fn kind_ready_index_prefix(scope: &str, kind: &str) -> Vec<u8> {
    format!("{READY_KIND_PREFIX}{scope}/{kind}/").into_bytes()
}

fn ready_kind_storage_key(
    scope: &str,
    kind: &str,
    available_at_ms: u64,
    id: &str,
) -> Vec<u8> {
    format!("{READY_KIND_PREFIX}{scope}/{kind}/{available_at_ms:020}/{id}").into_bytes()
}

fn lease_storage_key(scope: &str, expires_at_ms: u64, id: &str) -> Vec<u8> {
    format!("{LEASE_PREFIX}{scope}/{expires_at_ms:020}/{id}").into_bytes()
}

fn parse_index_key<'a>(
    key: &'a [u8],
    expected_prefix: &[u8],
) -> Result<(u64, &'a str), OperationError> {
    let remainder = key
        .strip_prefix(expected_prefix)
        .ok_or(OperationError::CorruptRecord)?;
    let remainder = std::str::from_utf8(remainder).map_err(|_| OperationError::CorruptRecord)?;
    let (timestamp, id) = remainder
        .split_once('/')
        .ok_or(OperationError::CorruptRecord)?;
    let timestamp = timestamp
        .parse::<u64>()
        .map_err(|_| OperationError::CorruptRecord)?;
    validate_component("operation ID", id, MAX_ID_BYTES, false)
        .map_err(|_| OperationError::CorruptRecord)?;
    Ok((timestamp, id))
}

fn encode_record(record: &StoredOperation) -> Result<Vec<u8>, OperationError> {
    serde_json::to_vec(record).map_err(|_| OperationError::Serialization)
}

fn decode_record(bytes: &[u8]) -> Result<StoredOperation, OperationError> {
    serde_json::from_slice(bytes).map_err(|_| OperationError::CorruptRecord)
}

fn put_record(
    transaction: &mut dyn StorageTransaction,
    record: &StoredOperation,
) -> Result<(), OperationError> {
    validate_stored_record(record)?;
    let bytes = encode_record(record)?;
    transaction.put(
        STORAGE_NAMESPACE,
        &operation_storage_key(&record.scope, &record.id),
        &bytes,
    )?;
    Ok(())
}

fn load_optional(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    id: &str,
) -> Result<Option<StoredOperation>, OperationError> {
    let Some(bytes) = transaction.get(STORAGE_NAMESPACE, &operation_storage_key(scope, id))? else {
        return Ok(None);
    };

    let record = decode_record(&bytes)?;
    validate_stored_record(&record)?;
    if record.scope != scope || record.id != id {
        return Err(OperationError::CorruptRecord);
    }

    Ok(Some(record))
}

fn load_required(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    id: &str,
) -> Result<StoredOperation, OperationError> {
    load_optional(transaction, scope, id)?.ok_or(OperationError::NotFound)
}

fn validate_stored_record(record: &StoredOperation) -> Result<(), OperationError> {
    validate_component("scope", &record.scope, MAX_SCOPE_BYTES, true)
        .map_err(|_| OperationError::CorruptRecord)?;
    validate_component("operation ID", &record.id, MAX_ID_BYTES, false)
        .map_err(|_| OperationError::CorruptRecord)?;
    validate_component("operation kind", &record.kind, MAX_KIND_BYTES, true)
        .map_err(|_| OperationError::CorruptRecord)?;
    validate_component(
        "idempotency key",
        &record.idempotency_key,
        MAX_IDEMPOTENCY_KEY_BYTES,
        false,
    )
    .map_err(|_| OperationError::CorruptRecord)?;

    if !(1..=MAX_ATTEMPTS).contains(&record.max_attempts)
        || record.attempts > record.max_attempts
        || (record.status == OperationStatus::Running) != record.lease.is_some()
        || (record.status == OperationStatus::Succeeded) != record.result.is_some()
    {
        return Err(OperationError::CorruptRecord);
    }

    if let Some(lease) = &record.lease {
        validate_component("worker ID", &lease.worker_id, MAX_WORKER_ID_BYTES, false)
            .map_err(|_| OperationError::CorruptRecord)?;
    }

    validate_json_size(
        &record.payload,
        MAX_PAYLOAD_BYTES,
        OperationError::CorruptRecord,
    )
    .map_err(|_| OperationError::CorruptRecord)?;

    if let Some(result) = &record.result {
        validate_json_size(result, MAX_RESULT_BYTES, OperationError::CorruptRecord)
            .map_err(|_| OperationError::CorruptRecord)?;
    }

    if let Some(error) = &record.last_error {
        validate_error(error).map_err(|_| OperationError::CorruptRecord)?;
    }

    Ok(())
}

fn verify_lease<'a>(
    record: &'a StoredOperation,
    worker_id: &str,
    token_digest: &[u8; 32],
    now_ms: u64,
) -> Result<&'a StoredLease, OperationError> {
    if record.status != OperationStatus::Running {
        return Err(OperationError::NotLeased);
    }

    let lease = record.lease.as_ref().ok_or(OperationError::NotLeased)?;
    let worker_matches = lease.worker_id == worker_id;
    let token_matches = bool::from(lease.token_digest.as_slice().ct_eq(token_digest.as_slice()));

    if !worker_matches || !token_matches {
        return Err(OperationError::LeaseMismatch);
    }
    if lease.expires_at_ms <= now_ms {
        return Err(OperationError::LeaseExpired);
    }

    Ok(lease)
}

fn recover_expired_leases(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    now_ms: u64,
) -> Result<(), OperationError> {
    let lease_prefix = scoped_index_prefix(LEASE_PREFIX, scope);
    let entries =
        transaction.scan_prefix(STORAGE_NAMESPACE, &lease_prefix, MAX_STORAGE_SCAN_LIMIT)?;

    for entry in entries {
        let (expires_at_ms, id) = parse_index_key(&entry.key, &lease_prefix)?;
        if expires_at_ms > now_ms {
            break;
        }

        let mut record = load_required(transaction, scope, id)?;
        let matches_index = record.status == OperationStatus::Running
            && record
                .lease
                .as_ref()
                .is_some_and(|lease| lease.expires_at_ms == expires_at_ms);

        transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
        if !matches_index {
            continue;
        }

        record.lease = None;
        record.updated_at_ms = now_ms;

        if record.attempts >= record.max_attempts {
            record.status = OperationStatus::Failed;
            record.last_error =
                Some("worker lease expired after the maximum number of attempts".to_owned());
        } else {
            record.status = OperationStatus::Queued;
            record.available_at_ms = now_ms;
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_storage_key(scope, now_ms, &record.id),
                b"1",
            )?;
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_kind_storage_key(scope, &record.kind, now_ms, &record.id),
                b"1",
            )?;
        }

        put_record(transaction, &record)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{Mutex, MutexGuard},
    };

    use super::*;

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
        ) -> Result<Vec<otya_engine_core::StorageEntry>, StorageError> {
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
                .map(|((_, key), value)| otya_engine_core::StorageEntry {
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

    const TOKEN_ONE: &str = "0123456789abcdef0123456789abcdef";
    const TOKEN_TWO: &str = "abcdef0123456789abcdef0123456789";

    fn request(id: &str, idempotency_key: &str, max_attempts: u32) -> EnqueueRequest {
        EnqueueRequest {
            id: id.to_owned(),
            scope: "project.catalog".to_owned(),
            kind: "catalog.rebuild".to_owned(),
            idempotency_key: idempotency_key.to_owned(),
            payload: serde_json::json!({"mode": "full"}),
            available_at_ms: 0,
            max_attempts,
        }
    }

    #[test]
    fn enqueue_is_idempotent_and_rejects_changed_payloads() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);

        let first = queue
            .enqueue(request("job-1", "request-1", 3), 100)
            .expect("first enqueue should work");
        assert!(first.inserted);
        assert_eq!(first.operation.status(), OperationStatus::Queued);

        let replay = queue
            .enqueue(request("job-2", "request-1", 3), 101)
            .expect("same request should be idempotent");
        assert!(!replay.inserted);
        assert_eq!(replay.operation.id(), "job-1");

        let mut changed = request("job-3", "request-1", 3);
        changed.payload = serde_json::json!({"mode": "incremental"});
        assert_eq!(
            queue.enqueue(changed, 102).unwrap_err(),
            OperationError::IdempotencyConflict
        );
    }

    #[test]
    fn claim_and_complete_persist_the_terminal_result() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 3), 10)
            .expect("enqueue should work");

        let claimed = queue
            .claim_next("project.catalog", "worker-a", TOKEN_ONE, 100, 5_000)
            .expect("claim should work")
            .expect("an operation should be ready");
        assert_eq!(claimed.status(), OperationStatus::Running);
        assert_eq!(claimed.attempts(), 1);
        assert_eq!(claimed.lease_worker_id(), Some("worker-a"));

        let completed = queue
            .complete(
                "project.catalog",
                "job-1",
                "worker-a",
                TOKEN_ONE,
                200,
                serde_json::json!({"items_indexed": 42}),
            )
            .expect("completion should work");
        assert_eq!(completed.status(), OperationStatus::Succeeded);
        assert_eq!(
            completed.result(),
            Some(&serde_json::json!({"items_indexed": 42}))
        );

        assert_eq!(
            queue
                .claim_next("project.catalog", "worker-b", TOKEN_TWO, 300, 5_000)
                .expect("claim should work"),
            None
        );
    }

    #[test]
    fn filtered_claim_skips_other_kinds_without_consuming_their_attempts() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);

        queue
            .enqueue(request("job-catalog", "request-catalog", 3), 10)
            .expect("catalog operation should enqueue");

        let mut billing = request("job-billing", "request-billing", 3);
        billing.kind = "billing.reconcile".to_owned();
        queue
            .enqueue(billing, 10)
            .expect("billing operation should enqueue");

        let allowed_kinds = vec!["billing.reconcile".to_owned()];
        let claimed = queue
            .claim_next_for_kinds(
                "project.catalog",
                "worker-billing",
                TOKEN_ONE,
                100,
                5_000,
                &allowed_kinds,
            )
            .expect("filtered claim should work")
            .expect("eligible billing work should be claimed");

        assert_eq!(claimed.kind(), "billing.reconcile");
        assert_eq!(claimed.id(), "job-billing");
        assert_eq!(claimed.attempts(), 1);

        let untouched = queue
            .get("project.catalog", "job-catalog")
            .expect("catalog lookup should work")
            .expect("catalog operation should exist");
        assert_eq!(untouched.status(), OperationStatus::Queued);
        assert_eq!(untouched.attempts(), 0);

        let legacy_worker_claim = queue
            .claim_next("project.catalog", "worker-catalog", TOKEN_TWO, 101, 5_000)
            .expect("unfiltered claim should still work")
            .expect("remaining catalog operation should be claimable");
        assert_eq!(legacy_worker_claim.kind(), "catalog.rebuild");
        assert_eq!(legacy_worker_claim.id(), "job-catalog");
    }

    #[test]
    fn expired_lease_is_reclaimed_and_old_worker_is_fenced_out() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 3), 10)
            .expect("enqueue should work");

        queue
            .claim_next("project.catalog", "worker-a", TOKEN_ONE, 100, 1_000)
            .expect("first claim should work")
            .expect("first worker should claim");

        let second = queue
            .claim_next("project.catalog", "worker-b", TOKEN_TWO, 1_100, 1_000)
            .expect("expired work should be re-queued")
            .expect("second worker should claim the recovered operation");
        assert_eq!(second.attempts(), 2);
        assert_eq!(second.lease_worker_id(), Some("worker-b"));

        assert_eq!(
            queue
                .complete(
                    "project.catalog",
                    "job-1",
                    "worker-a",
                    TOKEN_ONE,
                    1_101,
                    serde_json::json!({"late": true}),
                )
                .unwrap_err(),
            OperationError::LeaseMismatch
        );
    }

    #[test]
    fn failure_retries_only_when_scheduled_and_attempts_remain() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 2), 10)
            .expect("enqueue should work");

        queue
            .claim_next("project.catalog", "worker-a", TOKEN_ONE, 100, 5_000)
            .expect("first claim should work")
            .expect("first worker should claim");

        let retry = queue
            .fail(FailureRequest {
                scope: "project.catalog".to_owned(),
                id: "job-1".to_owned(),
                worker_id: "worker-a".to_owned(),
                lease_token: TOKEN_ONE.to_owned(),
                now_ms: 150,
                error: "temporary provider outage".to_owned(),
                retry_at_ms: Some(200),
            })
            .expect("retry should be scheduled");
        assert_eq!(retry.status(), OperationStatus::Queued);

        assert_eq!(
            queue
                .claim_next("project.catalog", "worker-b", TOKEN_TWO, 199, 5_000)
                .expect("early claim should work"),
            None
        );

        queue
            .claim_next("project.catalog", "worker-b", TOKEN_TWO, 200, 5_000)
            .expect("second claim should work")
            .expect("retry should become available");

        let failed = queue
            .fail(FailureRequest {
                scope: "project.catalog".to_owned(),
                id: "job-1".to_owned(),
                worker_id: "worker-b".to_owned(),
                lease_token: TOKEN_TWO.to_owned(),
                now_ms: 250,
                error: "provider still unavailable".to_owned(),
                retry_at_ms: Some(300),
            })
            .expect("exhausted operation should become terminal");
        assert_eq!(failed.status(), OperationStatus::Failed);
        assert_eq!(failed.attempts(), 2);

        assert_eq!(
            queue
                .claim_next("project.catalog", "worker-c", TOKEN_ONE, 1_000, 5_000)
                .expect("claim should work"),
            None
        );
    }

    #[test]
    fn expired_filtered_claim_is_recovered_into_its_kind_index() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 3), 10)
            .expect("enqueue should work");

        let allowed_kinds = vec!["catalog.rebuild".to_owned()];
        let first = queue
            .claim_next_for_kinds(
                "project.catalog",
                "worker-a",
                TOKEN_ONE,
                100,
                1_000,
                &allowed_kinds,
            )
            .expect("first filtered claim should work")
            .expect("first worker should claim the operation");
        assert_eq!(first.attempts(), 1);

        let recovered = queue
            .claim_next_for_kinds(
                "project.catalog",
                "worker-b",
                TOKEN_TWO,
                1_100,
                1_000,
                &allowed_kinds,
            )
            .expect("expired lease should be recovered")
            .expect("recovered work should be visible to a filtered worker");
        assert_eq!(recovered.attempts(), 2);
        assert_eq!(recovered.lease_worker_id(), Some("worker-b"));
    }

    #[test]
    fn queued_operation_can_be_cancelled_before_a_worker_claims_it() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 3), 10)
            .expect("enqueue should work");

        let cancelled = queue
            .cancel("project.catalog", "job-1", 20)
            .expect("queued operation should be cancellable");
        assert_eq!(cancelled.status(), OperationStatus::Cancelled);

        assert_eq!(
            queue
                .claim_next("project.catalog", "worker-a", TOKEN_ONE, 30, 5_000)
                .expect("claim should work"),
            None
        );
        assert_eq!(
            queue
                .claim_next_for_kinds(
                    "project.catalog",
                    "worker-a",
                    TOKEN_ONE,
                    30,
                    5_000,
                    &["catalog.rebuild".to_owned()],
                )
                .expect("filtered claim should work"),
            None
        );
    }

    #[test]
    fn persisted_records_never_contain_the_raw_lease_token() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);
        queue
            .enqueue(request("job-1", "request-1", 2), 10)
            .expect("enqueue should work");
        queue
            .claim_next("project.catalog", "worker-a", TOKEN_ONE, 100, 5_000)
            .expect("claim should work");

        let entries = store.entries.lock().expect("memory store should lock");
        assert!(entries.values().all(|value| {
            !value
                .windows(TOKEN_ONE.len())
                .any(|window| window == TOKEN_ONE.as_bytes())
        }));
    }

    #[test]
    fn rejects_oversized_payloads_and_weak_lease_tokens() {
        let store = MemoryStore::default();
        let queue = OperationQueue::new(&store);

        let mut oversized = request("job-1", "request-1", 2);
        oversized.payload = Value::String("x".repeat(MAX_PAYLOAD_BYTES + 1));
        assert_eq!(
            queue.enqueue(oversized, 10).unwrap_err(),
            OperationError::PayloadTooLarge
        );

        assert_eq!(
            queue
                .claim_next("project.catalog", "worker-a", "short", 10, 5_000)
                .unwrap_err(),
            OperationError::InvalidField("lease_token")
        );
    }
}
