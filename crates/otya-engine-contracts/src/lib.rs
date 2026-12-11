#![forbid(unsafe_code)]

//! Versioned, product-neutral contracts for communication between Otya
//! installations, applications, services and provider adapters.
//!
//! These types define data shape and validation. They do not authenticate a
//! principal, verify a token/signature, grant a capability, persist an event,
//! or make an untrusted serialized context trustworthy. A receiving host must
//! authenticate the transport and reconstruct/verify authority from its own
//! trusted identity and policy services before acting on this metadata.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current major version of the cross-product contract family.
pub const PLATFORM_CONTRACT_VERSION: u32 = 1;
/// Version of serialized event envelopes.
pub const EVENT_ENVELOPE_VERSION: u16 = 1;
/// Version of serialized audit records.
pub const AUDIT_RECORD_VERSION: u16 = 1;
/// Version of serialized execution contexts.
pub const EXECUTION_CONTEXT_VERSION: u16 = 1;

pub const MAX_IDENTIFIER_BYTES: usize = 128;
pub const MAX_EVENT_TYPE_BYTES: usize = 128;
pub const MAX_CAPABILITY_ID_BYTES: usize = 96;
pub const MAX_IDEMPOTENCY_KEY_BYTES: usize = 128;
pub const MAX_EVENT_PAYLOAD_BYTES: usize = 256 * 1024;
pub const MAX_AUDIT_REASON_BYTES: usize = 256;
pub const MAX_ERROR_MESSAGE_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectEnvironment {
    Development,
    Staging,
    Production,
}

macro_rules! stable_identifier {
    ($name:ident, $field:literal) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, ContractError> {
                let value = value.into();
                validate_stable_identifier($field, &value)?;
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = ContractError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

stable_identifier!(InstallationId, "installation ID");
stable_identifier!(ProjectId, "project ID");
stable_identifier!(ComponentId, "component ID");
stable_identifier!(PrincipalId, "principal ID");
stable_identifier!(CorrelationId, "correlation ID");
stable_identifier!(EventId, "event ID");
stable_identifier!(ResourceId, "resource ID");

/// A least-privilege capability name such as `opoint.inventory.read`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CapabilityId(String);

impl CapabilityId {
    pub fn new(value: impl Into<String>) -> Result<Self, ContractError> {
        let value = value.into();
        validate_dotted_identifier("capability", &value, MAX_CAPABILITY_ID_BYTES)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CapabilityId {
    type Error = ContractError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<CapabilityId> for String {
    fn from(value: CapabilityId) -> Self {
        value.0
    }
}

/// A stable event name such as `opoint.sale.completed`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EventType(String);

impl EventType {
    pub fn new(value: impl Into<String>) -> Result<Self, ContractError> {
        let value = value.into();
        validate_dotted_identifier("event type", &value, MAX_EVENT_TYPE_BYTES)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for EventType {
    type Error = ContractError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<EventType> for String {
    fn from(value: EventType) -> Self {
        value.0
    }
}

/// Opaque idempotency key. It must not contain credentials or personal data.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    pub fn new(value: impl Into<String>) -> Result<Self, ContractError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > MAX_IDEMPOTENCY_KEY_BYTES
            || !value.is_ascii()
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        {
            return Err(ContractError::InvalidIdentifier("idempotency key"));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for IdempotencyKey {
    type Error = ContractError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<IdempotencyKey> for String {
    fn from(value: IdempotencyKey) -> Self {
        value.0
    }
}

fn validate_stable_identifier(field: &'static str, value: &str) -> Result<(), ContractError> {
    if value.is_empty() || value.len() > MAX_IDENTIFIER_BYTES || !value.is_ascii() {
        return Err(ContractError::InvalidIdentifier(field));
    }

    let mut previous_separator = true;
    for byte in value.bytes() {
        let separator = matches!(byte, b'.' | b'_' | b'-' | b':');
        if separator && previous_separator {
            return Err(ContractError::InvalidIdentifier(field));
        }
        if !separator && !byte.is_ascii_alphanumeric() {
            return Err(ContractError::InvalidIdentifier(field));
        }
        previous_separator = separator;
    }
    if previous_separator {
        return Err(ContractError::InvalidIdentifier(field));
    }
    Ok(())
}

fn validate_dotted_identifier(
    field: &'static str,
    value: &str,
    maximum: usize,
) -> Result<(), ContractError> {
    if value.is_empty()
        || value.len() > maximum
        || !value.is_ascii()
        || !value.split('.').all(|part| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_lowercase()
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
    {
        return Err(ContractError::InvalidIdentifier(field));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Person,
    Service,
    Operator,
    System,
}

/// Authenticated actor identity. This describes a verified identity but is
/// not itself proof of authentication.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub kind: ActorKind,
    pub id: PrincipalId,
}

impl Actor {
    pub fn person(id: impl Into<String>) -> Result<Self, ContractError> {
        Ok(Self {
            kind: ActorKind::Person,
            id: PrincipalId::new(id)?,
        })
    }

    pub fn service(id: impl Into<String>) -> Result<Self, ContractError> {
        Ok(Self {
            kind: ActorKind::Service,
            id: PrincipalId::new(id)?,
        })
    }

    pub fn operator(id: impl Into<String>) -> Result<Self, ContractError> {
        Ok(Self {
            kind: ActorKind::Operator,
            id: PrincipalId::new(id)?,
        })
    }

    pub fn system(id: impl Into<String>) -> Result<Self, ContractError> {
        Ok(Self {
            kind: ActorKind::System,
            id: PrincipalId::new(id)?,
        })
    }
}

/// Verified execution metadata passed between trusted services. A consumer
/// must authenticate the caller/transport and authorize the request itself;
/// serialized fields must never be accepted directly from a public client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionContext {
    pub contract_version: u16,
    pub installation_id: InstallationId,
    pub project_id: ProjectId,
    pub environment: ProjectEnvironment,
    pub calling_component_id: ComponentId,
    pub audience: ComponentId,
    pub actor: Actor,
    pub correlation_id: CorrelationId,
    #[serde(default)]
    pub capabilities: Vec<CapabilityId>,
}

impl ExecutionContext {
    #[allow(clippy::too_many_arguments)]
    pub fn new<I, C>(
        installation_id: impl Into<String>,
        project_id: impl Into<String>,
        environment: ProjectEnvironment,
        calling_component_id: impl Into<String>,
        audience: impl Into<String>,
        actor: Actor,
        correlation_id: impl Into<String>,
        capabilities: I,
    ) -> Result<Self, ContractError>
    where
        I: IntoIterator<Item = C>,
        C: Into<String>,
    {
        let mut grants = BTreeSet::new();
        for capability in capabilities {
            grants.insert(CapabilityId::new(capability)?);
        }
        Ok(Self {
            contract_version: EXECUTION_CONTEXT_VERSION,
            installation_id: InstallationId::new(installation_id)?,
            project_id: ProjectId::new(project_id)?,
            environment,
            calling_component_id: ComponentId::new(calling_component_id)?,
            audience: ComponentId::new(audience)?,
            actor,
            correlation_id: CorrelationId::new(correlation_id)?,
            capabilities: grants.into_iter().collect(),
        })
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        if self.contract_version != EXECUTION_CONTEXT_VERSION {
            return Err(ContractError::UnsupportedVersion {
                family: "execution_context",
                received: u32::from(self.contract_version),
                supported: u32::from(EXECUTION_CONTEXT_VERSION),
            });
        }
        let mut seen = BTreeSet::new();
        for capability in &self.capabilities {
            if !seen.insert(capability) {
                return Err(ContractError::DuplicateCapability(
                    capability.as_str().to_owned(),
                ));
            }
        }
        Ok(())
    }

    pub fn validate_for(
        &self,
        expected_audience: &ComponentId,
        expected_environment: ProjectEnvironment,
        required_capabilities: &[CapabilityId],
    ) -> Result<(), ContractError> {
        self.validate()?;
        if &self.audience != expected_audience {
            return Err(ContractError::AudienceMismatch);
        }
        if self.environment != expected_environment {
            return Err(ContractError::EnvironmentMismatch);
        }
        for required in required_capabilities {
            if !self.capabilities.contains(required) {
                return Err(ContractError::MissingCapability(
                    required.as_str().to_owned(),
                ));
            }
        }
        Ok(())
    }

    pub fn has_capability(&self, capability: &CapabilityId) -> bool {
        self.capabilities.contains(capability)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventEnvelope {
    pub envelope_version: u16,
    pub id: EventId,
    pub installation_id: InstallationId,
    pub project_id: Option<ProjectId>,
    pub environment: ProjectEnvironment,
    pub event_type: EventType,
    pub producer: ComponentId,
    pub occurred_at_unix_ms: u64,
    pub correlation_id: CorrelationId,
    pub causation_id: Option<EventId>,
    pub idempotency_key: Option<IdempotencyKey>,
    pub payload: serde_json::Value,
}

impl EventEnvelope {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        installation_id: impl Into<String>,
        project_id: Option<String>,
        environment: ProjectEnvironment,
        event_type: impl Into<String>,
        producer: impl Into<String>,
        occurred_at_unix_ms: u64,
        correlation_id: impl Into<String>,
        causation_id: Option<String>,
        idempotency_key: Option<String>,
        payload: serde_json::Value,
    ) -> Result<Self, ContractError> {
        let envelope = Self {
            envelope_version: EVENT_ENVELOPE_VERSION,
            id: EventId::new(id)?,
            installation_id: InstallationId::new(installation_id)?,
            project_id: project_id.map(ProjectId::new).transpose()?,
            environment,
            event_type: EventType::new(event_type)?,
            producer: ComponentId::new(producer)?,
            occurred_at_unix_ms,
            correlation_id: CorrelationId::new(correlation_id)?,
            causation_id: causation_id.map(EventId::new).transpose()?,
            idempotency_key: idempotency_key.map(IdempotencyKey::new).transpose()?,
            payload,
        };
        envelope.validate()?;
        Ok(envelope)
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        if self.envelope_version != EVENT_ENVELOPE_VERSION {
            return Err(ContractError::UnsupportedVersion {
                family: "event_envelope",
                received: u32::from(self.envelope_version),
                supported: u32::from(EVENT_ENVELOPE_VERSION),
            });
        }
        let size = serde_json::to_vec(&self.payload)
            .map_err(|_| ContractError::PayloadSerialization)?
            .len();
        if size > MAX_EVENT_PAYLOAD_BYTES {
            return Err(ContractError::PayloadTooLarge {
                actual: size,
                maximum: MAX_EVENT_PAYLOAD_BYTES,
            });
        }
        Ok(())
    }
}

/// Resource affected by an audit event. The ID is opaque and owned by the
/// product that owns the underlying record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceRef {
    pub resource_type: String,
    pub resource_id: ResourceId,
}

impl ResourceRef {
    pub fn new(
        resource_type: impl Into<String>,
        resource_id: impl Into<String>,
    ) -> Result<Self, ContractError> {
        let resource_type = resource_type.into();
        validate_dotted_identifier("resource type", &resource_type, MAX_EVENT_TYPE_BYTES)?;
        Ok(Self {
            resource_type,
            resource_id: ResourceId::new(resource_id)?,
        })
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        validate_dotted_identifier("resource type", &self.resource_type, MAX_EVENT_TYPE_BYTES)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Allowed,
    Denied,
    Succeeded,
    Failed,
    Requested,
}

/// Product-neutral audit record. The owning product remains responsible for
/// business meaning, retention, privacy classification and durable storage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditRecord {
    pub record_version: u16,
    pub id: EventId,
    pub installation_id: InstallationId,
    pub project_id: Option<ProjectId>,
    pub environment: ProjectEnvironment,
    pub occurred_at_unix_ms: u64,
    pub actor: Actor,
    pub action: CapabilityId,
    pub target: ResourceRef,
    pub outcome: AuditOutcome,
    pub correlation_id: CorrelationId,
    pub reason_code: Option<String>,
}

impl AuditRecord {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        installation_id: impl Into<String>,
        project_id: Option<String>,
        environment: ProjectEnvironment,
        occurred_at_unix_ms: u64,
        actor: Actor,
        action: impl Into<String>,
        target: ResourceRef,
        outcome: AuditOutcome,
        correlation_id: impl Into<String>,
        reason_code: Option<String>,
    ) -> Result<Self, ContractError> {
        let reason_code = reason_code
            .map(|value| {
                if value.is_empty()
                    || value.len() > MAX_AUDIT_REASON_BYTES
                    || !value.is_ascii()
                    || value
                        .bytes()
                        .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
                {
                    Err(ContractError::InvalidField("audit reason code"))
                } else {
                    Ok(value)
                }
            })
            .transpose()?;
        Ok(Self {
            record_version: AUDIT_RECORD_VERSION,
            id: EventId::new(id)?,
            installation_id: InstallationId::new(installation_id)?,
            project_id: project_id.map(ProjectId::new).transpose()?,
            environment,
            occurred_at_unix_ms,
            actor,
            action: CapabilityId::new(action)?,
            target,
            outcome,
            correlation_id: CorrelationId::new(correlation_id)?,
            reason_code,
        })
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        if self.record_version != AUDIT_RECORD_VERSION {
            return Err(ContractError::UnsupportedVersion {
                family: "audit_record",
                received: u32::from(self.record_version),
                supported: u32::from(AUDIT_RECORD_VERSION),
            });
        }
        self.target.validate()?;
        if self.reason_code.as_ref().is_some_and(|reason| {
            reason.is_empty()
                || reason.len() > MAX_AUDIT_REASON_BYTES
                || !reason.is_ascii()
                || reason
                    .bytes()
                    .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        }) {
            return Err(ContractError::InvalidField("audit reason code"));
        }
        Ok(())
    }
}

/// Stable cross-service error response. The message is safe for the intended
/// caller; internal provider payloads, stack traces and secrets do not belong
/// in this record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceError {
    pub contract_version: u16,
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub correlation_id: CorrelationId,
}

impl ServiceError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        retryable: bool,
        correlation_id: impl Into<String>,
    ) -> Result<Self, ContractError> {
        let code = code.into();
        validate_dotted_identifier("error code", &code, 96)?;
        let message = message.into();
        if message.is_empty()
            || message.len() > MAX_ERROR_MESSAGE_BYTES
            || message.chars().any(char::is_control)
        {
            return Err(ContractError::InvalidField("service error message"));
        }
        Ok(Self {
            contract_version: PLATFORM_CONTRACT_VERSION as u16,
            code,
            message,
            retryable,
            correlation_id: CorrelationId::new(correlation_id)?,
        })
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        if u32::from(self.contract_version) != PLATFORM_CONTRACT_VERSION {
            return Err(ContractError::UnsupportedVersion {
                family: "service_error",
                received: u32::from(self.contract_version),
                supported: PLATFORM_CONTRACT_VERSION,
            });
        }
        validate_dotted_identifier("error code", &self.code, 96)?;
        if self.message.is_empty()
            || self.message.len() > MAX_ERROR_MESSAGE_BYTES
            || self.message.chars().any(char::is_control)
        {
            return Err(ContractError::InvalidField("service error message"));
        }
        Ok(())
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ContractError {
    #[error("invalid {0}")]
    InvalidIdentifier(&'static str),
    #[error("invalid contract field: {0}")]
    InvalidField(&'static str),
    #[error("{family} contract version {received} is unsupported; this build supports {supported}")]
    UnsupportedVersion {
        family: &'static str,
        received: u32,
        supported: u32,
    },
    #[error("execution context audience does not match the receiving component")]
    AudienceMismatch,
    #[error("execution context environment does not match the receiving environment")]
    EnvironmentMismatch,
    #[error("execution context is missing required capability: {0}")]
    MissingCapability(String),
    #[error("execution context contains duplicate capability: {0}")]
    DuplicateCapability(String),
    #[error("event payload could not be serialized")]
    PayloadSerialization,
    #[error("event payload is {actual} bytes; maximum is {maximum}")]
    PayloadTooLarge { actual: usize, maximum: usize },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn execution_context() -> ExecutionContext {
        ExecutionContext::new(
            "install-001",
            "opoint",
            ProjectEnvironment::Staging,
            "org.otya.end",
            "org.otya.opoint",
            Actor::person("3id35189").unwrap(),
            "request-001",
            [
                "opoint.inventory.read",
                "opoint.sales.create",
                "opoint.inventory.read",
            ],
        )
        .unwrap()
    }

    #[test]
    fn stable_identifiers_reject_paths_and_invalid_separators() {
        assert!(ProjectId::new("opoint/other").is_err());
        assert!(ProjectId::new("../opoint").is_err());
        assert!(ProjectId::new("project..one").is_err());
        assert!(ProjectId::new("project-001").is_ok());
    }

    #[test]
    fn capability_ids_are_validated_and_deduplicated_in_contexts() {
        assert!(CapabilityId::new("opoint.sales.read").is_ok());
        assert!(CapabilityId::new("Opoint.Sales.Read").is_err());
        assert!(CapabilityId::new("opoint..sales").is_err());
        assert!(CapabilityId::new("opoint.sales.*").is_err());
        let context = execution_context();
        assert_eq!(context.capabilities.len(), 2);
        assert!(context.has_capability(&CapabilityId::new("opoint.sales.create").unwrap()));
    }

    #[test]
    fn execution_context_checks_audience_and_required_grants() {
        let context = execution_context();
        let expected = ComponentId::new("org.otya.opoint").unwrap();
        assert!(
            context
                .validate_for(
                    &expected,
                    ProjectEnvironment::Staging,
                    &[CapabilityId::new("opoint.inventory.read").unwrap()]
                )
                .is_ok()
        );
        assert_eq!(
            context.validate_for(
                &ComponentId::new("org.otya.other").unwrap(),
                ProjectEnvironment::Staging,
                &[]
            ),
            Err(ContractError::AudienceMismatch)
        );
        assert_eq!(
            context.validate_for(&expected, ProjectEnvironment::Production, &[]),
            Err(ContractError::EnvironmentMismatch)
        );
        assert!(matches!(
            context.validate_for(
                &expected,
                ProjectEnvironment::Staging,
                &[CapabilityId::new("opoint.payments.refund").unwrap()]
            ),
            Err(ContractError::MissingCapability(_))
        ));
    }

    #[test]
    fn deserialized_execution_context_rejects_duplicate_grants() {
        let mut context = execution_context();
        context
            .capabilities
            .push(CapabilityId::new("opoint.sales.create").unwrap());
        assert!(matches!(
            context.validate(),
            Err(ContractError::DuplicateCapability(_))
        ));
    }

    #[test]
    fn deserialized_audit_records_validate_nested_resource_fields() {
        let mut record = AuditRecord::new(
            "audit-0002",
            "install-001",
            Some("opoint".to_owned()),
            ProjectEnvironment::Staging,
            2,
            Actor::person("3id35189").unwrap(),
            "opoint.sale.approve",
            ResourceRef::new("opoint.sale", "sale-009").unwrap(),
            AuditOutcome::Succeeded,
            "req-0003",
            None,
        )
        .unwrap();
        record.target.resource_type = "opoint..sale".to_owned();
        assert!(matches!(
            record.validate(),
            Err(ContractError::InvalidIdentifier("resource type"))
        ));
    }

    #[test]
    fn serde_rejects_invalid_identifier_values() {
        assert!(serde_json::from_str::<ProjectId>(r#""../other""#).is_err());
        assert!(serde_json::from_str::<CapabilityId>(r#""opoint.*""#).is_err());
    }

    #[test]
    fn event_envelope_round_trips_with_correlation_and_idempotency() {
        let event = EventEnvelope::new(
            "evt-0001",
            "install-001",
            Some("opoint".to_owned()),
            ProjectEnvironment::Production,
            "opoint.sale.completed",
            "org.otya.opoint",
            1_800_000_000_000,
            "req-0001",
            None,
            Some("sale-0001-posted".to_owned()),
            json!({"sale_id":"sale-001","amount_minor":125000}),
        )
        .unwrap();
        let encoded = serde_json::to_vec(&event).unwrap();
        let decoded: EventEnvelope = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded, event);
        assert!(decoded.validate().is_ok());
    }

    #[test]
    fn rejects_oversized_event_payloads() {
        let result = EventEnvelope::new(
            "evt-0002",
            "install-001",
            Some("opoint".to_owned()),
            ProjectEnvironment::Production,
            "opoint.sale.created",
            "org.otya.opoint",
            1,
            "req-0002",
            None,
            None,
            json!({"large":"x".repeat(MAX_EVENT_PAYLOAD_BYTES)}),
        );
        assert!(matches!(result, Err(ContractError::PayloadTooLarge { .. })));
    }

    #[test]
    fn audit_record_is_versioned_and_contains_only_reference_identifiers() {
        let record = AuditRecord::new(
            "audit-0001",
            "install-001",
            Some("opoint".to_owned()),
            ProjectEnvironment::Production,
            1_800_000_000_100,
            Actor::person("3id35189").unwrap(),
            "opoint.sale.approve",
            ResourceRef::new("opoint.sale", "sale-009").unwrap(),
            AuditOutcome::Succeeded,
            "req-0003",
            Some("approved".to_owned()),
        )
        .unwrap();
        assert!(record.validate().is_ok());
        let encoded = serde_json::to_string(&record).unwrap();
        assert!(encoded.contains("3id35189"));
        assert!(!encoded.contains("access_token"));
    }

    #[test]
    fn service_error_rejects_control_characters_and_uses_versioned_codes() {
        assert!(
            ServiceError::new(
                "opoint.payment.unknown",
                "Provider status is being checked.",
                true,
                "req-0004"
            )
            .is_ok()
        );
        assert!(
            ServiceError::new("opoint.payment.unknown", "safe\nnot safe", true, "req-0004")
                .is_err()
        );
    }
}
