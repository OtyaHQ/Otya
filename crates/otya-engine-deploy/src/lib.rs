#![forbid(unsafe_code)]

pub mod manifest;
pub mod planner;

pub use manifest::{
    ApplicationSpec, BindingSpec, DEPLOYMENT_SCHEMA_VERSION, DeploymentManifest, DeploymentProfile,
    DeploymentSpec, Environment, ManifestError, ProviderKind, ResourceKind, ResourceSpec,
    SecretRequirement, ValidationIssue,
};
pub use planner::{
    DeploymentPlan, INVENTORY_SCHEMA_VERSION, Inventory, ObservedResource, PlanAction,
    PlannedResource, PlannerError, build_plan,
};
