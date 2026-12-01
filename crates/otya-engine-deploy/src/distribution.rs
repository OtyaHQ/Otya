use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DISTRIBUTION_SCHEMA_VERSION: &str = "otya.distribution/v1";

/// Product package metadata. This is deliberately separate from provider deployment manifests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistributionManifest {
    pub schema_version: String,
    pub distribution: DistributionSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistributionSpec {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: DistributionKind,
    /// Semantic-version requirement for the Engine's public API contract.
    pub engine_api: String,
    pub release_channel: ReleaseChannel,
    pub artifact: ArtifactSpec,
    pub signing: SigningMetadata,
    pub provenance: BuildProvenance,
    pub targets: Vec<HostTarget>,
    pub components: Vec<ComponentSpec>,
    #[serde(default)]
    pub dependencies: Vec<ProductDependency>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub databases: Vec<DatabaseRequirement>,
    #[serde(default)]
    pub providers: Vec<ProviderRequirement>,
    #[serde(default)]
    pub configuration: Vec<ConfigurationRequirement>,
    #[serde(default)]
    pub secrets: Vec<SecretReference>,
    pub lifecycle: LifecycleHooks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionKind {
    Application,
    CompanionWebsite,
    DeveloperTool,
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChannel {
    Stable,
    Beta,
    Nightly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactSpec {
    /// Package filename only. Paths are resolved by the trusted package store, not this manifest.
    pub file: String,
    /// Expected SHA-256 digest, encoded as "sha256:" followed by 64 lowercase hex characters.
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SigningMetadata {
    pub algorithm: SignatureAlgorithm,
    pub key_id: String,
    /// Detached signature metadata. Cryptographic verification is performed by the package
    /// verifier against a trusted keyring, not by TOML parsing alone.
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureAlgorithm {
    Ed25519,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildProvenance {
    /// Package-relative SBOM reference.
    pub sbom: String,
    /// Package-relative build provenance/attestation reference.
    pub attestation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostTarget {
    /// Host family, e.g. "linux", "cloudflare-workers" or "web".
    pub host: String,
    /// Runtime family, e.g. "native", "wasm" or "browser".
    pub runtime: String,
    /// CPU/ABI target, e.g. "x86_64", "aarch64" or "wasm32".
    pub architecture: String,
    pub status: TargetStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetStatus {
    Planned,
    Experimental,
    Validated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentSpec {
    pub id: String,
    pub kind: ComponentKind,
    pub version: String,
    #[serde(default = "default_true")]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Api,
    Web,
    MobileApp,
    DesktopApp,
    Worker,
    Module,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductDependency {
    pub distribution_id: String,
    /// Required API compatibility range of the dependency.
    pub api: String,
    #[serde(default = "default_true")]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRequirement {
    pub engine: DatabaseEngine,
    pub version: String,
    pub purpose: DatabasePurpose,
    /// A distribution may declare multiple alternatives for the same purpose.
    #[serde(default)]
    pub alternative: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseEngine {
    #[serde(rename = "postgresql")]
    PostgreSql,
    Sqlite,
    CloudflareD1,
    #[serde(rename = "mysql")]
    MySql,
    #[serde(rename = "mariadb")]
    MariaDb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabasePurpose {
    Primary,
    Documents,
    Cache,
    Analytics,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderRequirement {
    pub id: String,
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigurationRequirement {
    pub key: String,
    pub value_type: ConfigurationValueType,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigurationValueType {
    String,
    Boolean,
    Url,
    Integer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretReference {
    /// A reference name only; the manifest never contains the credential value.
    pub name: String,
    pub scope: SecretScope,
    #[serde(default = "default_true")]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretScope {
    Application,
    Database,
    Provider,
    Signing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleHooks {
    /// Hook identifiers are resolved by trusted Engine code. Shell commands are not accepted.
    pub install_preflight: String,
    pub health_check: String,
    pub upgrade_preflight: String,
    pub migration_preview: String,
    pub recovery_check: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributionValidationIssue {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for DistributionValidationIssue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.path, self.message)
    }
}

#[derive(Debug, Error)]
pub enum DistributionManifestError {
    #[error("invalid TOML distribution manifest: {0}")]
    Toml(#[from] toml::de::Error),
    #[error(
        "distribution validation failed: {}",
        .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
    )]
    Validation(Vec<DistributionValidationIssue>),
}

impl DistributionManifest {
    pub fn from_toml(input: &str) -> Result<Self, DistributionManifestError> {
        let manifest: Self = toml::from_str(input)?;
        manifest
            .validate()
            .map_err(DistributionManifestError::Validation)?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), Vec<DistributionValidationIssue>> {
        let mut issues = Vec::new();
        let spec = &self.distribution;

        if self.schema_version != DISTRIBUTION_SCHEMA_VERSION {
            issues.push(issue(
                "schema_version",
                format!(
                    "expected {DISTRIBUTION_SCHEMA_VERSION}, found {}",
                    self.schema_version
                ),
            ));
        }
        if !is_slug(&spec.id, 63) {
            issues.push(issue(
                "distribution.id",
                "must be a lowercase identifier using letters, digits and hyphens",
            ));
        }
        if !valid_display_name(&spec.name) {
            issues.push(issue(
                "distribution.name",
                "must be non-empty, at most 120 bytes and contain no control characters",
            ));
        }
        if semver::Version::parse(&spec.version).is_err() {
            issues.push(issue(
                "distribution.version",
                "must be a valid semantic version",
            ));
        }
        validate_version_requirement(&mut issues, "distribution.engine_api", &spec.engine_api);

        if !valid_package_filename(&spec.artifact.file) {
            issues.push(issue(
                "distribution.artifact.file",
                "must be a plain package filename without path separators",
            ));
        }
        if !is_sha256_digest(&spec.artifact.digest) {
            issues.push(issue(
                "distribution.artifact.digest",
                "must be sha256: followed by 64 lowercase hexadecimal characters",
            ));
        }
        if !is_slug(&spec.signing.key_id, 80) {
            issues.push(issue(
                "distribution.signing.key_id",
                "must be a lowercase signing-key identifier",
            ));
        }
        if spec.signing.signature.trim().is_empty()
            || spec.signing.signature.len() > 512
            || spec.signing.signature.chars().any(char::is_control)
        {
            issues.push(issue(
                "distribution.signing.signature",
                "must contain bounded detached signature metadata",
            ));
        }
        if !valid_package_reference(&spec.provenance.sbom) {
            issues.push(issue(
                "distribution.provenance.sbom",
                "must be a safe package-relative reference",
            ));
        }
        if !valid_package_reference(&spec.provenance.attestation) {
            issues.push(issue(
                "distribution.provenance.attestation",
                "must be a safe package-relative reference",
            ));
        }

        if spec.targets.is_empty() {
            issues.push(issue(
                "distribution.targets",
                "at least one host target must be declared",
            ));
        }
        let mut target_keys = HashSet::new();
        for (index, target) in spec.targets.iter().enumerate() {
            let path = format!("distribution.targets[{index}]");
            for (field, value) in [
                ("host", target.host.as_str()),
                ("runtime", target.runtime.as_str()),
            ] {
                if !is_slug(value, 63) {
                    issues.push(issue(
                        format!("{path}.{field}"),
                        "must be a lowercase target identifier",
                    ));
                }
            }
            if !is_architecture(&target.architecture) {
                issues.push(issue(
                    format!("{path}.architecture"),
                    "must be a supported lowercase CPU/ABI identifier",
                ));
            }
            if !target_keys.insert((
                target.host.as_str(),
                target.runtime.as_str(),
                target.architecture.as_str(),
            )) {
                issues.push(issue(
                    path,
                    "host/runtime/architecture target is duplicated",
                ));
            }
        }

        if spec.components.is_empty() {
            issues.push(issue(
                "distribution.components",
                "at least one component must be declared",
            ));
        }
        let mut component_ids = HashSet::new();
        for (index, component) in spec.components.iter().enumerate() {
            let path = format!("distribution.components[{index}]");
            if !is_slug(&component.id, 63) {
                issues.push(issue(
                    format!("{path}.id"),
                    "must be a lowercase identifier",
                ));
            }
            if !component_ids.insert(component.id.as_str()) {
                issues.push(issue(format!("{path}.id"), "component id is duplicated"));
            }
            if semver::Version::parse(&component.version).is_err() {
                issues.push(issue(
                    format!("{path}.version"),
                    "must be a valid semantic version",
                ));
            }
        }

        let mut dependency_ids = HashSet::new();
        for (index, dependency) in spec.dependencies.iter().enumerate() {
            let path = format!("distribution.dependencies[{index}]");
            if !is_slug(&dependency.distribution_id, 63) {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "must be a lowercase distribution identifier",
                ));
            }
            if dependency.distribution_id == spec.id {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "a distribution cannot depend on itself",
                ));
            }
            if !dependency_ids.insert(dependency.distribution_id.as_str()) {
                issues.push(issue(
                    format!("{path}.distribution_id"),
                    "product dependency is duplicated",
                ));
            }
            validate_version_requirement(&mut issues, &format!("{path}.api"), &dependency.api);
        }

        let mut capabilities = HashSet::new();
        for (index, capability) in spec.capabilities.iter().enumerate() {
            if !is_capability(capability) {
                issues.push(issue(
                    format!("distribution.capabilities[{index}]"),
                    "must be a namespaced capability such as database.postgresql",
                ));
            }
            if !capabilities.insert(capability.as_str()) {
                issues.push(issue(
                    format!("distribution.capabilities[{index}]"),
                    "capability is duplicated",
                ));
            }
        }

        let mut database_keys = HashSet::new();
        for (index, database) in spec.databases.iter().enumerate() {
            let path = format!("distribution.databases[{index}]");
            validate_version_requirement(
                &mut issues,
                &format!("{path}.version"),
                &database.version,
            );
            if !database_keys.insert((database.engine, database.purpose)) {
                issues.push(issue(
                    path,
                    "database engine/purpose requirement is duplicated",
                ));
            }
        }
        if !spec.databases.is_empty()
            && !spec
                .databases
                .iter()
                .any(|database| database.purpose == DatabasePurpose::Primary)
        {
            issues.push(issue(
                "distribution.databases",
                "database requirements must include at least one primary database option",
            ));
        }

        let mut provider_ids = HashSet::new();
        for (index, provider) in spec.providers.iter().enumerate() {
            let path = format!("distribution.providers[{index}]");
            if !is_slug(&provider.id, 63) {
                issues.push(issue(
                    format!("{path}.id"),
                    "must be a lowercase provider identifier",
                ));
            }
            if !provider_ids.insert(provider.id.as_str()) {
                issues.push(issue(
                    format!("{path}.id"),
                    "provider requirement is duplicated",
                ));
            }
            if provider.capabilities.is_empty() {
                issues.push(issue(
                    format!("{path}.capabilities"),
                    "at least one provider capability must be declared",
                ));
            }
            let mut provider_capabilities = HashSet::new();
            for (capability_index, capability) in provider.capabilities.iter().enumerate() {
                if !is_capability(capability) {
                    issues.push(issue(
                        format!("{path}.capabilities[{capability_index}]"),
                        "must be a namespaced capability",
                    ));
                }
                if !provider_capabilities.insert(capability.as_str()) {
                    issues.push(issue(
                        format!("{path}.capabilities[{capability_index}]"),
                        "provider capability is duplicated",
                    ));
                }
            }
        }

        let mut config_keys = HashSet::new();
        for (index, config) in spec.configuration.iter().enumerate() {
            let path = format!("distribution.configuration[{index}]");
            if !is_config_key(&config.key) {
                issues.push(issue(
                    format!("{path}.key"),
                    "must be a dotted lowercase configuration key",
                ));
            }
            if !config_keys.insert(config.key.as_str()) {
                issues.push(issue(
                    format!("{path}.key"),
                    "configuration key is duplicated",
                ));
            }
        }

        let mut secret_names = HashSet::new();
        for (index, secret) in spec.secrets.iter().enumerate() {
            let path = format!("distribution.secrets[{index}]");
            if !is_secret_name(&secret.name) {
                issues.push(issue(
                    format!("{path}.name"),
                    "must be an uppercase secret reference name, not a credential value",
                ));
            }
            if !secret_names.insert(secret.name.as_str()) {
                issues.push(issue(
                    format!("{path}.name"),
                    "secret reference is duplicated",
                ));
            }
        }

        for (field, value) in [
            (
                "install_preflight",
                spec.lifecycle.install_preflight.as_str(),
            ),
            ("health_check", spec.lifecycle.health_check.as_str()),
            (
                "upgrade_preflight",
                spec.lifecycle.upgrade_preflight.as_str(),
            ),
            (
                "migration_preview",
                spec.lifecycle.migration_preview.as_str(),
            ),
            ("recovery_check", spec.lifecycle.recovery_check.as_str()),
        ] {
            if !is_capability(value) {
                issues.push(issue(
                    format!("distribution.lifecycle.{field}"),
                    "must be a trusted hook identifier, not a shell command",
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

fn validate_version_requirement(
    issues: &mut Vec<DistributionValidationIssue>,
    path: &str,
    value: &str,
) {
    if semver::VersionReq::parse(value).is_err() {
        issues.push(issue(path, "must be a valid semantic-version requirement"));
    }
}

fn issue(path: impl Into<String>, message: impl Into<String>) -> DistributionValidationIssue {
    DistributionValidationIssue {
        path: path.into(),
        message: message.into(),
    }
}

fn default_true() -> bool {
    true
}

fn is_slug(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_display_name(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 120 && !value.chars().any(char::is_control)
}

fn is_architecture(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn valid_package_filename(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
}

fn valid_package_reference(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 240
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        && !value.chars().any(char::is_control)
}

fn is_sha256_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn is_capability(value: &str) -> bool {
    let mut parts = value.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    let Some(second) = parts.next() else {
        return false;
    };
    !first.is_empty()
        && !second.is_empty()
        && value.len() <= 96
        && parts.all(|part| !part.is_empty())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'.'
                || byte == b'-'
                || byte == b'_'
        })
}

fn is_config_key(value: &str) -> bool {
    value.len() <= 120
        && value.contains('.')
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        })
}

fn is_secret_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        && value.as_bytes()[0].is_ascii_uppercase()
}
