#![forbid(unsafe_code)]

pub mod distribution;
pub mod manifest;
pub mod planner;

pub use distribution::{
    CapabilityRequirement, ComponentKind, ComponentSpec, DatabaseEngine, DatabaseRequirement,
    DistributionError, DistributionIdentity, DistributionKind, DistributionManifest,
    HostTarget, ImplementationStatus, ProductDependency, ReleaseChannel, SecretReference,
    TargetSpec, DISTRIBUTION_SCHEMA_VERSION,
};
pub use manifest::{
    ApplicationSpec, BindingSpec, DEPLOYMENT_SCHEMA_VERSION, DeploymentManifest, DeploymentProfile,
    DeploymentSpec, Environment, ManifestError, ProviderKind, ResourceKind, ResourceSpec,
    SecretRequirement, ValidationIssue,
};
pub use planner::{
    CoverageStatus, DeploymentPlan, INVENTORY_SCHEMA_VERSION, Inventory, InventoryCoverage,
    ObservedResource, PlanAction, PlannedResource, PlannerError, build_plan,
};
