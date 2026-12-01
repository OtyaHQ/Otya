use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEPLOYMENT_SCHEMA_VERSION: &str = "otya.deployment/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentManifest {
    pub schema_version: String,
    pub application: ApplicationSpec,
    pub deployment: DeploymentSpec,
    pub resources: Vec<ResourceSpec>,
    #[serde(default)]
    pub secrets: Vec<SecretRequirement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationSpec {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentSpec {
    pub provider: ProviderKind,
    pub profile: DeploymentProfile,
    pub environment: Environment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Cloudflare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentProfile {
    CustomerOwnedStandalone,
    OtyaEcosystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    Development,
    Staging,
    Production,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Worker,
    D1Database,
    R2Bucket,
    KvNamespace,
    Queue,
    DurableObjectNamespace,
    CustomDomain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSpec {
    pub id: String,
    pub kind: ResourceKind,
    pub name: String,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub bindings: Vec<BindingSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingSpec {
    pub name: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretRequirement {
    pub name: String,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for ValidationIssue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.path, self.message)
    }
}

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("invalid TOML manifest: {0}")]
    Toml(#[from] toml::de::Error),
    #[error(
        "manifest validation failed: {}",
        .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
    )]
    Validation(Vec<ValidationIssue>),
}

impl DeploymentManifest {
    pub fn from_toml(input: &str) -> Result<Self, ManifestError> {
        let manifest: Self = toml::from_str(input)?;
        manifest.validate().map_err(ManifestError::Validation)?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), Vec<ValidationIssue>> {
        let mut issues = Vec::new();

        if self.schema_version != DEPLOYMENT_SCHEMA_VERSION {
            issues.push(issue(
                "schema_version",
                format!(
                    "expected {DEPLOYMENT_SCHEMA_VERSION}, found {}",
                    self.schema_version
                ),
            ));
        }

        if !is_slug(&self.application.id, 63) {
            issues.push(issue(
                "application.id",
                "must be a lowercase identifier containing letters, digits and hyphens",
            ));
        }

        if self.application.name.trim().is_empty()
            || self.application.name.len() > 120
            || self.application.name.chars().any(char::is_control)
        {
            issues.push(issue(
                "application.name",
                "must be non-empty, at most 120 bytes and contain no control characters",
            ));
        }

        if semver::Version::parse(&self.application.version).is_err() {
            issues.push(issue(
                "application.version",
                "must be a valid semantic version such as 0.1.0",
            ));
        }

        if self.resources.is_empty() {
            issues.push(issue("resources", "at least one resource must be declared"));
        }

        let mut resource_ids = HashSet::new();
        let mut resource_keys = HashSet::new();
        for (index, resource) in self.resources.iter().enumerate() {
            let path = format!("resources[{index}]");

            if !is_slug(&resource.id, 63) {
                issues.push(issue(
                    format!("{path}.id"),
                    "must be a lowercase identifier containing letters, digits and hyphens",
                ));
            }

            if !resource_ids.insert(resource.id.as_str()) {
                issues.push(issue(format!("{path}.id"), "resource id is duplicated"));
            }

            let valid_name = match &resource.kind {
                ResourceKind::CustomDomain => is_domain(&resource.name),
                _ => is_slug(&resource.name, 63),
            };
            if !valid_name {
                issues.push(issue(
                    format!("{path}.name"),
                    "must be a valid lowercase Cloudflare resource name or hostname",
                ));
            }

            if !resource_keys.insert((&resource.kind, resource.name.as_str())) {
                issues.push(issue(
                    format!("{path}.name"),
                    "the same resource kind and provider name are declared more than once",
                ));
            }

            if !resource.bindings.is_empty() && resource.kind != ResourceKind::Worker {
                issues.push(issue(
                    format!("{path}.bindings"),
                    "bindings may only be declared on Worker resources",
                ));
            }

            let mut binding_names = HashSet::new();
            for (binding_index, binding) in resource.bindings.iter().enumerate() {
                let binding_path = format!("{path}.bindings[{binding_index}]");
                if !is_binding_name(&binding.name) {
                    issues.push(issue(
                        format!("{binding_path}.name"),
                        "must start with an uppercase letter and contain only uppercase letters, digits or underscores",
                    ));
                }
                if !binding_names.insert(binding.name.as_str()) {
                    issues.push(issue(
                        format!("{binding_path}.name"),
                        "binding name is duplicated on this Worker",
                    ));
                }
                if binding.target == resource.id {
                    issues.push(issue(
                        format!("{binding_path}.target"),
                        "a resource cannot bind to itself",
                    ));
                }
            }
        }

        if !self
            .resources
            .iter()
            .any(|resource| resource.kind == ResourceKind::Worker)
        {
            issues.push(issue("resources", "at least one Worker must be declared"));
        }

        for (index, resource) in self.resources.iter().enumerate() {
            for (binding_index, binding) in resource.bindings.iter().enumerate() {
                if !resource_ids.contains(binding.target.as_str()) {
                    issues.push(issue(
                        format!("resources[{index}].bindings[{binding_index}].target"),
                        format!("unknown resource id '{}'", binding.target),
                    ));
                }
            }
        }

        let mut secret_names = HashSet::new();
        for (index, secret) in self.secrets.iter().enumerate() {
            if !is_secret_name(&secret.name) {
                issues.push(issue(
                    format!("secrets[{index}].name"),
                    "must be an uppercase environment variable name",
                ));
            }
            if !secret_names.insert(secret.name.as_str()) {
                issues.push(issue(
                    format!("secrets[{index}].name"),
                    "secret requirement is duplicated",
                ));
            }
            if secret.description.len() > 256
                || secret.description.chars().any(char::is_control)
            {
                issues.push(issue(
                    format!("secrets[{index}].description"),
                    "must be at most 256 bytes and contain no control characters",
                ));
            }
        }

        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    }
}

fn issue(path: impl Into<String>, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue {
        path: path.into(),
        message: message.into(),
    }
}

fn default_true() -> bool {
    true
}

fn is_slug(value: &str, max_len: usize) -> bool {
    if value.is_empty() || value.len() > max_len {
        return false;
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    if !bytes[bytes.len() - 1].is_ascii_lowercase()
        && !bytes[bytes.len() - 1].is_ascii_digit()
    {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn is_binding_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(character) if character.is_ascii_uppercase())
        && chars.all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}

fn is_secret_name(value: &str) -> bool {
    is_binding_name(value)
}

fn is_domain(value: &str) -> bool {
    if value.len() > 253
        || !value.contains('.')
        || value.starts_with('.')
        || value.ends_with('.')
    {
        return false;
    }

    value.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
schema_version = "otya.deployment/v1"

[application]
id = "sample-app"
name = "Sample App"
version = "0.1.0"

[deployment]
provider = "cloudflare"
profile = "customer_owned_standalone"
environment = "development"

[[resources]]
id = "api"
kind = "worker"
name = "sample-api"

[[resources.bindings]]
name = "DB"
target = "database"

[[resources]]
id = "database"
kind = "d1_database"
name = "sample-db"

[[secrets]]
name = "SESSION_SIGNING_KEY"
required = true
description = "Application session signing key."
"#;

    #[test]
    fn accepts_a_valid_manifest() {
        let manifest = DeploymentManifest::from_toml(VALID).expect("valid manifest");
        assert_eq!(manifest.application.id, "sample-app");
        assert_eq!(manifest.resources.len(), 2);
        assert_eq!(
            manifest.deployment.profile,
            DeploymentProfile::CustomerOwnedStandalone
        );
    }

    #[test]
    fn rejects_a_binding_to_a_missing_resource() {
        let invalid = VALID.replace("target = \"database\"", "target = \"missing-db\"");
        let error = DeploymentManifest::from_toml(&invalid).expect_err("unknown target");
        assert!(error.to_string().contains("unknown resource id"));
    }

    #[test]
    fn rejects_unknown_fields_including_secret_values() {
        let invalid = VALID.replace(
            "required = true\ndescription = \"Application session signing key.\"",
            "required = true\ndescription = \"Application session signing key.\"\nvalue = \"do-not-accept\"",
        );
        assert!(DeploymentManifest::from_toml(&invalid).is_err());
    }

    #[test]
    fn rejects_invalid_semantic_versions() {
        let invalid = VALID.replace("version = \"0.1.0\"", "version = \"latest\"");
        let error = DeploymentManifest::from_toml(&invalid).expect_err("invalid version");
        assert!(error.to_string().contains("semantic version"));
    }
}
