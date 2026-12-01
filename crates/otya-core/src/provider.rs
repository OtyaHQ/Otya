use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderScope {
    pub application_id: String,
    pub environment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResourceIdentity {
    pub kind: String,
    pub name: String,
    pub external_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderInventory {
    pub provider: String,
    pub account_id: String,
    pub resources: Vec<ResourceIdentity>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider authentication failed")]
    Unauthorized,
    #[error("provider permission is missing: {0}")]
    MissingPermission(String),
    #[error("provider does not support this resource or operation: {0}")]
    Unsupported(String),
    #[error("provider request failed: {0}")]
    RequestFailed(String),
    #[error("provider response could not be validated: {0}")]
    InvalidResponse(String),
}

/// Read-only provider contract for the first control-plane milestone.
///
/// Mutations are intentionally not part of this interface yet. A future apply contract
/// must take a reviewed plan, explicit approval evidence, and an auditable operation id.
pub trait InfrastructureProvider: Send + Sync {
    fn inspect(&self, scope: &ProviderScope) -> Result<ProviderInventory, ProviderError>;
}
