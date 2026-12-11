#![forbid(unsafe_code)]

//! Durable, installation-scoped event outbox.
//!
//! Producers atomically persist an event and its ready/idempotency indexes.
//! Workers claim due events with expiring, digest-only leases, then acknowledge
//! delivery or schedule a retry. Delivery is at-least-once: consumers must
//! deduplicate by event ID or the event's idempotency key.
//!
//! This crate does not perform network delivery, authentication, event
//! authorization, or exactly-once side effects. A trusted host must authorize
//! producers before enqueueing and consumers before dispatching events.

use otya_engine_contracts::{
    ContractError, EventEnvelope, EventId, IdempotencyKey, InstallationId, ProjectEnvironment,
    ProjectId,
};
use otya_engine_core::{MAX_STORAGE_SCAN_LIMIT, Storage, StorageError, StorageTransaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;

const STORAGE_NAMESPACE: &str = "otya.events.v1";
const EVENT_PREFIX: &str = "event/";
const IDEMPOTENCY_PREFIX: &str = "idem/";
const READY_PREFIX: &str = "ready/";
const LEASE_PREFIX: &str = "lease/";

const MAX_ATTEMPTS: u32 = 32;
const MIN_LEASE_DURATION_MS: u64 = 1_000;
const MAX_LEASE_DURATION_MS: u64 = 24 * 60 * 60 * 1_000;
const MIN_LEASE_TOKEN_BYTES: usize = 32;
const MAX_LEASE_TOKEN_BYTES: usize = 128;
const MAX_WORKER_ID_BYTES: usize = 64;
const MAX_ERROR_BYTES: usize = 512;

/// The environment is part of the storage partition. Events from development,
/// staging and production are never claimed from one another's queues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventScope {
    installation_id: InstallationId,
    project_id: Option<ProjectId>,
    environment: ProjectEnvironment,
}

impl EventScope {
    pub fn new(
        installation_id: impl Into<String>,
        project_id: Option<String>,
        environment: ProjectEnvironment,
    ) -> Result<Self, OutboxError> {
        Ok(Self {
            installation_id: InstallationId::new(installation_id)?,
            project_id: project_id.map(ProjectId::new).transpose()?,
            environment,
        })
    }

    pub fn installation_id(&self) -> &InstallationId {
        &self.installation_id
    }

    pub fn project_id(&self) -> Option<&ProjectId> {
        self.project_id.as_ref()
    }

    pub fn environment(&self) -> ProjectEnvironment {
        self.environment
    }

    fn from_envelope(event: &EventEnvelope) -> Self {
        Self {
            installation_id: event.installation_id.clone(),
            project_id: event.project_id.clone(),
            environment: event.environment,
        }
    }

    fn storage_key(&self) -> String {
        let project = self.project_id.as_ref().map_or("_", ProjectId::as_str);
        let environment = match self.environment {
            ProjectEnvironment::Development => "development",
            ProjectEnvironment::Staging => "staging",
            ProjectEnvironment::Production => "production",
        };
        format!(
            "installation/{}/project/{project}/environment/{environment}",
            self.installation_id.as_str()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    Leased,
    Published,
    DeadLetter,
}

/// Read-only view of an event and its delivery state.
#[derive(Clone, Debug, PartialEq)]
pub struct EventRecord {
    envelope: EventEnvelope,
    status: DeliveryStatus,
    created_at_ms: u64,
    updated_at_ms: u64,
    available_at_ms: u64,
    attempts: u32,
    max_attempts: u32,
    lease_worker_id: Option<String>,
    lease_expires_at_ms: Option<u64>,
    delivered_at_ms: Option<u64>,
    last_error: Option<String>,
}

impl EventRecord {
    pub fn envelope(&self) -> &EventEnvelope {
        &self.envelope
    }

    pub fn status(&self) -> DeliveryStatus {
        self.status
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

    pub fn delivered_at_ms(&self) -> Option<u64> {
        self.delivered_at_ms
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishOutcome {
    pub event: EventRecord,
    /// False means this was an idempotent replay of an existing event.
    pub inserted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredLease {
    worker_id: String,
    token_digest: [u8; 32],
    expires_at_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredEvent {
    scope: String,
    envelope: EventEnvelope,
    status: DeliveryStatus,
    created_at_ms: u64,
    updated_at_ms: u64,
    available_at_ms: u64,
    attempts: u32,
    max_attempts: u32,
    lease: Option<StoredLease>,
    delivered_at_ms: Option<u64>,
    last_error: Option<String>,
}

fn snapshot(record: &StoredEvent) -> EventRecord {
    EventRecord {
        envelope: record.envelope.clone(),
        status: record.status,
        created_at_ms: record.created_at_ms,
        updated_at_ms: record.updated_at_ms,
        available_at_ms: record.available_at_ms,
        attempts: record.attempts,
        max_attempts: record.max_attempts,
        lease_worker_id: record.lease.as_ref().map(|lease| lease.worker_id.clone()),
        lease_expires_at_ms: record.lease.as_ref().map(|lease| lease.expires_at_ms),
        delivered_at_ms: record.delivered_at_ms,
        last_error: record.last_error.clone(),
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OutboxError {
    #[error("storage operation failed: {0}")]
    Storage(String),
    #[error("event contract is invalid: {0}")]
    Contract(String),
    #[error("invalid outbox field: {0}")]
    InvalidField(&'static str),
    #[error("event ID is already in use for a different event")]
    EventIdConflict,
    #[error("idempotency key was already used for a different event")]
    IdempotencyConflict,
    #[error("event record is missing or inconsistent")]
    CorruptRecord,
    #[error("event does not exist in this installation/project/environment")]
    NotFound,
    #[error("event is not currently leased")]
    NotLeased,
    #[error("worker identity or lease token does not match")]
    LeaseMismatch,
    #[error("worker lease has expired")]
    LeaseExpired,
    #[error("event cannot make the requested delivery transition")]
    InvalidTransition,
    #[error("lease duration must be between 1 second and 24 hours")]
    InvalidLeaseDuration,
    #[error("timestamp arithmetic overflowed")]
    TimestampOverflow,
    #[error("event retry message must be 1-512 printable UTF-8 bytes")]
    InvalidErrorText,
    #[error("event serialization failed")]
    Serialization,
    #[error("event attempt count must be between 1 and 32")]
    InvalidAttemptCount,
}

impl From<StorageError> for OutboxError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<ContractError> for OutboxError {
    fn from(error: ContractError) -> Self {
        Self::Contract(error.to_string())
    }
}

/// Storage-backed, installation-local event outbox.
///
/// Every state transition is one atomic storage transaction. SQLite's Engine
/// adapter provides serialized immediate write transactions; other adapters
/// must implement the same atomicity contract.
pub struct EventOutbox<'a> {
    storage: &'a dyn Storage,
}

impl<'a> EventOutbox<'a> {
    pub fn new(storage: &'a dyn Storage) -> Self {
        Self { storage }
    }

    /// Persist an event and its indexes atomically. Repeating an event ID or
    /// scoped idempotency key returns the original record when its meaning is
    /// unchanged. Reusing either key for different content is rejected.
    /// Persist an event using the Engine's storage transaction.
    pub fn publish(
        &self,
        envelope: EventEnvelope,
        now_ms: u64,
        max_attempts: u32,
    ) -> Result<PublishOutcome, OutboxError> {
        let mut transaction = self.storage.begin()?;
        let outcome = Self::publish_in(&mut *transaction, envelope, now_ms, max_attempts)?;
        transaction.commit()?;
        Ok(outcome)
    }

    /// Add an event to an existing storage transaction.
    ///
    /// Producers should use this method when their business record is being
    /// written through the same `StorageTransaction`. The business change,
    /// event record and indexes then commit or roll back together.
    pub fn publish_in(
        transaction: &mut dyn StorageTransaction,
        envelope: EventEnvelope,
        now_ms: u64,
        max_attempts: u32,
    ) -> Result<PublishOutcome, OutboxError> {
        envelope.validate()?;
        if !(1..=MAX_ATTEMPTS).contains(&max_attempts) {
            return Err(OutboxError::InvalidAttemptCount);
        }
        let scope = EventScope::from_envelope(&envelope);
        let scope_key = scope.storage_key();

        if let Some(idempotency_key) = &envelope.idempotency_key {
            let key = idempotency_storage_key(&scope_key, idempotency_key);
            if let Some(existing_id) = transaction.get(STORAGE_NAMESPACE, &key)? {
                let existing_id =
                    String::from_utf8(existing_id).map_err(|_| OutboxError::CorruptRecord)?;
                let existing = load_required(transaction, &scope_key, &existing_id)?;
                if existing.envelope.idempotency_key.as_ref() != Some(idempotency_key)
                    || !same_event_intent(&existing.envelope, &envelope)
                {
                    return Err(OutboxError::IdempotencyConflict);
                }
                return Ok(PublishOutcome {
                    event: snapshot(&existing),
                    inserted: false,
                });
            }
        }

        if let Some(existing) = load_optional(transaction, &scope_key, envelope.id.as_str())? {
            if existing.envelope != envelope {
                return Err(OutboxError::EventIdConflict);
            }
            return Ok(PublishOutcome {
                event: snapshot(&existing),
                inserted: false,
            });
        }

        let record = StoredEvent {
            scope: scope_key.clone(),
            envelope,
            status: DeliveryStatus::Pending,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            available_at_ms: now_ms,
            attempts: 0,
            max_attempts,
            lease: None,
            delivered_at_ms: None,
            last_error: None,
        };

        put_record(transaction, &record)?;
        if let Some(idempotency_key) = &record.envelope.idempotency_key {
            transaction.put(
                STORAGE_NAMESPACE,
                &idempotency_storage_key(&scope_key, idempotency_key),
                record.envelope.id.as_str().as_bytes(),
            )?;
        }
        transaction.put(
            STORAGE_NAMESPACE,
            &ready_storage_key(&scope_key, now_ms, record.envelope.id.as_str()),
            b"1",
        )?;

        Ok(PublishOutcome {
            event: snapshot(&record),
            inserted: true,
        })
    }

    pub fn get(
        &self,
        scope: &EventScope,
        event_id: &EventId,
    ) -> Result<Option<EventRecord>, OutboxError> {
        let scope_key = scope.storage_key();
        let mut transaction = self.storage.begin()?;
        let record = load_optional(&mut *transaction, &scope_key, event_id.as_str())?;
        transaction.commit()?;
        Ok(record.as_ref().map(snapshot))
    }

    /// Claim the earliest due event in the exact installation/project/
    /// environment partition. Lease tokens must be generated by the trusted
    /// host using a cryptographically secure random source.
    pub fn claim_next(
        &self,
        scope: &EventScope,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        lease_duration_ms: u64,
    ) -> Result<Option<EventRecord>, OutboxError> {
        validate_worker_id(worker_id)?;
        let token_digest = validate_lease_token(lease_token)?;
        validate_lease_duration(lease_duration_ms)?;
        let expires_at_ms = now_ms
            .checked_add(lease_duration_ms)
            .ok_or(OutboxError::TimestampOverflow)?;
        let scope_key = scope.storage_key();

        let mut transaction = self.storage.begin()?;
        recover_expired_leases(&mut *transaction, &scope_key, now_ms)?;
        let prefix = scoped_index_prefix(READY_PREFIX, &scope_key);
        let entries =
            transaction.scan_prefix(STORAGE_NAMESPACE, &prefix, MAX_STORAGE_SCAN_LIMIT)?;
        let mut claimed = None;

        for entry in entries {
            let (available_at_ms, event_id) = parse_index_key(&entry.key, &prefix)?;
            if available_at_ms > now_ms {
                break;
            }
            let mut record = load_required(&mut *transaction, &scope_key, event_id)?;
            if record.status != DeliveryStatus::Pending || record.available_at_ms != available_at_ms
            {
                transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
                continue;
            }

            transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
            record.status = DeliveryStatus::Leased;
            record.attempts = record
                .attempts
                .checked_add(1)
                .ok_or(OutboxError::InvalidTransition)?;
            record.updated_at_ms = now_ms;
            record.lease = Some(StoredLease {
                worker_id: worker_id.to_owned(),
                token_digest,
                expires_at_ms,
            });
            transaction.put(
                STORAGE_NAMESPACE,
                &lease_storage_key(&scope_key, expires_at_ms, event_id),
                b"1",
            )?;
            put_record(&mut *transaction, &record)?;
            claimed = Some(snapshot(&record));
            break;
        }

        transaction.commit()?;
        Ok(claimed)
    }

    /// Explicitly return a dead-letter event to the pending queue. This is
    /// an operator action: automatic retry never resets an exhausted budget.
    pub fn redrive(
        &self,
        scope: &EventScope,
        event_id: &EventId,
        now_ms: u64,
    ) -> Result<EventRecord, OutboxError> {
        let scope_key = scope.storage_key();
        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, &scope_key, event_id.as_str())?;
        if record.status != DeliveryStatus::DeadLetter {
            return Err(OutboxError::InvalidTransition);
        }
        record.status = DeliveryStatus::Pending;
        record.attempts = 0;
        record.available_at_ms = now_ms;
        record.updated_at_ms = now_ms;
        record.last_error = None;
        transaction.put(
            STORAGE_NAMESPACE,
            &ready_storage_key(&scope_key, now_ms, event_id.as_str()),
            b"1",
        )?;
        put_record(&mut *transaction, &record)?;
        let output = snapshot(&record);
        transaction.commit()?;
        Ok(output)
    }

    /// Mark a leased event delivered. This means the consumer acknowledged
    /// receipt; callers must still expect redelivery if the acknowledgement
    /// is lost after the consumer commits its side effect.
    pub fn acknowledge(
        &self,
        scope: &EventScope,
        event_id: &EventId,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
    ) -> Result<EventRecord, OutboxError> {
        let scope_key = scope.storage_key();
        let token_digest = validate_lease_token(lease_token)?;
        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, &scope_key, event_id.as_str())?;
        let lease = verify_lease(&record, worker_id, &token_digest, now_ms)?;
        let lease_key = lease_storage_key(&scope_key, lease.expires_at_ms, event_id.as_str());

        record.status = DeliveryStatus::Published;
        record.updated_at_ms = now_ms;
        record.delivered_at_ms = Some(now_ms);
        record.lease = None;
        transaction.delete(STORAGE_NAMESPACE, &lease_key)?;
        put_record(&mut *transaction, &record)?;
        let output = snapshot(&record);
        transaction.commit()?;
        Ok(output)
    }

    /// Release a failed delivery. When retry_at_ms is in the future the event
    /// remains queued until then; after the attempt budget is exhausted it is
    /// moved to DeadLetter and is no longer claimed automatically.
    #[allow(clippy::too_many_arguments)]
    pub fn retry(
        &self,
        scope: &EventScope,
        event_id: &EventId,
        worker_id: &str,
        lease_token: &str,
        now_ms: u64,
        retry_at_ms: u64,
        error: &str,
    ) -> Result<EventRecord, OutboxError> {
        validate_error(error)?;
        let scope_key = scope.storage_key();
        let token_digest = validate_lease_token(lease_token)?;
        let mut transaction = self.storage.begin()?;
        let mut record = load_required(&mut *transaction, &scope_key, event_id.as_str())?;
        let lease = verify_lease(&record, worker_id, &token_digest, now_ms)?;
        let lease_key = lease_storage_key(&scope_key, lease.expires_at_ms, event_id.as_str());
        transaction.delete(STORAGE_NAMESPACE, &lease_key)?;

        record.lease = None;
        record.updated_at_ms = now_ms;
        record.last_error = Some(error.to_owned());
        if record.attempts >= record.max_attempts {
            record.status = DeliveryStatus::DeadLetter;
        } else {
            record.status = DeliveryStatus::Pending;
            record.available_at_ms = retry_at_ms.max(now_ms);
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_storage_key(&scope_key, record.available_at_ms, event_id.as_str()),
                b"1",
            )?;
        }

        put_record(&mut *transaction, &record)?;
        let output = snapshot(&record);
        transaction.commit()?;
        Ok(output)
    }
}

fn same_event_intent(existing: &EventEnvelope, incoming: &EventEnvelope) -> bool {
    existing.installation_id == incoming.installation_id
        && existing.project_id == incoming.project_id
        && existing.environment == incoming.environment
        && existing.event_type == incoming.event_type
        && existing.producer == incoming.producer
        && existing.causation_id == incoming.causation_id
        && existing.payload == incoming.payload
}

fn validate_worker_id(value: &str) -> Result<(), OutboxError> {
    if value.is_empty()
        || value.len() > MAX_WORKER_ID_BYTES
        || !value.is_ascii()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(OutboxError::InvalidField("worker_id"));
    }
    Ok(())
}

fn validate_lease_token(value: &str) -> Result<[u8; 32], OutboxError> {
    if !(MIN_LEASE_TOKEN_BYTES..=MAX_LEASE_TOKEN_BYTES).contains(&value.len())
        || !value.is_ascii()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(OutboxError::InvalidField("lease_token"));
    }
    let digest = Sha256::digest(value.as_bytes());
    let mut output = [0_u8; 32];
    output.copy_from_slice(&digest);
    Ok(output)
}

fn validate_lease_duration(value: u64) -> Result<(), OutboxError> {
    if !(MIN_LEASE_DURATION_MS..=MAX_LEASE_DURATION_MS).contains(&value) {
        return Err(OutboxError::InvalidLeaseDuration);
    }
    Ok(())
}

fn validate_error(value: &str) -> Result<(), OutboxError> {
    if value.is_empty() || value.len() > MAX_ERROR_BYTES || value.chars().any(char::is_control) {
        return Err(OutboxError::InvalidErrorText);
    }
    Ok(())
}

fn event_storage_key(scope: &str, event_id: &str) -> Vec<u8> {
    format!("{EVENT_PREFIX}{scope}/{event_id}").into_bytes()
}

fn idempotency_storage_key(scope: &str, key: &IdempotencyKey) -> Vec<u8> {
    let digest = Sha256::digest(key.as_str().as_bytes());
    format!("{IDEMPOTENCY_PREFIX}{scope}/{}", hex_digest(&digest)).into_bytes()
}

fn ready_storage_key(scope: &str, available_at_ms: u64, event_id: &str) -> Vec<u8> {
    format!("{READY_PREFIX}{scope}/{available_at_ms:020}/{event_id}").into_bytes()
}

fn scoped_index_prefix(prefix: &str, scope: &str) -> Vec<u8> {
    format!("{prefix}{scope}/").into_bytes()
}

fn lease_storage_key(scope: &str, expires_at_ms: u64, event_id: &str) -> Vec<u8> {
    format!("{LEASE_PREFIX}{scope}/{expires_at_ms:020}/{event_id}").into_bytes()
}

fn hex_digest(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn parse_index_key<'a>(
    key: &'a [u8],
    expected_prefix: &[u8],
) -> Result<(u64, &'a str), OutboxError> {
    let remainder = key
        .strip_prefix(expected_prefix)
        .ok_or(OutboxError::CorruptRecord)?;
    let remainder = std::str::from_utf8(remainder).map_err(|_| OutboxError::CorruptRecord)?;
    let (timestamp, event_id) = remainder
        .split_once('/')
        .ok_or(OutboxError::CorruptRecord)?;
    let timestamp = timestamp
        .parse::<u64>()
        .map_err(|_| OutboxError::CorruptRecord)?;
    EventId::new(event_id.to_owned()).map_err(|_| OutboxError::CorruptRecord)?;
    Ok((timestamp, event_id))
}

fn put_record(
    transaction: &mut dyn StorageTransaction,
    record: &StoredEvent,
) -> Result<(), OutboxError> {
    validate_stored_record(record)?;
    let bytes = serde_json::to_vec(record).map_err(|_| OutboxError::Serialization)?;
    transaction.put(
        STORAGE_NAMESPACE,
        &event_storage_key(&record.scope, record.envelope.id.as_str()),
        &bytes,
    )?;
    Ok(())
}

fn load_optional(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    event_id: &str,
) -> Result<Option<StoredEvent>, OutboxError> {
    let Some(bytes) = transaction.get(STORAGE_NAMESPACE, &event_storage_key(scope, event_id))?
    else {
        return Ok(None);
    };
    let record: StoredEvent =
        serde_json::from_slice(&bytes).map_err(|_| OutboxError::CorruptRecord)?;
    validate_stored_record(&record)?;
    if record.scope != scope || record.envelope.id.as_str() != event_id {
        return Err(OutboxError::CorruptRecord);
    }
    Ok(Some(record))
}

fn load_required(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    event_id: &str,
) -> Result<StoredEvent, OutboxError> {
    load_optional(transaction, scope, event_id)?.ok_or(OutboxError::NotFound)
}

fn validate_stored_record(record: &StoredEvent) -> Result<(), OutboxError> {
    record.envelope.validate()?;
    let expected_scope = EventScope::from_envelope(&record.envelope).storage_key();
    if record.scope != expected_scope
        || !(1..=MAX_ATTEMPTS).contains(&record.max_attempts)
        || record.attempts > record.max_attempts
        || (record.status == DeliveryStatus::Leased) != record.lease.is_some()
        || (record.status == DeliveryStatus::Published) != record.delivered_at_ms.is_some()
    {
        return Err(OutboxError::CorruptRecord);
    }
    if let Some(lease) = &record.lease {
        validate_worker_id(&lease.worker_id).map_err(|_| OutboxError::CorruptRecord)?;
    }
    if let Some(error) = &record.last_error {
        validate_error(error).map_err(|_| OutboxError::CorruptRecord)?;
    }
    Ok(())
}

fn verify_lease<'a>(
    record: &'a StoredEvent,
    worker_id: &str,
    token_digest: &[u8; 32],
    now_ms: u64,
) -> Result<&'a StoredLease, OutboxError> {
    if record.status != DeliveryStatus::Leased {
        return Err(OutboxError::NotLeased);
    }
    let lease = record.lease.as_ref().ok_or(OutboxError::NotLeased)?;
    let worker_matches = lease.worker_id == worker_id;
    let token_matches = bool::from(lease.token_digest.as_slice().ct_eq(token_digest.as_slice()));
    if !worker_matches || !token_matches {
        return Err(OutboxError::LeaseMismatch);
    }
    if lease.expires_at_ms <= now_ms {
        return Err(OutboxError::LeaseExpired);
    }
    Ok(lease)
}

fn recover_expired_leases(
    transaction: &mut dyn StorageTransaction,
    scope: &str,
    now_ms: u64,
) -> Result<(), OutboxError> {
    let prefix = scoped_index_prefix(LEASE_PREFIX, scope);
    let entries = transaction.scan_prefix(STORAGE_NAMESPACE, &prefix, MAX_STORAGE_SCAN_LIMIT)?;
    for entry in entries {
        let (expires_at_ms, event_id) = parse_index_key(&entry.key, &prefix)?;
        if expires_at_ms > now_ms {
            break;
        }
        let mut record = load_required(transaction, scope, event_id)?;
        let matching_lease = record.status == DeliveryStatus::Leased
            && record
                .lease
                .as_ref()
                .is_some_and(|lease| lease.expires_at_ms == expires_at_ms);
        transaction.delete(STORAGE_NAMESPACE, &entry.key)?;
        if !matching_lease {
            continue;
        }
        record.lease = None;
        record.updated_at_ms = now_ms;
        if record.attempts >= record.max_attempts {
            record.status = DeliveryStatus::DeadLetter;
            record.last_error = Some("delivery lease expired; retry budget exhausted".to_owned());
        } else {
            record.status = DeliveryStatus::Pending;
            record.available_at_ms = now_ms;
            transaction.put(
                STORAGE_NAMESPACE,
                &ready_storage_key(scope, now_ms, event_id),
                b"1",
            )?;
        }
        put_record(transaction, &record)?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod sqlite_integration_tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use otya_engine_core::Storage;
    use otya_engine_storage_sqlite::SqliteStore;
    use serde_json::json;

    fn root_user() -> bool {
        rustix::process::geteuid().is_root()
    }

    fn temporary_data_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "otya-events-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).expect("private test root should be created");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
            .expect("test root should be private");
        let data = root.join("data");
        fs::create_dir(&data).expect("private data directory should be created");
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))
            .expect("data directory should be private");
        data
    }

    fn scope(environment: ProjectEnvironment) -> EventScope {
        EventScope::new("install-001", Some("opoint".to_owned()), environment).unwrap()
    }

    fn event(
        id: &str,
        environment: ProjectEnvironment,
        idempotency_key: Option<&str>,
        payload: serde_json::Value,
    ) -> EventEnvelope {
        EventEnvelope::new(
            id,
            "install-001",
            Some("opoint".to_owned()),
            environment,
            "opoint.sale.completed",
            "org.otya.opoint",
            1_800_000_000_000,
            "request-sqlite-001",
            None,
            idempotency_key.map(str::to_owned),
            payload,
        )
        .unwrap()
    }

    #[test]
    fn event_and_business_record_survive_sqlite_reopen_as_one_commit() {
        if root_user() {
            return;
        }
        let data_dir = temporary_data_dir("atomic");
        let database = data_dir.join("engine.db");

        {
            let store = SqliteStore::open(&database).expect("SQLite store should initialize");
            let mut transaction = store.begin().expect("transaction should begin");
            transaction
                .put("opoint.sales", b"sale-001", b"created")
                .expect("business record should be staged");
            EventOutbox::publish_in(
                &mut *transaction,
                event(
                    "evt-sqlite-001",
                    ProjectEnvironment::Production,
                    Some("sale-001-created"),
                    json!({"sale_id":"sale-001"}),
                ),
                1_800_000_000_000,
                8,
            )
            .expect("event should be staged in the same transaction");
            transaction
                .commit()
                .expect("combined transaction should commit");
        }

        {
            let store =
                SqliteStore::open_existing(&database).expect("existing SQLite store should reopen");
            let outbox = EventOutbox::new(&store);
            let record = outbox
                .get(
                    &scope(ProjectEnvironment::Production),
                    &EventId::new("evt-sqlite-001").unwrap(),
                )
                .expect("event should load")
                .expect("event should persist");
            assert_eq!(record.status(), DeliveryStatus::Pending);
            assert_eq!(record.attempts(), 0);

            let mut transaction = store
                .begin()
                .expect("verification transaction should begin");
            assert_eq!(
                transaction
                    .get("opoint.sales", b"sale-001")
                    .expect("business record should read"),
                Some(b"created".to_vec())
            );
            transaction
                .commit()
                .expect("verification transaction should close");
        }

        let _ = fs::remove_dir_all(data_dir.parent().expect("temporary root should exist"));
    }

    #[test]
    fn sqlite_rolls_back_business_record_and_event_together() {
        if root_user() {
            return;
        }
        let data_dir = temporary_data_dir("rollback");
        let database = data_dir.join("engine.db");

        {
            let store = SqliteStore::open(&database).expect("SQLite store should initialize");
            let mut transaction = store.begin().expect("transaction should begin");
            transaction
                .put("opoint.sales", b"sale-rollback", b"created")
                .expect("business record should be staged");
            EventOutbox::publish_in(
                &mut *transaction,
                event(
                    "evt-sqlite-rollback",
                    ProjectEnvironment::Production,
                    None,
                    json!({"sale_id":"sale-rollback"}),
                ),
                1_800_000_000_000,
                8,
            )
            .expect("event should be staged");
            drop(transaction);
        }

        {
            let store =
                SqliteStore::open_existing(&database).expect("existing SQLite store should reopen");
            let outbox = EventOutbox::new(&store);
            assert!(
                outbox
                    .get(
                        &scope(ProjectEnvironment::Production),
                        &EventId::new("evt-sqlite-rollback").unwrap(),
                    )
                    .expect("event read should succeed")
                    .is_none()
            );
            let mut transaction = store
                .begin()
                .expect("verification transaction should begin");
            assert_eq!(
                transaction
                    .get("opoint.sales", b"sale-rollback")
                    .expect("business record read should succeed"),
                None
            );
            transaction.commit().expect("verification should close");
        }

        let _ = fs::remove_dir_all(data_dir.parent().expect("temporary root should exist"));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{Mutex, MutexGuard},
    };

    use super::*;
    use otya_engine_contracts::ProjectEnvironment;
    use serde_json::json;

    type Entries = BTreeMap<(String, Vec<u8>), Vec<u8>>;

    #[derive(Default)]
    struct MemoryStore {
        entries: Mutex<Entries>,
    }

    struct MemoryTransaction<'a> {
        guard: MutexGuard<'a, Entries>,
        working: Entries,
    }

    impl Storage for MemoryStore {
        fn begin(&self) -> Result<Box<dyn StorageTransaction + '_>, StorageError> {
            let guard = self
                .entries
                .lock()
                .map_err(|_| StorageError::Backend("test storage lock was poisoned".to_owned()))?;
            let working = guard.clone();
            Ok(Box::new(MemoryTransaction { guard, working }))
        }

        fn health_check(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    impl StorageTransaction for MemoryTransaction<'_> {
        fn get(&mut self, namespace: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StorageError> {
            Ok(self
                .working
                .get(&(namespace.to_owned(), key.to_vec()))
                .cloned())
        }

        fn put(&mut self, namespace: &str, key: &[u8], value: &[u8]) -> Result<(), StorageError> {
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
            if limit == 0 || limit > MAX_STORAGE_SCAN_LIMIT {
                return Err(StorageError::InvalidScanLimit);
            }
            Ok(self
                .working
                .iter()
                .filter(|((stored_namespace, key), _)| {
                    stored_namespace == namespace && key.starts_with(prefix)
                })
                .take(limit)
                .map(|((_, key), value)| otya_engine_core::StorageEntry {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect())
        }

        fn commit(self: Box<Self>) -> Result<(), StorageError> {
            let mut this = *self;
            *this.guard = std::mem::take(&mut this.working);
            Ok(())
        }
    }

    fn scope(environment: ProjectEnvironment) -> EventScope {
        EventScope::new("install-001", Some("opoint".to_owned()), environment).unwrap()
    }

    fn event(
        id: &str,
        environment: ProjectEnvironment,
        idempotency_key: Option<&str>,
        payload: serde_json::Value,
    ) -> EventEnvelope {
        EventEnvelope::new(
            id,
            "install-001",
            Some("opoint".to_owned()),
            environment,
            "opoint.sale.completed",
            "org.otya.opoint",
            1_800_000_000_000,
            "request-001",
            None,
            idempotency_key.map(str::to_owned),
            payload,
        )
        .unwrap()
    }

    const TOKEN_A: &str = "0123456789abcdefghijklmnopqrstuv";
    const TOKEN_B: &str = "abcdefghijklmnopqrstuv0123456789";

    #[test]
    fn persists_events_and_deduplicates_idempotent_replays() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        let first = outbox
            .publish(
                event(
                    "evt-001",
                    ProjectEnvironment::Production,
                    Some("sale-001"),
                    json!({"sale":1}),
                ),
                100,
                5,
            )
            .unwrap();
        assert!(first.inserted);
        assert_eq!(first.event.status(), DeliveryStatus::Pending);

        let replay = outbox
            .publish(
                event(
                    "evt-002",
                    ProjectEnvironment::Production,
                    Some("sale-001"),
                    json!({"sale":1}),
                ),
                200,
                5,
            )
            .unwrap();
        assert!(!replay.inserted);
        assert_eq!(replay.event.envelope().id.as_str(), "evt-001");
        assert_eq!(replay.event.created_at_ms(), 100);

        assert!(matches!(
            outbox.publish(
                event(
                    "evt-003",
                    ProjectEnvironment::Production,
                    Some("sale-001"),
                    json!({"sale":2})
                ),
                300,
                5,
            ),
            Err(OutboxError::IdempotencyConflict)
        ));
    }

    #[test]
    fn claims_only_due_events_from_the_exact_environment_and_acknowledges() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        outbox
            .publish(
                event("evt-stage", ProjectEnvironment::Staging, None, json!({})),
                100,
                5,
            )
            .unwrap();
        outbox
            .publish(
                event("evt-prod", ProjectEnvironment::Production, None, json!({})),
                100,
                5,
            )
            .unwrap();

        let staging = outbox
            .claim_next(
                &scope(ProjectEnvironment::Staging),
                "worker-a",
                TOKEN_A,
                100,
                5_000,
            )
            .unwrap()
            .unwrap();
        assert_eq!(staging.envelope().id.as_str(), "evt-stage");
        assert_eq!(staging.status(), DeliveryStatus::Leased);

        assert!(
            outbox
                .claim_next(
                    &scope(ProjectEnvironment::Staging),
                    "worker-b",
                    TOKEN_B,
                    100,
                    5_000
                )
                .unwrap()
                .is_none()
        );
        let production = outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-c",
                TOKEN_B,
                100,
                5_000,
            )
            .unwrap()
            .unwrap();
        assert_eq!(production.envelope().id.as_str(), "evt-prod");

        let delivered = outbox
            .acknowledge(
                &scope(ProjectEnvironment::Staging),
                &EventId::new("evt-stage").unwrap(),
                "worker-a",
                TOKEN_A,
                200,
            )
            .unwrap();
        assert_eq!(delivered.status(), DeliveryStatus::Published);
        assert_eq!(delivered.delivered_at_ms(), Some(200));
    }

    #[test]
    fn lost_worker_lease_is_recovered_and_redelivered() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        outbox
            .publish(
                event("evt-lease", ProjectEnvironment::Production, None, json!({})),
                0,
                3,
            )
            .unwrap();

        outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-a",
                TOKEN_A,
                0,
                1_000,
            )
            .unwrap()
            .unwrap();
        assert!(matches!(
            outbox.acknowledge(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-lease").unwrap(),
                "worker-a",
                TOKEN_A,
                1_000
            ),
            Err(OutboxError::LeaseExpired)
        ));

        let recovered = outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-b",
                TOKEN_B,
                1_000,
                1_000,
            )
            .unwrap()
            .unwrap();
        assert_eq!(recovered.attempts(), 2);
        assert_eq!(recovered.lease_worker_id(), Some("worker-b"));
        assert!(matches!(
            outbox.acknowledge(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-lease").unwrap(),
                "worker-a",
                TOKEN_A,
                1_001
            ),
            Err(OutboxError::LeaseMismatch) | Err(OutboxError::NotLeased)
        ));
    }

    #[test]
    fn retry_delays_event_and_exhausted_attempts_go_to_dead_letter() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        outbox
            .publish(
                event("evt-retry", ProjectEnvironment::Production, None, json!({})),
                0,
                2,
            )
            .unwrap();

        outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-a",
                TOKEN_A,
                0,
                1_000,
            )
            .unwrap()
            .unwrap();
        let retry = outbox
            .retry(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-retry").unwrap(),
                "worker-a",
                TOKEN_A,
                10,
                500,
                "temporary downstream failure",
            )
            .unwrap();
        assert_eq!(retry.status(), DeliveryStatus::Pending);
        assert!(
            outbox
                .claim_next(
                    &scope(ProjectEnvironment::Production),
                    "worker-b",
                    TOKEN_B,
                    499,
                    1_000
                )
                .unwrap()
                .is_none()
        );

        outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-b",
                TOKEN_B,
                500,
                1_000,
            )
            .unwrap()
            .unwrap();
        let dead = outbox
            .retry(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-retry").unwrap(),
                "worker-b",
                TOKEN_B,
                510,
                510,
                "delivery attempts exhausted",
            )
            .unwrap();
        assert_eq!(dead.status(), DeliveryStatus::DeadLetter);
        assert!(
            outbox
                .claim_next(
                    &scope(ProjectEnvironment::Production),
                    "worker-c",
                    TOKEN_A,
                    600,
                    1_000
                )
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn dead_letter_requires_explicit_redrive() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        outbox
            .publish(
                event(
                    "evt-redrive",
                    ProjectEnvironment::Production,
                    None,
                    json!({}),
                ),
                0,
                1,
            )
            .unwrap();
        outbox
            .claim_next(
                &scope(ProjectEnvironment::Production),
                "worker-a",
                TOKEN_A,
                0,
                1_000,
            )
            .unwrap()
            .unwrap();
        let dead = outbox
            .retry(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-redrive").unwrap(),
                "worker-a",
                TOKEN_A,
                10,
                10,
                "consumer unavailable",
            )
            .unwrap();
        assert_eq!(dead.status(), DeliveryStatus::DeadLetter);
        let redriven = outbox
            .redrive(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-redrive").unwrap(),
                20,
            )
            .unwrap();
        assert_eq!(redriven.status(), DeliveryStatus::Pending);
        assert_eq!(redriven.attempts(), 0);
        assert_eq!(redriven.last_error(), None);
    }

    #[test]
    fn event_and_business_write_commit_or_roll_back_together() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);

        {
            let mut transaction = storage.begin().unwrap();
            transaction
                .put("opoint.sales", b"sale-rollback", b"created")
                .unwrap();
            EventOutbox::publish_in(
                &mut *transaction,
                event(
                    "evt-rollback",
                    ProjectEnvironment::Production,
                    None,
                    json!({"sale_id":"sale-rollback"}),
                ),
                100,
                3,
            )
            .unwrap();
            // Drop without commit: the business record and event both roll back.
        }

        let scope = scope(ProjectEnvironment::Production);
        assert!(
            outbox
                .get(&scope, &EventId::new("evt-rollback").unwrap())
                .unwrap()
                .is_none()
        );
        let mut verify = storage.begin().unwrap();
        assert_eq!(verify.get("opoint.sales", b"sale-rollback").unwrap(), None);
        verify.commit().unwrap();

        let mut transaction = storage.begin().unwrap();
        transaction
            .put("opoint.sales", b"sale-commit", b"created")
            .unwrap();
        EventOutbox::publish_in(
            &mut *transaction,
            event(
                "evt-commit",
                ProjectEnvironment::Production,
                None,
                json!({"sale_id":"sale-commit"}),
            ),
            200,
            3,
        )
        .unwrap();
        transaction.commit().unwrap();

        assert!(
            outbox
                .get(&scope, &EventId::new("evt-commit").unwrap())
                .unwrap()
                .is_some()
        );
        let mut verify = storage.begin().unwrap();
        assert_eq!(
            verify.get("opoint.sales", b"sale-commit").unwrap(),
            Some(b"created".to_vec())
        );
        verify.commit().unwrap();
    }

    #[test]
    fn event_state_survives_outbox_recreation() {
        let storage = MemoryStore::default();
        EventOutbox::new(&storage)
            .publish(
                event(
                    "evt-persist",
                    ProjectEnvironment::Production,
                    None,
                    json!({"ok":true}),
                ),
                12,
                4,
            )
            .unwrap();

        let restored = EventOutbox::new(&storage)
            .get(
                &scope(ProjectEnvironment::Production),
                &EventId::new("evt-persist").unwrap(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(restored.status(), DeliveryStatus::Pending);
        assert_eq!(restored.created_at_ms(), 12);
        assert_eq!(restored.envelope().payload, json!({"ok":true}));
    }

    #[test]
    fn invalid_lease_material_and_attempt_limits_are_rejected() {
        let storage = MemoryStore::default();
        let outbox = EventOutbox::new(&storage);
        assert!(matches!(
            outbox.publish(
                event(
                    "evt-invalid",
                    ProjectEnvironment::Production,
                    None,
                    json!({})
                ),
                0,
                0
            ),
            Err(OutboxError::InvalidAttemptCount)
        ));
        assert!(matches!(
            outbox.claim_next(
                &scope(ProjectEnvironment::Production),
                "worker",
                "short",
                0,
                1_000
            ),
            Err(OutboxError::InvalidField("lease_token"))
        ));
        assert!(matches!(
            outbox.claim_next(
                &scope(ProjectEnvironment::Production),
                "worker",
                TOKEN_A,
                0,
                999
            ),
            Err(OutboxError::InvalidLeaseDuration)
        ));
    }
}
