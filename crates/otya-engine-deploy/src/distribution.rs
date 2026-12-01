use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::manifest::ValidationIssue;

pub const DISTRIBUTION_SCHEMA_VERSION: &str = "otya.distribution/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistributionManifest {
    pub schema_version: String,
    pub distribution: DistributionIdentity,
    pub engine: EngineCompatibility,
    pub targets: Vec<TargetSpec>,
    pub components: Vec<ComponentSpec>,
    #[serde(default)]
    pub dependencies: Vec<ProductDependency>,
    #[serde(default)]
    pub databases: Vec<DatabaseRequirement>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityRequirement>,
    #[serde(default)]
    pub secrets: Vec<SecretReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistributionIdentity {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: DistributionKind,
    pub release_channel: ReleaseChannel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionKind {
    Application,
    BrowserWorkspace,
    MobileClient,
    DesktopClient,
    Service,
    Module,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChannel {
    Experimental,
    Preview,
    Stable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCompatibility {
    pub version_requirement: String,
    pub api_version_requirement: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostTarget {
    Linux,
    Windows,
    Macos,
    Android,
    Ios,
    WebStatic,
    CloudflareWorkers,
    AwsLambda,
    WebAssembly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetSpec {
    pub platform: HostTarget,
    pub status: ImplementationStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplementationStatus {
    Planned,
    Prototype,
    Implemented,
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentSpec {
    pub id: String,
    pub kind: ComponentKind,
    pub version: String,
    pub status: ImplementationStatus,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Api,
    WebWorkspace,
    AndroidApp,
    DesktopApp,
    Worker,
    RuntimeModule,
    OperatorConsole,
    Cli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductDependency {
    pub distribution_id: String,
    pub version_requirement: String,
    #[serde(default)]
    pub api_version_requirement: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRequirement {
    pub engine: DatabaseEngine,
    pub version_requirement: String,
    pub status: ImplementationStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DatabaseEngine {
    #[serde(rename = "sqlite")]
    Sqlite,
    #[serde(rename = "postgresql")]
    PostgreSql,
    #[serde(rename = "mysql")]
    MySql,
    #[serde(rename = "mariadb")]
    MariaDb,
    #[serde(rename = "cloudflare_d1")]
    CloudflareD1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityRequirement {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretReference {
    pub name: String,
    pub purpose: String,
}

#[derive(Debug, Error)]
pub enum DistributionError {
    #[error("invalid distribution TOML: {0}")]
    Toml(#[from] toml::de::Error),
    #[error(
        "distribution validation failed: {}",
        .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
    )]
    Validation(Vec<ValidationIssue>),
}

impl DistributionManifest {
    pub fn from_toml(input: &str) -> Result<Self, DistributionError> {
        let manifest: Self = toml::from_str(input)?;
        manifest.validate().map_err(DistributionError::Validation)?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), Vec<ValidationIssue>> {
        let mut issues = Vec::new();

        if self.schema_version != DISTRIBUTION_SCHEMA_VERSION {
            issues.push(issue(
                "schema_version",
                format!(
                    "expected {DISTRIBUTION_SCHEMA_VERSION}, found {}",
                    self.schema_version
                ),
            ));
        }

        if !is_slug(&self.distribution.id) {
            issues.push(issue(
                "distribution.id",
                "must be a lowercase identifier containing letters, digits and hyphens",
            ));
        }
        if self.distribution.name.trim().is_empty()
            || self.distribution.name.len() > 120
            || self.distribution.name.chars().any(char::is_control)
        {
            issues.push(issue(
                "distribution.name",
                "must be non-empty, at most 120 bytes and contain no control characters",
            ));
        }
        if semver::Version::parse(&self.distribution.version).is_err() {
            issues.push(issue(
                "distribution.version",
                "must be a valid semantic version such as 0.1.0",
            ));
        }

        validate_version_requirement(
            "engine.version_requirement",
            &self.engine.version_requirement,
            &mut issues,
        );
        validate_version_requirement(
            "engine.api_version_requirement",
            &self.engine.api_version_requirement,
            &mut issues,
        );

        if self.targets.is_empty() {
            issues.push(issue(
                "targets",
                "at least one host target must be declared",
            ));
        }
        let mut targets = HashSet::new();
        for (index, target) in self.targets.iter().enumerate() {
            if !targets.insert(&target.platform) {
                issues.push(issue(
                    format!("targets[{index}].platform"),
                    "host target is duplicated",
                ));
            }
        }

        if self.components.is_empty() {
            issues.push(issue(
                "components",
                "at least one component must be declared",
            ));
        }
        let mut component_ids = HashSet::new();
        for (index, component) in self.components.iter().enumerate() {
            let path = format!("components[{index}]");
            if !is_slug(&component.id) {
                issues.push(issue(
                    format!("{path}.id"),
                    "must be a lowercase identifier containing letters, digits and hyphens",
                ));
            }
            if !component_ids.insert(component.id.as_str()) {
                issues.push(issue(format!("{path}.id"), "component id is duplicated"));
            }
            if semver::Version::parse(&component.version).is_err() {
                issues.push(issue(
                    format!("{path}.version"),
                    "must be a valid semantic version such as 0.1.0",
                ));
            }
        }

        let mut dependency_ids = HashSet::new();
        for (index, dependency) in self.dependencies.iter().enumerate() {
            let path = format!("dependencies[{index}]");
            if !is_slug(&dependency.distribution_id) {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "must be a lowercase distribution identifier",
                ));
            }
            if dependency.distribution_id == self.distribution.id {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "a distribution cannot depend on itself",
                ));
            }
            if !dependency_ids.insert(dependency.distribution_id.as_str()) {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "distribution dependency is duplicated",
                ));
            }
            validate_version_requirement(
                &format!("{path}.version_requirement"),
                &dependency.version_requirement,
                &mut issues,
            );
            if let Some(api_requirement) = &dependency.api_version_requirement {
                validate_version_requirement(
                    &format!("{path}.api_version_requirement"),
                    api_requirement,
                    &mut issues,
                );
            }
        }

        let mut database_engines = HashSet::new();
        for (index, database) in self.databases.iter().enumerate() {
            if !database_engines.insert(database.engine) {
                issues.push(issue(
                    format!("databases[{index}].engine"),
                    "database engine is duplicated",
                ));
            }
            validate_version_requirement(
                &format!("databases[{index}].version_requirement"),
                &database.version_requirement,
                &mut issues,
            );
        }

        let mut capabilities = HashSet::new();
        for (index, capability) in self.capabilities.iter().enumerate() {
            if !is_capability_name(&capability.name) {
                issues.push(issue(
                    format!("capabilities[{index}].name"),
                    "must be a lowercase dot-separated capability identifier",
                ));
            }
            if !capabilities.insert(capability.name.as_str()) {
                issues.push(issue(
                    format!("capabilities[{index}].name"),
                    "capability is duplicated",
                ));
            }
        }

        let mut secret_names = HashSet::new();
        for (index, secret) in self.secrets.iter().enumerate() {
            if !is_secret_name(&secret.name) {
                issues.push(issue(
                    format!("secrets[{index}].name"),
                    "must be an uppercase secret reference name",
                ));
            }
            if !secret_names.insert(secret.name.as_str()) {
                issues.push(issue(
                    format!("secrets[{index}].name"),
                    "secret reference is duplicated",
                ));
            }
            if secret.purpose.trim().is_empty()
                || secret.purpose.len() > 256
                || secret.purpose.chars().any(char::is_control)
            {
                issues.push(issue(
                    format!("secrets[{index}].purpose"),
                    "must be non-empty, at most 256 bytes and contain no control characters",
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

fn validate_version_requirement(path: &str, value: &str, issues: &mut Vec<ValidationIssue>) {
    if semver::VersionReq::parse(value).is_err() {
        issues.push(issue(path, "must be a valid semantic version requirement"));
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

fn is_slug(value: &str) -> bool {
    if value.is_empty() || value.len() > 63 {
        return false;
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    if !bytes[bytes.len() - 1].is_ascii_lowercase() && !bytes[bytes.len() - 1].is_ascii_digit() {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn is_secret_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(character) if character.is_ascii_uppercase())
        && chars.all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}

fn is_capability_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && value.split('.').all(|part| is_slug(part))
}
