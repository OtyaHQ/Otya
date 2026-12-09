#![forbid(unsafe_code)]

//! Signed module package verification.
//!
//! This crate verifies a publisher signature over a canonical manifest and
//! checks the exact executable byte stream against the manifest digest. It
//! does not install files, launch processes, persist trust roots, or sandbox
//! executable code. Those responsibilities belong to the installation host.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read, Take},
};

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const PACKAGE_FORMAT_VERSION: u32 = 1;
pub const MAX_MODULE_ID_BYTES: usize = 120;
pub const MAX_MODULE_VERSION_BYTES: usize = 64;
pub const MAX_MODULE_NAME_BYTES: usize = 128;
pub const MAX_OPERATION_KIND_BYTES: usize = 128;
pub const MAX_CAPABILITY_BYTES: usize = 96;
pub const MAX_MODULE_OPERATIONS: usize = 64;
pub const MAX_OPERATION_CAPABILITIES: usize = 32;
pub const MAX_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_SIGNED_PACKAGE_MANIFEST_BYTES: usize = 64 * 1024;
pub const PACKAGE_CONTAINER_MAGIC: [u8; 8] = *b"OTYAPKG1";

const MANIFEST_DOMAIN: &[u8] = b"otya-module-manifest-v1\0";
const SIGNATURE_DOMAIN: &[u8] = b"otya-module-package-signature-v1\0";
const PUBLISHER_KEY_DOMAIN: &[u8] = b"otya-ed25519-publisher-key-v1\0";

/// A bounded, single-payload Otya package container.
///
/// Layout: 8-byte magic, 4-byte big-endian manifest length, 8-byte
/// big-endian executable length, strict TOML signed manifest, then exactly
/// the declared executable bytes. The format contains no paths or extra
/// archive entries, so path traversal and archive-link extraction are absent.
pub struct ModulePackageArchive<R: Read> {
    package: SignedModulePackage,
    executable: Take<R>,
}

impl<R: Read> ModulePackageArchive<R> {
    pub fn package(&self) -> &SignedModulePackage {
        &self.package
    }

    /// Read at most the declared executable length. Call finish after the
    /// payload is consumed to reject truncation and trailing container bytes.
    pub fn executable_mut(&mut self) -> &mut Take<R> {
        &mut self.executable
    }

    pub fn finish(self) -> Result<(), PackageError> {
        if self.executable.limit() != 0 {
            return Err(PackageError::TruncatedContainer);
        }
        let mut reader = self.executable.into_inner();
        let mut extra = [0_u8; 1];
        if reader.read(&mut extra)? != 0 {
            return Err(PackageError::TrailingContainerData);
        }
        Ok(())
    }
}

/// Metadata authenticated by the publisher signature.
///
/// Operations and capabilities are declarations only. They never grant
/// permissions; the local installation's operator approval remains separate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulePackageManifest {
    pub format_version: u32,
    pub module_id: String,
    pub name: String,
    pub module_version: String,
    /// Monotonically increasing publisher release number used for rollback protection.
    pub release_sequence: u64,
    pub module_api_version: u32,
    /// SHA-256 of the exact executable artifact installed by the host.
    pub executable_sha256: [u8; 32],
    pub operations: Vec<ModulePackageOperation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulePackageOperation {
    pub kind: String,
    pub required_capabilities: Vec<String>,
}

/// A signed manifest envelope. The signature is a 64-byte Ed25519 signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedModulePackage {
    pub manifest: ModulePackageManifest,
    pub signing_key_id: String,
    pub signature: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedPublisherRecord {
    pub key_id: String,
    pub public_key: [u8; 32],
    pub revoked: bool,
}

/// Installation-local publisher trust roots.
///
/// This in-memory type deliberately does not decide where trust records are
/// stored. The host must persist them in owner-controlled private storage.
#[derive(Clone, Debug, Default)]
pub struct TrustStore {
    publishers: BTreeMap<String, TrustedPublisherRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallLedger {
    schema_version: u32,
    installed: BTreeMap<String, InstalledModuleRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledModuleRecord {
    release_sequence: u64,
    manifest_sha256: [u8; 32],
    executable_sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedModulePackage {
    manifest: ModulePackageManifest,
    signing_key_id: String,
    manifest_sha256: [u8; 32],
}

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("invalid module package manifest: {0}")]
    InvalidManifest(&'static str),
    #[error("publisher key is not trusted: {0}")]
    UnknownPublisher(String),
    #[error("publisher key has been revoked: {0}")]
    RevokedPublisher(String),
    #[error("publisher public key is invalid")]
    InvalidPublicKey,
    #[error("publisher key is already present: {0}")]
    DuplicatePublisher(String),
    #[error("publisher key record does not match its public key: {0}")]
    PublisherKeyIdMismatch(String),
    #[error("signature must contain exactly 64 bytes")]
    InvalidSignatureLength,
    #[error("publisher signature is invalid")]
    SignatureRejected,
    #[error("module package container has an invalid magic header")]
    InvalidContainerMagic,
    #[error("module package container manifest length is invalid")]
    InvalidContainerManifestLength,
    #[error("module package container executable length is invalid")]
    InvalidContainerExecutableLength,
    #[error("module package container executable payload is truncated")]
    TruncatedContainer,
    #[error("module package container contains bytes after its executable payload")]
    TrailingContainerData,
    #[error("module package container manifest is invalid: {0}")]
    InvalidContainerManifest(String),
    #[error("executable exceeds the {maximum}-byte package limit")]
    ExecutableTooLarge { maximum: u64 },
    #[error("executable bytes do not match the signed manifest digest")]
    ExecutableDigestMismatch,
    #[error(
        "module package release would roll back installed module {module_id} from sequence {installed} to {candidate}"
    )]
    RollbackDetected {
        module_id: String,
        installed: u64,
        candidate: u64,
    },
    #[error("install ledger schema version is unsupported")]
    UnsupportedLedgerVersion,
    #[error("install ledger contains an invalid module record")]
    InvalidLedger,
    #[error("module package I/O failed: {0}")]
    Io(#[from] io::Error),
}

/// Parse the Otya single-executable package container without buffering
/// the executable. The caller must consume the bounded payload and call
/// ModulePackageArchive::finish to reject truncated or trailing data.
pub fn read_package_container<R: Read>(
    mut reader: R,
) -> Result<ModulePackageArchive<R>, PackageError> {
    let mut header = [0_u8; 20];
    reader.read_exact(&mut header)?;
    if header[..8] != PACKAGE_CONTAINER_MAGIC {
        return Err(PackageError::InvalidContainerMagic);
    }
    let manifest_len = u32::from_be_bytes(
        header[8..12]
            .try_into()
            .map_err(|_| PackageError::InvalidContainerManifestLength)?,
    ) as usize;
    let executable_len = u64::from_be_bytes(
        header[12..20]
            .try_into()
            .map_err(|_| PackageError::InvalidContainerExecutableLength)?,
    );

    if manifest_len == 0 || manifest_len > MAX_SIGNED_PACKAGE_MANIFEST_BYTES {
        return Err(PackageError::InvalidContainerManifestLength);
    }
    if executable_len == 0 || executable_len > MAX_EXECUTABLE_BYTES {
        return Err(PackageError::InvalidContainerExecutableLength);
    }

    let mut manifest_bytes = vec![0_u8; manifest_len];
    reader.read_exact(&mut manifest_bytes)?;
    let manifest_source = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| PackageError::InvalidContainerManifest("manifest must be UTF-8".to_owned()))?;
    let package: SignedModulePackage = toml::from_str(manifest_source)
        .map_err(|error| PackageError::InvalidContainerManifest(error.to_string()))?;
    package.manifest.validate()?;
    package.signing_bytes()?;
    if package.signature.len() != 64 {
        return Err(PackageError::InvalidSignatureLength);
    }

    Ok(ModulePackageArchive {
        package,
        executable: reader.take(executable_len),
    })
}

impl ModulePackageManifest {
    /// Validate the manifest and encode it in the format used for signatures.
    ///
    /// This is a deterministic binary encoding, not serialized JSON. Vector
    /// ordering cannot change the digest; duplicate declarations are rejected.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, PackageError> {
        self.validate()?;

        let mut bytes = Vec::with_capacity(512);
        bytes.extend_from_slice(MANIFEST_DOMAIN);
        push_u32(&mut bytes, self.format_version);
        push_string(&mut bytes, &self.module_id)?;
        push_string(&mut bytes, &self.name)?;
        push_string(&mut bytes, &self.module_version)?;
        bytes.extend_from_slice(&self.release_sequence.to_be_bytes());
        push_u32(&mut bytes, self.module_api_version);
        bytes.extend_from_slice(&self.executable_sha256);

        let mut operations = self.operations.clone();
        operations.sort_by(|left, right| left.kind.cmp(&right.kind));
        push_u32(&mut bytes, operations.len() as u32);

        for mut operation in operations {
            push_string(&mut bytes, &operation.kind)?;
            operation.required_capabilities.sort();
            push_u32(&mut bytes, operation.required_capabilities.len() as u32);
            for capability in operation.required_capabilities {
                push_string(&mut bytes, &capability)?;
            }
        }

        Ok(bytes)
    }

    pub fn digest(&self) -> Result<[u8; 32], PackageError> {
        Ok(Sha256::digest(self.canonical_bytes()?).into())
    }

    pub fn validate(&self) -> Result<(), PackageError> {
        if self.format_version != PACKAGE_FORMAT_VERSION {
            return Err(PackageError::InvalidManifest("unsupported format version"));
        }
        if !valid_module_id(&self.module_id) {
            return Err(PackageError::InvalidManifest(
                "module ID must be reverse-DNS style",
            ));
        }
        if self.name.trim().is_empty()
            || self.name.len() > MAX_MODULE_NAME_BYTES
            || self.name.chars().any(char::is_control)
        {
            return Err(PackageError::InvalidManifest(
                "name must be 1-128 printable characters",
            ));
        }
        if self.module_version.trim().is_empty()
            || self.module_version.len() > MAX_MODULE_VERSION_BYTES
            || !self.module_version.is_ascii()
            || self.module_version.chars().any(char::is_whitespace)
        {
            return Err(PackageError::InvalidManifest(
                "module version must be non-empty ASCII",
            ));
        }
        if self.release_sequence == 0 {
            return Err(PackageError::InvalidManifest(
                "release sequence must be non-zero",
            ));
        }
        if self.module_api_version == 0 {
            return Err(PackageError::InvalidManifest(
                "module API version must be non-zero",
            ));
        }
        if self.operations.is_empty() || self.operations.len() > MAX_MODULE_OPERATIONS {
            return Err(PackageError::InvalidManifest(
                "module must declare 1-64 operations",
            ));
        }

        let operation_prefix = format!("{}.", self.module_id);
        let mut operation_kinds = BTreeSet::new();
        for operation in &self.operations {
            if !valid_identifier(&operation.kind, MAX_OPERATION_KIND_BYTES)
                || !operation.kind.starts_with(&operation_prefix)
            {
                return Err(PackageError::InvalidManifest(
                    "operation kinds must be valid identifiers prefixed by module ID",
                ));
            }
            if !operation_kinds.insert(&operation.kind) {
                return Err(PackageError::InvalidManifest("duplicate operation kind"));
            }
            if operation.required_capabilities.len() > MAX_OPERATION_CAPABILITIES {
                return Err(PackageError::InvalidManifest(
                    "an operation may request at most 32 capabilities",
                ));
            }
            let mut capabilities = BTreeSet::new();
            for capability in &operation.required_capabilities {
                if !valid_identifier(capability, MAX_CAPABILITY_BYTES) {
                    return Err(PackageError::InvalidManifest(
                        "invalid capability identifier",
                    ));
                }
                if !capabilities.insert(capability) {
                    return Err(PackageError::InvalidManifest("duplicate capability"));
                }
            }
        }
        Ok(())
    }
}

impl SignedModulePackage {
    /// Bytes that an Ed25519 publisher signs. The key ID is included to prevent
    /// signature-envelope substitution.
    pub fn signing_bytes(&self) -> Result<Vec<u8>, PackageError> {
        validate_key_id(&self.signing_key_id)?;
        let manifest = self.manifest.canonical_bytes()?;
        let mut bytes = Vec::with_capacity(SIGNATURE_DOMAIN.len() + 80 + manifest.len());
        bytes.extend_from_slice(SIGNATURE_DOMAIN);
        push_string(&mut bytes, &self.signing_key_id)?;
        bytes.extend_from_slice(&manifest);
        Ok(bytes)
    }
}

impl TrustStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a publisher using its raw 32-byte Ed25519 verifying key.
    /// Returns the deterministic key ID that must appear in signed packages.
    pub fn trust_publisher(&mut self, public_key: [u8; 32]) -> Result<String, PackageError> {
        VerifyingKey::from_bytes(&public_key).map_err(|_| PackageError::InvalidPublicKey)?;
        let key_id = publisher_key_id(&public_key);
        if self.publishers.contains_key(&key_id) {
            return Err(PackageError::DuplicatePublisher(key_id));
        }
        self.publishers.insert(
            key_id.clone(),
            TrustedPublisherRecord {
                key_id: key_id.clone(),
                public_key,
                revoked: false,
            },
        );
        Ok(key_id)
    }

    /// Import a record from owner-controlled storage, validating key identity.
    pub fn import_record(&mut self, record: TrustedPublisherRecord) -> Result<(), PackageError> {
        validate_key_id(&record.key_id)?;
        VerifyingKey::from_bytes(&record.public_key).map_err(|_| PackageError::InvalidPublicKey)?;
        let expected = publisher_key_id(&record.public_key);
        if record.key_id != expected {
            return Err(PackageError::PublisherKeyIdMismatch(record.key_id));
        }
        if self.publishers.contains_key(&record.key_id) {
            return Err(PackageError::DuplicatePublisher(record.key_id));
        }
        self.publishers.insert(record.key_id.clone(), record);
        Ok(())
    }

    pub fn revoke_publisher(&mut self, key_id: &str) -> Result<(), PackageError> {
        let publisher = self
            .publishers
            .get_mut(key_id)
            .ok_or_else(|| PackageError::UnknownPublisher(key_id.to_owned()))?;
        publisher.revoked = true;
        Ok(())
    }

    pub fn records(&self) -> impl Iterator<Item = &TrustedPublisherRecord> {
        self.publishers.values()
    }

    fn verifying_key(&self, key_id: &str) -> Result<VerifyingKey, PackageError> {
        let publisher = self
            .publishers
            .get(key_id)
            .ok_or_else(|| PackageError::UnknownPublisher(key_id.to_owned()))?;
        if publisher.revoked {
            return Err(PackageError::RevokedPublisher(key_id.to_owned()));
        }
        VerifyingKey::from_bytes(&publisher.public_key).map_err(|_| PackageError::InvalidPublicKey)
    }
}

impl Default for InstallLedger {
    fn default() -> Self {
        Self {
            schema_version: 1,
            installed: BTreeMap::new(),
        }
    }
}

impl InstallLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record only a package that has already passed signature and byte checks.
    /// The host must persist the updated ledger atomically in private storage.
    pub fn record_verified(&mut self, package: &VerifiedModulePackage) -> Result<(), PackageError> {
        self.validate()?;
        let module_id = package.manifest.module_id.clone();
        let candidate = InstalledModuleRecord {
            release_sequence: package.manifest.release_sequence,
            manifest_sha256: package.manifest_sha256,
            executable_sha256: package.manifest.executable_sha256,
        };

        if let Some(current) = self.installed.get(&module_id) {
            if candidate.release_sequence < current.release_sequence
                || (candidate.release_sequence == current.release_sequence
                    && (candidate.manifest_sha256 != current.manifest_sha256
                        || candidate.executable_sha256 != current.executable_sha256))
            {
                return Err(PackageError::RollbackDetected {
                    module_id,
                    installed: current.release_sequence,
                    candidate: candidate.release_sequence,
                });
            }
            if candidate.release_sequence == current.release_sequence {
                return Ok(());
            }
        }

        self.installed.insert(module_id, candidate);
        Ok(())
    }

    pub fn installed_release(&self, module_id: &str) -> Option<u64> {
        self.installed
            .get(module_id)
            .map(|record| record.release_sequence)
    }

    /// Validate persisted ledger state before it is used for package decisions.
    pub fn validate_state(&self) -> Result<(), PackageError> {
        self.validate()
    }

    /// Enumerate installed module IDs and their accepted publisher release sequences.
    pub fn installed_modules(&self) -> impl Iterator<Item = (&str, u64)> {
        self.installed
            .iter()
            .map(|(module_id, record)| (module_id.as_str(), record.release_sequence))
    }

    fn validate(&self) -> Result<(), PackageError> {
        if self.schema_version != 1 {
            return Err(PackageError::UnsupportedLedgerVersion);
        }
        for (module_id, record) in &self.installed {
            if !valid_module_id(module_id)
                || record.release_sequence == 0
                || record.manifest_sha256.iter().all(|byte| *byte == 0)
                || record.executable_sha256.iter().all(|byte| *byte == 0)
            {
                return Err(PackageError::InvalidLedger);
            }
        }
        Ok(())
    }

    fn check_candidate(
        &self,
        manifest: &ModulePackageManifest,
        digest: &[u8; 32],
    ) -> Result<(), PackageError> {
        self.validate()?;
        if let Some(current) = self.installed.get(&manifest.module_id) {
            let rollback = manifest.release_sequence < current.release_sequence
                || (manifest.release_sequence == current.release_sequence
                    && (*digest != current.manifest_sha256
                        || manifest.executable_sha256 != current.executable_sha256));
            if rollback {
                return Err(PackageError::RollbackDetected {
                    module_id: manifest.module_id.clone(),
                    installed: current.release_sequence,
                    candidate: manifest.release_sequence,
                });
            }
        }
        Ok(())
    }
}

impl VerifiedModulePackage {
    pub fn manifest(&self) -> &ModulePackageManifest {
        &self.manifest
    }

    pub fn signing_key_id(&self) -> &str {
        &self.signing_key_id
    }

    pub fn manifest_sha256(&self) -> &[u8; 32] {
        &self.manifest_sha256
    }
}

/// Verify publisher trust, signed canonical metadata, anti-rollback policy and
/// the complete executable stream. Reads at most 512 MiB and never buffers the
/// executable in memory.
pub fn verify_package<R: Read>(
    package: &SignedModulePackage,
    executable: R,
    trust_store: &TrustStore,
    ledger: &InstallLedger,
) -> Result<VerifiedModulePackage, PackageError> {
    package.manifest.validate()?;
    validate_key_id(&package.signing_key_id)?;
    let manifest_bytes = package.manifest.canonical_bytes()?;
    let manifest_sha256: [u8; 32] = Sha256::digest(&manifest_bytes).into();
    ledger.check_candidate(&package.manifest, &manifest_sha256)?;

    let verifying_key = trust_store.verifying_key(&package.signing_key_id)?;
    let signature = Signature::from_slice(&package.signature)
        .map_err(|_| PackageError::InvalidSignatureLength)?;
    verifying_key
        .verify(&package.signing_bytes()?, &signature)
        .map_err(|_| PackageError::SignatureRejected)?;

    let executable_sha256 = hash_executable(executable)?;
    if executable_sha256 != package.manifest.executable_sha256 {
        return Err(PackageError::ExecutableDigestMismatch);
    }

    Ok(VerifiedModulePackage {
        manifest: package.manifest.clone(),
        signing_key_id: package.signing_key_id.clone(),
        manifest_sha256,
    })
}

/// Derive a stable publisher key identifier from an Ed25519 public key.
pub fn publisher_key_id(public_key: &[u8; 32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(PUBLISHER_KEY_DOMAIN);
    hasher.update(public_key);
    let digest = hasher.finalize();
    let mut id = String::from("ed25519:");
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut id, "{byte:02x}");
    }
    id
}

fn hash_executable<R: Read>(mut reader: R) -> Result<[u8; 32], PackageError> {
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];

    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > MAX_EXECUTABLE_BYTES {
            return Err(PackageError::ExecutableTooLarge {
                maximum: MAX_EXECUTABLE_BYTES,
            });
        }
        hasher.update(&buffer[..count]);
    }

    if total == 0 {
        return Err(PackageError::InvalidManifest(
            "executable must not be empty",
        ));
    }
    Ok(hasher.finalize().into())
}

fn push_string(output: &mut Vec<u8>, value: &str) -> Result<(), PackageError> {
    let length = u32::try_from(value.len())
        .map_err(|_| PackageError::InvalidManifest("manifest string is too large"))?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(value.as_bytes());
    Ok(())
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_be_bytes());
}

fn valid_module_id(value: &str) -> bool {
    value.len() <= MAX_MODULE_ID_BYTES
        && value.contains('.')
        && value.split('.').all(valid_dns_segment)
}

fn valid_identifier(value: &str, maximum: usize) -> bool {
    value.len() <= maximum && value.contains('.') && value.split('.').all(valid_dns_segment)
}

fn valid_dns_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.as_bytes()[0].is_ascii_lowercase()
        && segment
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn validate_key_id(key_id: &str) -> Result<(), PackageError> {
    if key_id.len() != 72
        || !key_id.starts_with("ed25519:")
        || !key_id[8..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PackageError::InvalidManifest("invalid publisher key ID"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Cursor;

    const MODULE_ID: &str = "org.otya.examples.echo";
    const OPERATION: &str = "org.otya.examples.echo.run";

    fn manifest(executable: &[u8], release_sequence: u64) -> ModulePackageManifest {
        ModulePackageManifest {
            format_version: PACKAGE_FORMAT_VERSION,
            module_id: MODULE_ID.to_owned(),
            name: "Echo".to_owned(),
            module_version: "1.0.0".to_owned(),
            release_sequence,
            module_api_version: 1,
            executable_sha256: Sha256::digest(executable).into(),
            operations: vec![ModulePackageOperation {
                kind: OPERATION.to_owned(),
                required_capabilities: vec!["echo.execute".to_owned()],
            }],
        }
    }

    fn signed_package(
        signing_key: &SigningKey,
        executable: &[u8],
        release_sequence: u64,
    ) -> SignedModulePackage {
        let mut trust = TrustStore::new();
        let key_id = trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trusted publisher key");

        let mut package = SignedModulePackage {
            manifest: manifest(executable, release_sequence),
            signing_key_id: key_id,
            signature: Vec::new(),
        };
        package.signature = signing_key
            .sign(&package.signing_bytes().expect("signing bytes"))
            .to_bytes()
            .to_vec();
        package
    }

    #[test]
    fn verifies_signature_manifest_and_exact_executable_stream() {
        let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
        let executable = b"trusted module executable";
        let package = signed_package(&signing_key, executable, 1);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");

        let verified = verify_package(
            &package,
            Cursor::new(executable),
            &trust,
            &InstallLedger::new(),
        )
        .expect("package verifies");

        assert_eq!(verified.manifest().module_id, MODULE_ID);
        let expected_digest: [u8; 32] = Sha256::digest(executable).into();
        assert_eq!(verified.manifest().executable_sha256, expected_digest);
        assert_eq!(verified.signing_key_id(), package.signing_key_id);
    }

    #[test]
    fn rejects_changed_manifest_and_changed_executable() {
        let signing_key = SigningKey::from_bytes(&[8_u8; 32]);
        let executable = b"module image";
        let package = signed_package(&signing_key, executable, 1);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");

        let mut changed_manifest = package.clone();
        changed_manifest.manifest.name = "Different".to_owned();
        assert!(matches!(
            verify_package(
                &changed_manifest,
                Cursor::new(executable),
                &trust,
                &InstallLedger::new()
            ),
            Err(PackageError::SignatureRejected)
        ));

        assert!(matches!(
            verify_package(
                &package,
                Cursor::new(b"substituted executable"),
                &trust,
                &InstallLedger::new()
            ),
            Err(PackageError::ExecutableDigestMismatch)
        ));
    }

    #[test]
    fn revoked_and_unknown_publishers_are_rejected() {
        let signing_key = SigningKey::from_bytes(&[9_u8; 32]);
        let executable = b"module image";
        let package = signed_package(&signing_key, executable, 1);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");
        trust
            .revoke_publisher(&package.signing_key_id)
            .expect("revoke publisher");

        assert!(matches!(
            verify_package(
                &package,
                Cursor::new(executable),
                &trust,
                &InstallLedger::new()
            ),
            Err(PackageError::RevokedPublisher(_))
        ));
        assert!(matches!(
            verify_package(
                &package,
                Cursor::new(executable),
                &TrustStore::new(),
                &InstallLedger::new()
            ),
            Err(PackageError::UnknownPublisher(_))
        ));
    }

    #[test]
    fn install_ledger_rejects_downgrade_and_same_sequence_replacement() {
        let signing_key = SigningKey::from_bytes(&[10_u8; 32]);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");
        let first = b"module release one";
        let package_one = signed_package(&signing_key, first, 10);
        let verified_one = verify_package(
            &package_one,
            Cursor::new(first),
            &trust,
            &InstallLedger::new(),
        )
        .expect("first package verifies");
        let mut ledger = InstallLedger::new();
        ledger
            .record_verified(&verified_one)
            .expect("record first release");

        let lower = signed_package(&signing_key, b"older build", 9);
        assert!(matches!(
            verify_package(&lower, Cursor::new(b"older build"), &trust, &ledger),
            Err(PackageError::RollbackDetected { .. })
        ));

        let same_sequence_replacement = signed_package(&signing_key, b"replacement build", 10);
        assert!(matches!(
            verify_package(
                &same_sequence_replacement,
                Cursor::new(b"replacement build"),
                &trust,
                &ledger
            ),
            Err(PackageError::RollbackDetected { .. })
        ));

        assert_eq!(ledger.installed_release(MODULE_ID), Some(10));
    }

    #[test]
    fn newer_release_can_be_recorded_but_identical_reinstall_is_idempotent() {
        let signing_key = SigningKey::from_bytes(&[11_u8; 32]);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");

        let first_bytes = b"release one";
        let first = signed_package(&signing_key, first_bytes, 1);
        let first_verified = verify_package(
            &first,
            Cursor::new(first_bytes),
            &trust,
            &InstallLedger::new(),
        )
        .expect("first package");
        let mut ledger = InstallLedger::new();
        ledger
            .record_verified(&first_verified)
            .expect("record first");

        let second_bytes = b"release two";
        let second = signed_package(&signing_key, second_bytes, 2);
        let second_verified = verify_package(&second, Cursor::new(second_bytes), &trust, &ledger)
            .expect("second package");
        ledger
            .record_verified(&second_verified)
            .expect("record second");
        ledger
            .record_verified(&second_verified)
            .expect("same package reinstall");

        assert_eq!(ledger.installed_release(MODULE_ID), Some(2));
    }

    #[test]
    fn canonical_manifest_is_stable_across_declaration_order() {
        let executable = b"image";
        let mut left = manifest(executable, 1);
        left.operations.push(ModulePackageOperation {
            kind: "org.otya.examples.echo.inspect".to_owned(),
            required_capabilities: vec!["echo.write".to_owned(), "echo.read".to_owned()],
        });
        let mut right = left.clone();
        right.operations.reverse();
        right.operations[0].required_capabilities.reverse();

        assert_eq!(
            left.canonical_bytes().expect("canonical"),
            right.canonical_bytes().expect("canonical")
        );
        right.operations[0]
            .required_capabilities
            .push("echo.read".to_owned());
        assert!(matches!(
            right.canonical_bytes(),
            Err(PackageError::InvalidManifest(_))
        ));
    }

    #[test]
    fn rejects_empty_executable_and_invalid_operation_namespace() {
        let mut invalid = manifest(b"", 1);
        invalid.operations[0].kind = "org.otya.other.operation".to_owned();
        assert!(matches!(
            invalid.validate(),
            Err(PackageError::InvalidManifest(_))
        ));

        let signing_key = SigningKey::from_bytes(&[12_u8; 32]);
        let empty_package = signed_package(&signing_key, b"", 1);
        let mut empty_trust = TrustStore::new();
        empty_trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");
        assert!(matches!(
            verify_package(
                &empty_package,
                Cursor::new(b""),
                &empty_trust,
                &InstallLedger::new()
            ),
            Err(PackageError::InvalidManifest(
                "executable must not be empty"
            ))
        ));

        let valid_manifest = manifest(b"not empty", 1);
        let mut package = signed_package(&signing_key, b"not empty", 1);
        package.signature.truncate(12);
        let mut trust = TrustStore::new();
        trust
            .trust_publisher(signing_key.verifying_key().to_bytes())
            .expect("trust publisher");
        assert!(matches!(
            verify_package(
                &package,
                Cursor::new(b"not empty"),
                &trust,
                &InstallLedger::new()
            ),
            Err(PackageError::InvalidSignatureLength)
        ));
        assert!(valid_manifest.validate().is_ok());
    }
}

#[cfg(test)]
mod package_container_tests {
    use super::*;
    use std::io::{Cursor, Read};

    fn container(executable: &[u8]) -> Vec<u8> {
        let manifest = ModulePackageManifest {
            format_version: PACKAGE_FORMAT_VERSION,
            module_id: "org.otya.examples.container".to_owned(),
            name: "Container test".to_owned(),
            module_version: "1.0.0".to_owned(),
            release_sequence: 1,
            module_api_version: 1,
            executable_sha256: Sha256::digest(executable).into(),
            operations: vec![ModulePackageOperation {
                kind: "org.otya.examples.container.run".to_owned(),
                required_capabilities: Vec::new(),
            }],
        };
        let package = SignedModulePackage {
            manifest,
            signing_key_id: format!("ed25519:{}", "0".repeat(64)),
            signature: vec![0; 64],
        };
        let source = toml::to_string(&package).expect("serialize signed manifest");
        let mut output = Vec::new();
        output.extend_from_slice(&PACKAGE_CONTAINER_MAGIC);
        output.extend_from_slice(&(source.len() as u32).to_be_bytes());
        output.extend_from_slice(&(executable.len() as u64).to_be_bytes());
        output.extend_from_slice(source.as_bytes());
        output.extend_from_slice(executable);
        output
    }

    #[test]
    fn reads_exact_single_payload_container() {
        let bytes = container(b"module-bytes");
        let mut archive = read_package_container(Cursor::new(bytes)).expect("parse package");
        assert_eq!(
            archive.package().manifest.module_id,
            "org.otya.examples.container"
        );
        let mut payload = Vec::new();
        archive
            .executable_mut()
            .read_to_end(&mut payload)
            .expect("read payload");
        assert_eq!(payload, b"module-bytes");
        archive.finish().expect("container must end exactly");
    }

    #[test]
    fn rejects_invalid_magic_and_trailing_data() {
        let mut invalid = container(b"payload");
        invalid[0] = b'X';
        assert!(matches!(
            read_package_container(Cursor::new(invalid)),
            Err(PackageError::InvalidContainerMagic)
        ));

        let mut trailing = container(b"payload");
        trailing.push(0);
        let mut archive =
            read_package_container(Cursor::new(trailing)).expect("parse container with suffix");
        io::copy(archive.executable_mut(), &mut io::sink()).expect("consume executable");
        assert!(matches!(
            archive.finish(),
            Err(PackageError::TrailingContainerData)
        ));
    }

    #[test]
    fn rejects_truncated_and_oversized_payloads() {
        let mut truncated = container(b"payload");
        truncated.pop();
        let mut archive =
            read_package_container(Cursor::new(truncated)).expect("parse truncated container");
        io::copy(archive.executable_mut(), &mut io::sink()).expect("consume available bytes");
        assert!(matches!(
            archive.finish(),
            Err(PackageError::TruncatedContainer)
        ));

        let mut oversized = Vec::new();
        oversized.extend_from_slice(&PACKAGE_CONTAINER_MAGIC);
        oversized.extend_from_slice(&1_u32.to_be_bytes());
        oversized.extend_from_slice(&(MAX_EXECUTABLE_BYTES + 1).to_be_bytes());
        oversized.push(b'x');
        assert!(matches!(
            read_package_container(Cursor::new(oversized)),
            Err(PackageError::InvalidContainerExecutableLength)
        ));
    }
}
