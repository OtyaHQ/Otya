#![forbid(unsafe_code)]

//! Installation-local registry for trusted Otya operation modules.
//!
//! Manifests declare operation kinds and requested capabilities. A trusted
//! host supplies an independent approval. This crate does not dynamically
//! load native libraries, execute arbitrary scripts or sandbox third-party code.

use std::collections::{BTreeMap, BTreeSet};

use otya_engine_contracts::CapabilityId;

use otya_engine_supervisor::{
    ExecutionGrant, OperationHandler, OperationSupervisor, SupervisorError,
};

pub const MODULE_API_VERSION: u32 = 1;
pub const MAX_MODULE_OPERATIONS: usize = 64;
pub const MAX_MODULE_ID_BYTES: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleOperation {
    pub kind: &'static str,
    pub required_capabilities: &'static [&'static str],
}

impl ModuleOperation {
    pub const fn new(kind: &'static str, required_capabilities: &'static [&'static str]) -> Self {
        Self {
            kind,
            required_capabilities,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ModuleManifest {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub module_api_version: u32,
    pub operations: &'static [ModuleOperation],
}

/// Created by the trusted installation host, never by module metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorModuleApproval {
    module_id: String,
    enabled: bool,
    granted_capabilities: BTreeSet<String>,
}

impl OperatorModuleApproval {
    pub fn new<I, S>(
        module_id: impl Into<String>,
        enabled: bool,
        granted_capabilities: I,
    ) -> Result<Self, ModuleError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let module_id = module_id.into();
        if !valid_module_id(&module_id) {
            return Err(ModuleError::InvalidManifest(
                "module id must be reverse-DNS style and at most 120 bytes",
            ));
        }
        let mut granted = BTreeSet::new();
        for capability in granted_capabilities {
            let capability = capability.into();
            if !valid_capability(&capability) {
                return Err(ModuleError::InvalidCapability(capability));
            }
            granted.insert(capability);
        }
        Ok(Self {
            module_id,
            enabled,
            granted_capabilities: granted,
        })
    }

    pub fn module_id(&self) -> &str {
        &self.module_id
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn granted_capabilities(&self) -> impl Iterator<Item = &str> {
        self.granted_capabilities.iter().map(String::as_str)
    }
}

/// A statically linked implementation trusted by the local host.
pub trait OperationModule: Send + Sync {
    fn manifest(&self) -> &'static ModuleManifest;
    fn register_handlers(
        &self,
        registrar: &mut ModuleHandlerRegistrar<'_>,
    ) -> Result<(), ModuleError>;
}

/// Registration is restricted to operation kinds in the module manifest.
pub struct ModuleHandlerRegistrar<'a> {
    declarations: &'a BTreeMap<String, Vec<String>>,
    handlers: &'a mut BTreeMap<String, Box<dyn OperationHandler>>,
}

impl ModuleHandlerRegistrar<'_> {
    pub fn register<H>(&mut self, kind: impl Into<String>, handler: H) -> Result<(), ModuleError>
    where
        H: OperationHandler + 'static,
    {
        let kind = kind.into();
        if !self.declarations.contains_key(&kind) {
            return Err(ModuleError::UndeclaredOperation(kind));
        }
        if self.handlers.contains_key(&kind) {
            return Err(ModuleError::DuplicateOperationHandler(kind));
        }
        self.handlers.insert(kind, Box::new(handler));
        Ok(())
    }
}

struct RegisteredModule {
    manifest: &'static ModuleManifest,
    approval: OperatorModuleApproval,
    handlers: BTreeMap<String, Box<dyn OperationHandler>>,
}

#[derive(Default)]
pub struct ModuleRegistry {
    modules: BTreeMap<String, RegisteredModule>,
}

impl ModuleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a statically linked module under independent operator policy.
    /// Disabled modules are inventoried but their handler callback is not run.
    pub fn register_module<M>(
        &mut self,
        module: M,
        approval: OperatorModuleApproval,
    ) -> Result<(), ModuleError>
    where
        M: OperationModule + 'static,
    {
        let manifest = module.manifest();
        validate_manifest(manifest)?;
        if manifest.module_api_version != MODULE_API_VERSION {
            return Err(ModuleError::IncompatibleModuleApi {
                required: manifest.module_api_version,
                supported: MODULE_API_VERSION,
            });
        }
        if approval.module_id != manifest.id {
            return Err(ModuleError::ApprovalForDifferentModule);
        }
        if self.modules.contains_key(manifest.id) {
            return Err(ModuleError::DuplicateModule);
        }

        let mut requested = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        for operation in manifest.operations {
            if !kinds.insert(operation.kind) {
                return Err(ModuleError::DuplicateOperationKind(
                    operation.kind.to_owned(),
                ));
            }
            requested.extend(
                operation
                    .required_capabilities
                    .iter()
                    .map(|cap| (*cap).to_owned()),
            );
        }
        for capability in &approval.granted_capabilities {
            if !requested.contains(capability) {
                return Err(ModuleError::UnrequestedCapability(capability.clone()));
            }
        }
        for existing in self.modules.values() {
            for operation in existing.manifest.operations {
                if kinds.contains(operation.kind) {
                    return Err(ModuleError::DuplicateOperationKind(
                        operation.kind.to_owned(),
                    ));
                }
            }
        }

        let mut handlers = BTreeMap::new();
        if approval.enabled {
            let declarations = manifest
                .operations
                .iter()
                .map(|operation| {
                    (
                        operation.kind.to_owned(),
                        operation
                            .required_capabilities
                            .iter()
                            .map(|cap| (*cap).to_owned())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<BTreeMap<_, _>>();
            let mut registrar = ModuleHandlerRegistrar {
                declarations: &declarations,
                handlers: &mut handlers,
            };
            module.register_handlers(&mut registrar)?;
            for operation in manifest.operations {
                if !handlers.contains_key(operation.kind) {
                    return Err(ModuleError::MissingOperationHandler(
                        operation.kind.to_owned(),
                    ));
                }
            }
        }

        self.modules.insert(
            manifest.id.to_owned(),
            RegisteredModule {
                manifest,
                approval,
                handlers,
            },
        );
        Ok(())
    }

    /// Issue a module-scoped execution grant with only fully approved operations.
    pub fn execution_grant_for(&self, module_id: &str) -> Result<ExecutionGrant, ModuleError> {
        let module = self
            .modules
            .get(module_id)
            .ok_or_else(|| ModuleError::UnknownModule(module_id.to_owned()))?;
        let allowed = if module.approval.enabled {
            module
                .manifest
                .operations
                .iter()
                .filter(|operation| {
                    operation.required_capabilities.iter().all(|capability| {
                        module.approval.granted_capabilities.contains(*capability)
                    })
                })
                .map(|operation| operation.kind.to_owned())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let capabilities = if module.approval.enabled {
            module
                .approval
                .granted_capabilities
                .iter()
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        Ok(ExecutionGrant::new(
            format!("module.{}", module.manifest.id),
            allowed,
            capabilities,
        )?)
    }

    /// Move approved handlers into a supervisor in one atomic registration batch.
    pub fn attach_handlers(
        self,
        supervisor: &mut OperationSupervisor<'_>,
    ) -> Result<(), ModuleError> {
        let mut registrations = Vec::new();
        for mut module in self.modules.into_values() {
            if !module.approval.enabled {
                continue;
            }
            for operation in module.manifest.operations {
                let approved = operation
                    .required_capabilities
                    .iter()
                    .all(|capability| module.approval.granted_capabilities.contains(*capability));
                if !approved {
                    continue;
                }
                let handler = module.handlers.remove(operation.kind).ok_or_else(|| {
                    ModuleError::MissingOperationHandler(operation.kind.to_owned())
                })?;
                let capabilities = operation
                    .required_capabilities
                    .iter()
                    .map(|capability| (*capability).to_owned())
                    .collect();
                registrations.push((operation.kind.to_owned(), capabilities, handler));
            }
        }
        supervisor.register_boxed_many(registrations)?;
        Ok(())
    }

    pub fn module_count(&self) -> usize {
        self.modules.len()
    }

    pub fn list(&self) -> Vec<ModuleInfo> {
        self.modules
            .values()
            .map(|module| {
                let requested_capabilities = module
                    .manifest
                    .operations
                    .iter()
                    .flat_map(|operation| operation.required_capabilities.iter())
                    .map(|capability| (*capability).to_owned())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let executable_operations = if module.approval.enabled {
                    module
                        .manifest
                        .operations
                        .iter()
                        .filter(|operation| {
                            operation.required_capabilities.iter().all(|capability| {
                                module.approval.granted_capabilities.contains(*capability)
                            })
                        })
                        .map(|operation| operation.kind.to_owned())
                        .collect()
                } else {
                    Vec::new()
                };
                ModuleInfo {
                    id: module.manifest.id.to_owned(),
                    name: module.manifest.name.to_owned(),
                    version: module.manifest.version.to_owned(),
                    enabled: module.approval.enabled,
                    requested_capabilities,
                    granted_capabilities: module
                        .approval
                        .granted_capabilities
                        .iter()
                        .cloned()
                        .collect(),
                    executable_operations,
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub requested_capabilities: Vec<String>,
    pub granted_capabilities: Vec<String>,
    pub executable_operations: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ModuleError {
    #[error("invalid module manifest: {0}")]
    InvalidManifest(&'static str),
    #[error("module API version {required} is unsupported; current version is {supported}")]
    IncompatibleModuleApi { required: u32, supported: u32 },
    #[error("module is not registered: {0}")]
    UnknownModule(String),
    #[error("operator approval targets a different module")]
    ApprovalForDifferentModule,
    #[error("module is already registered")]
    DuplicateModule,
    #[error("operation kind is duplicated: {0}")]
    DuplicateOperationKind(String),
    #[error("invalid capability identifier: {0}")]
    InvalidCapability(String),
    #[error("operator approved a capability the module did not request: {0}")]
    UnrequestedCapability(String),
    #[error("module attempted to bind an undeclared operation: {0}")]
    UndeclaredOperation(String),
    #[error("module registered an operation handler twice: {0}")]
    DuplicateOperationHandler(String),
    #[error("module omitted its declared operation handler: {0}")]
    MissingOperationHandler(String),
    #[error("supervisor registration rejected module handlers: {0}")]
    Supervisor(#[from] SupervisorError),
}

fn validate_manifest(manifest: &ModuleManifest) -> Result<(), ModuleError> {
    if !valid_module_id(manifest.id) {
        return Err(ModuleError::InvalidManifest(
            "id must be a reverse-DNS identifier of at most 120 bytes",
        ));
    }
    if manifest.name.trim().is_empty()
        || manifest.name.len() > 128
        || manifest.name.chars().any(char::is_control)
    {
        return Err(ModuleError::InvalidManifest(
            "name must be 1-128 printable characters",
        ));
    }
    if manifest.version.trim().is_empty()
        || manifest.version.len() > 64
        || !manifest.version.is_ascii()
        || manifest.version.chars().any(char::is_whitespace)
    {
        return Err(ModuleError::InvalidManifest(
            "version must be a non-empty ASCII string",
        ));
    }
    if manifest.operations.is_empty() || manifest.operations.len() > MAX_MODULE_OPERATIONS {
        return Err(ModuleError::InvalidManifest(
            "module must declare between 1 and 64 operations",
        ));
    }
    let prefix = format!("{}.", manifest.id);
    for operation in manifest.operations {
        if !valid_operation_kind(operation.kind) || !operation.kind.starts_with(&prefix) {
            return Err(ModuleError::InvalidManifest(
                "operation kinds must be valid identifiers prefixed by the module id",
            ));
        }
        for capability in operation.required_capabilities {
            if !valid_capability(capability) {
                return Err(ModuleError::InvalidCapability((*capability).to_owned()));
            }
        }
    }
    Ok(())
}

fn valid_module_id(value: &str) -> bool {
    value.len() <= MAX_MODULE_ID_BYTES
        && value.contains('.')
        && value.split('.').all(valid_dns_segment)
}
fn valid_operation_kind(value: &str) -> bool {
    value.len() <= 128 && value.contains('.') && value.split('.').all(valid_dns_segment)
}
fn valid_capability(value: &str) -> bool {
    value.contains('.') && CapabilityId::new(value.to_owned()).is_ok()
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

#[cfg(test)]
mod tests {
    use super::*;
    use otya_engine_supervisor::{HandlerControl, HandlerFailure, OperationContext};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const MODULE_ID: &str = "org.otya.tests.mail";
    const SEND_KIND: &str = "org.otya.tests.mail.send";
    const READ_KIND: &str = "org.otya.tests.mail.read";
    const SEND_CAPABILITY: &str = "mail.send";
    const READ_CAPABILITY: &str = "mail.read";

    static OPERATIONS: [ModuleOperation; 2] = [
        ModuleOperation::new(SEND_KIND, &[SEND_CAPABILITY]),
        ModuleOperation::new(READ_KIND, &[READ_CAPABILITY]),
    ];
    static MANIFEST: ModuleManifest = ModuleManifest {
        id: MODULE_ID,
        name: "Test Mail Module",
        version: "1.0.0",
        module_api_version: MODULE_API_VERSION,
        operations: &OPERATIONS,
    };

    struct TestHandler;
    impl OperationHandler for TestHandler {
        fn execute(
            &self,
            _operation: &OperationContext,
            _control: &mut HandlerControl<'_, '_>,
        ) -> Result<serde_json::Value, HandlerFailure> {
            Ok(serde_json::json!({"ok":true}))
        }
    }

    struct TestModule {
        calls: Arc<AtomicUsize>,
    }
    impl OperationModule for TestModule {
        fn manifest(&self) -> &'static ModuleManifest {
            &MANIFEST
        }
        fn register_handlers(
            &self,
            registrar: &mut ModuleHandlerRegistrar<'_>,
        ) -> Result<(), ModuleError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            registrar.register(SEND_KIND, TestHandler)?;
            registrar.register(READ_KIND, TestHandler)?;
            Ok(())
        }
    }

    fn approval(enabled: bool, capabilities: &[&str]) -> OperatorModuleApproval {
        OperatorModuleApproval::new(MODULE_ID, enabled, capabilities.iter().copied())
            .expect("test approval")
    }

    #[test]
    fn operator_approval_filters_operations_by_required_capabilities() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                TestModule {
                    calls: Arc::clone(&calls),
                },
                approval(true, &[READ_CAPABILITY]),
            )
            .expect("module should register");
        let grant = registry.execution_grant_for(MODULE_ID).expect("grant");
        assert_eq!(grant.scope(), "module.org.otya.tests.mail");
        assert!(grant.allows_kind(READ_KIND));
        assert!(!grant.allows_kind(SEND_KIND));
        assert!(grant.has_capability(READ_CAPABILITY));
        assert!(!grant.has_capability(SEND_CAPABILITY));
        let info = registry.list();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].requested_capabilities.len(), 2);
        assert_eq!(info[0].granted_capabilities, vec![READ_CAPABILITY]);
        assert_eq!(info[0].executable_operations, vec![READ_KIND]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn disabled_module_does_not_register_handlers_or_receive_a_grant() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                TestModule {
                    calls: Arc::clone(&calls),
                },
                approval(false, &[READ_CAPABILITY]),
            )
            .expect("disabled module");
        let grant = registry.execution_grant_for(MODULE_ID).expect("grant");
        assert!(!grant.allows_kind(READ_KIND));
        assert!(!grant.has_capability(READ_CAPABILITY));
        assert!(registry.list()[0].executable_operations.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn operator_cannot_add_unrequested_capabilities() {
        let mut registry = ModuleRegistry::new();
        let error = registry
            .register_module(
                TestModule {
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                approval(true, &["payments.transfer"]),
            )
            .expect_err("unrequested capability");
        assert!(matches!(error, ModuleError::UnrequestedCapability(_)));
    }

    #[test]
    fn module_cannot_register_an_undeclared_operation() {
        struct BadModule;
        impl OperationModule for BadModule {
            fn manifest(&self) -> &'static ModuleManifest {
                &MANIFEST
            }
            fn register_handlers(
                &self,
                registrar: &mut ModuleHandlerRegistrar<'_>,
            ) -> Result<(), ModuleError> {
                registrar.register("org.otya.tests.mail.admin", TestHandler)?;
                Ok(())
            }
        }
        let mut registry = ModuleRegistry::new();
        let error = registry
            .register_module(
                BadModule,
                approval(true, &[READ_CAPABILITY, SEND_CAPABILITY]),
            )
            .expect_err("undeclared operation");
        assert!(matches!(error, ModuleError::UndeclaredOperation(_)));
    }

    #[test]
    fn enabled_module_must_bind_every_declared_operation() {
        struct PartialModule;
        impl OperationModule for PartialModule {
            fn manifest(&self) -> &'static ModuleManifest {
                &MANIFEST
            }
            fn register_handlers(
                &self,
                registrar: &mut ModuleHandlerRegistrar<'_>,
            ) -> Result<(), ModuleError> {
                registrar.register(SEND_KIND, TestHandler)?;
                Ok(())
            }
        }
        let mut registry = ModuleRegistry::new();
        let error = registry
            .register_module(
                PartialModule,
                approval(true, &[READ_CAPABILITY, SEND_CAPABILITY]),
            )
            .expect_err("missing handler");
        assert!(matches!(error, ModuleError::MissingOperationHandler(_)));
    }

    #[test]
    fn approval_must_target_exact_module() {
        let wrong = OperatorModuleApproval::new("org.otya.tests.other", true, [READ_CAPABILITY])
            .expect("valid other module ID");
        let mut registry = ModuleRegistry::new();
        let error = registry
            .register_module(
                TestModule {
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                wrong,
            )
            .expect_err("wrong module ID");
        assert!(matches!(error, ModuleError::ApprovalForDifferentModule));
    }
}
