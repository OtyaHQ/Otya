use std::collections::HashSet;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeploymentManifest {
    pub schema_version: u32,
    pub application: ApplicationSpec,
    pub deployment: DeploymentSpec,
    #[serde(default)]
    pub resources: Vec<ResourceSpec>,
    #[serde(default)]
    pub secrets: Vec<SecretReference>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApplicationSpec {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeploymentSpec {
    pub profile: DeploymentProfile,
    pub environment: Environment,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentProfile {
    CustomerOwnedStandalone,
    OtyaEcosystem,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    Development,
    Staging,
    Production,
}

/// Secret references contain names and target Workers only. Values never belong in manifests.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecretReference {
    pub name: String,
    pub worker: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResourceSpec {
    Worker {
        name: String,
        entrypoint: String,
    },
    D1 {
        name: String,
        binding: String,
        worker: String,
        migrations_dir: String,
    },
    R2 {
        name: String,
        binding: String,
        worker: String,
    },
    Kv {
        name: String,
        binding: String,
        worker: String,
    },
    Queue {
        name: String,
        binding: String,
        worker: String,
    },
}

impl ResourceSpec {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Worker { .. } => "worker",
            Self::D1 { .. } => "d1",
            Self::R2 { .. } => "r2",
            Self::Kv { .. } => "kv",
            Self::Queue { .. } => "queue",
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Worker { name, .. }
            | Self::D1 { name, .. }
            | Self::R2 { name, .. }
            | Self::Kv { name, .. }
            | Self::Queue { name, .. } => name,
        }
    }

    pub fn binding(&self) -> Option<&str> {
        match self {
            Self::Worker { .. } => None,
            Self::D1 { binding, .. }
            | Self::R2 { binding, .. }
            | Self::Kv { binding, .. }
            | Self::Queue { binding, .. } => Some(binding),
        }
    }

    pub fn target_worker(&self) -> Option<&str> {
        match self {
            Self::Worker { .. } => None,
            Self::D1 { worker, .. }
            | Self::R2 { worker, .. }
            | Self::Kv { worker, .. }
            | Self::Queue { worker, .. } => Some(worker),
        }
    }
}

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("manifest TOML is invalid: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("unsupported manifest schema version {0}; this engine supports version 1")]
    UnsupportedSchema(u32),
    #[error("application id must be a lowercase kebab-case identifier")]
    InvalidApplicationId,
    #[error("application version must not be empty")]
    EmptyApplicationVersion,
    #[error("at least one Worker resource is required")]
    MissingWorker,
    #[error("resource name '{name}' is invalid for resource kind '{kind}'")]
    InvalidResourceName { kind: &'static str, name: String },
    #[error("resource '{kind}/{name}' is declared more than once")]
    DuplicateResource { kind: &'static str, name: String },
    #[error("binding '{0}' is declared more than once")]
    DuplicateBinding(String),
    #[error("binding '{0}' is not a valid uppercase environment-variable name")]
    InvalidBinding(String),
    #[error("resource path '{0}' must be a non-empty relative path without traversal segments")]
    InvalidResourcePath(String),
    #[error("resource '{kind}/{name}' references unknown Worker '{worker}'")]
    UnknownWorkerReference {
        kind: &'static str,
        name: String,
        worker: String,
    },
    #[error("secret reference '{name}' has an invalid name or unknown Worker '{worker}'")]
    InvalidSecretReference { name: String, worker: String },
}

impl DeploymentManifest {
    pub fn parse(contents: &str) -> Result<Self, ManifestError> {
        let manifest: Self = toml::from_str(contents)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != 1 {
            return Err(ManifestError::UnsupportedSchema(self.schema_version));
        }

        if !is_kebab_identifier(&self.application.id) {
            return Err(ManifestError::InvalidApplicationId);
        }

        if self.application.version.trim().is_empty() {
            return Err(ManifestError::EmptyApplicationVersion);
        }

        if !self.resources.iter().any(|resource| matches!(resource, ResourceSpec::Worker { .. })) {
            return Err(ManifestError::MissingWorker);
        }

        let worker_names: HashSet<&str> = self
            .resources
            .iter()
            .filter_map(|resource| match resource {
                ResourceSpec::Worker { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();

        let mut resource_keys = HashSet::new();
        let mut bindings = HashSet::new();

        for resource in &self.resources {
            let name = resource.name();
            if !is_kebab_identifier(name) {
                return Err(ManifestError::InvalidResourceName {
                    kind: resource.kind(),
                    name: name.to_owned(),
                });
            }

            let key = (resource.kind(), name);
            if !resource_keys.insert(key) {
                return Err(ManifestError::DuplicateResource {
                    kind: resource.kind(),
                    name: name.to_owned(),
                });
            }

            match resource {
                ResourceSpec::Worker { entrypoint, .. } => validate_relative_path(entrypoint)?,
                ResourceSpec::D1 { binding, migrations_dir, .. } => {
                    validate_binding(binding)?;
                    if !bindings.insert(binding.as_str()) {
                        return Err(ManifestError::DuplicateBinding(binding.clone()));
                    }
                    validate_relative_path(migrations_dir)?;
                }
                ResourceSpec::R2 { binding, .. }
                | ResourceSpec::Kv { binding, .. }
                | ResourceSpec::Queue { binding, .. } => {
                    validate_binding(binding)?;
                    if !bindings.insert(binding.as_str()) {
                        return Err(ManifestError::DuplicateBinding(binding.clone()));
                    }
                }
            }

            if let Some(worker) = resource.target_worker() {
                if !worker_names.contains(worker) {
                    return Err(ManifestError::UnknownWorkerReference {
                        kind: resource.kind(),
                        name: name.to_owned(),
                        worker: worker.to_owned(),
                    });
                }
            }
        }

        let mut secret_names = HashSet::new();
        for secret in &self.secrets {
            if !is_env_identifier(&secret.name)
                || !secret_names.insert(secret.name.as_str())
                || !worker_names.contains(secret.worker.as_str())
            {
                return Err(ManifestError::InvalidSecretReference {
                    name: secret.name.clone(),
                    worker: secret.worker.clone(),
                });
            }
        }

        Ok(())
    }
}

fn is_kebab_identifier(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn is_env_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        && value.as_bytes()[0].is_ascii_uppercase()
}

fn validate_binding(value: &str) -> Result<(), ManifestError> {
    if !is_env_identifier(value) {
        return Err(ManifestError::InvalidBinding(value.to_owned()));
    }
    Ok(())
}

fn validate_relative_path(value: &str) -> Result<(), ManifestError> {
    let path = Path::new(value);
    let invalid = value.trim().is_empty()
        || value.contains('\\')
        || value.contains(':')
        || path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        });

    if invalid {
        return Err(ManifestError::InvalidResourcePath(value.to_owned()));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_MANIFEST: &str = r#"
schema_version = 1

[application]
id = "opoint"
version = "0.1.0"

[deployment]
profile = "customer_owned_standalone"
environment = "development"

[[resources]]
kind = "worker"
name = "opoint-api"
entrypoint = "worker/index.mjs"

[[resources]]
kind = "d1"
name = "opoint-db"
binding = "DB"
worker = "opoint-api"
migrations_dir = "migrations"

[[resources]]
kind = "r2"
name = "opoint-files"
binding = "FILES"
worker = "opoint-api"

[[secrets]]
name = "EGO_SMS_API_KEY"
worker = "opoint-api"
required = false
"#;

    #[test]
    fn parses_valid_customer_manifest() {
        let manifest = DeploymentManifest::parse(VALID_MANIFEST).expect("valid manifest");
        assert_eq!(manifest.application.id, "opoint");
        assert_eq!(manifest.resources.len(), 3);
        assert_eq!(manifest.secrets[0].name, "EGO_SMS_API_KEY");
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let contents = VALID_MANIFEST.replace("schema_version = 1", "schema_version = 9");
        let error = DeploymentManifest::parse(&contents).expect_err("unsupported schema");
        assert!(matches!(error, ManifestError::UnsupportedSchema(9)));
    }

    #[test]
    fn rejects_duplicate_bindings() {
        let contents = VALID_MANIFEST.replace("binding = \"FILES\"", "binding = \"DB\"");
        let error = DeploymentManifest::parse(&contents).expect_err("duplicate binding");
        assert!(matches!(error, ManifestError::DuplicateBinding(_)));
    }

    #[test]
    fn rejects_parent_directory_paths() {
        let contents = VALID_MANIFEST.replace("worker/index.mjs", "../worker/index.mjs");
        let error = DeploymentManifest::parse(&contents).expect_err("unsafe path");
        assert!(matches!(error, ManifestError::InvalidResourcePath(_)));
    }

    #[test]
    fn rejects_unknown_worker_bindings() {
        let contents = VALID_MANIFEST.replace(
            "worker = \"opoint-api\"",
            "worker = \"missing-worker\"",
        );
        let error = DeploymentManifest::parse(&contents).expect_err("unknown Worker");
        assert!(matches!(error, ManifestError::UnknownWorkerReference { .. }));
    }

    #[test]
    fn rejects_secret_values_in_manifest() {
        let contents = VALID_MANIFEST.replace(
            "name = \"EGO_SMS_API_KEY\"",
            "name = \"EGO_SMS_API_KEY\"\nvalue = \"must-not-be-here\"",
        );
        assert!(DeploymentManifest::parse(&contents).is_err());
    }
}
