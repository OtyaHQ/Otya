use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::manifest::{DeploymentManifest, Environment, ProviderKind, ResourceKind};

pub const INVENTORY_SCHEMA_VERSION: &str = "otya.inventory/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub schema_version: String,
    pub provider: ProviderKind,
    pub account_id: String,
    pub environment: Environment,
    #[serde(default)]
    pub coverage: Vec<InventoryCoverage>,
    #[serde(default)]
    pub resources: Vec<ObservedResource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageStatus {
    Complete,
    PermissionMissing,
    Unauthorized,
    Unsupported,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryCoverage {
    pub kind: ResourceKind,
    pub status: CoverageStatus,
    #[serde(default)]
    pub required_permission: Option<String>,
    #[serde(default)]
    pub issue_code: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedResource {
    pub kind: ResourceKind,
    pub name: String,
    #[serde(default)]
    pub external_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanAction {
    Create,
    Keep,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedResource {
    pub resource_id: String,
    pub kind: ResourceKind,
    pub name: String,
    pub required: bool,
    pub action: PlanAction,
    pub external_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentPlan {
    pub schema_version: String,
    pub application_id: String,
    pub application_version: String,
    pub provider: ProviderKind,
    pub profile: crate::manifest::DeploymentProfile,
    pub account_id: String,
    pub environment: Environment,
    pub approval_required: bool,
    pub conflicts_resolved: bool,
    pub apply_enabled: bool,
    pub resources: Vec<PlannedResource>,
    pub safety_note: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlannerError {
    #[error("inventory schema is unsupported: {0}")]
    UnsupportedInventorySchema(String),
    #[error("inventory provider does not match the application manifest")]
    ProviderMismatch,
    #[error("inventory environment does not match the requested deployment environment")]
    EnvironmentMismatch,
    #[error("inventory account id must not be empty")]
    MissingAccountId,
    #[error("inventory coverage contains duplicate entries for resource kind: {0:?}")]
    DuplicateCoverage(ResourceKind),
}

pub fn build_plan(
    manifest: &DeploymentManifest,
    inventory: &Inventory,
) -> Result<DeploymentPlan, PlannerError> {
    if inventory.schema_version != INVENTORY_SCHEMA_VERSION {
        return Err(PlannerError::UnsupportedInventorySchema(
            inventory.schema_version.clone(),
        ));
    }
    if inventory.provider != manifest.deployment.provider {
        return Err(PlannerError::ProviderMismatch);
    }
    if inventory.environment != manifest.deployment.environment {
        return Err(PlannerError::EnvironmentMismatch);
    }
    if inventory.account_id.trim().is_empty() {
        return Err(PlannerError::MissingAccountId);
    }

    let mut coverage_kinds = std::collections::HashSet::new();
    for item in &inventory.coverage {
        if !coverage_kinds.insert(item.kind.clone()) {
            return Err(PlannerError::DuplicateCoverage(item.kind.clone()));
        }
    }

    let resources = manifest
        .resources
        .iter()
        .map(|desired| {
            let coverage = inventory.coverage.iter().find(|item| item.kind == desired.kind);
            let coverage_complete = matches!(
                coverage.map(|item| item.status),
                Some(CoverageStatus::Complete)
            );

            if !coverage_complete {
                let reason = match coverage {
                    Some(item) => {
                        let mut reason = format!(
                            "inventory coverage is {:?}",
                            item.status
                        );
                        if let Some(permission) = &item.required_permission {
                            reason.push_str(&format!(
                                "; minimum read permission: {permission}"
                            ));
                        }
                        if let Some(code) = item.issue_code {
                            reason.push_str(&format!("; Cloudflare error code: {code}"));
                        }
                        reason.push_str("; refusing to infer that the resource is absent");
                        reason
                    },
                    None => "inventory does not include a coverage result for this resource type; refusing to infer that the resource is absent".to_owned(),
                };
                return PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    required: desired.required,
                    action: PlanAction::Conflict,
                    external_id: None,
                    reason: Some(reason),
                };
            }

            let matches = inventory
                .resources
                .iter()
                .filter(|observed| observed.kind == desired.kind && observed.name == desired.name)
                .collect::<Vec<_>>();

            if matches.len() == 1 && matches[0].external_id.is_some() {
                let found = matches[0];
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    required: desired.required,
                    action: PlanAction::Keep,
                    external_id: found.external_id.clone(),
                    reason: None,
                }
            } else if matches.len() == 1 {
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    required: desired.required,
                    action: PlanAction::Conflict,
                    external_id: None,
                    reason: Some(
                        "matching inventory record has no provider resource ID; refusing adoption"
                            .to_owned(),
                    ),
                }
            } else if matches.len() > 1 {
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    required: desired.required,
                    action: PlanAction::Conflict,
                    external_id: None,
                    reason: Some(
                        "multiple matching resources were found; refusing ambiguous adoption"
                            .to_owned(),
                    ),
                }
            } else {
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    required: desired.required,
                    action: PlanAction::Create,
                    external_id: None,
                    reason: None,
                }
            }
        })
        .collect::<Vec<_>>();

    let conflicts_resolved = resources
        .iter()
        .all(|resource| resource.action != PlanAction::Conflict);
    let creates_resources = resources
        .iter()
        .any(|resource| resource.action == PlanAction::Create);

    Ok(DeploymentPlan {
        schema_version: "otya.plan/v1".to_owned(),
        application_id: manifest.application.id.clone(),
        application_version: manifest.application.version.clone(),
        provider: manifest.deployment.provider,
        profile: manifest.deployment.profile,
        account_id: inventory.account_id.clone(),
        environment: manifest.deployment.environment,
        approval_required: creates_resources
            || manifest.deployment.environment == Environment::Production,
        conflicts_resolved,
        apply_enabled: false,
        resources,
        safety_note: "Preview only. This planner reads a local inventory snapshot and never contacts Cloudflare or mutates resources. Apply is disabled in this release; a live inventory, permission checks and explicit customer approval are required before any future apply implementation.".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::DeploymentManifest;

    const OPOINT_MANIFEST: &str = r#"
schema_version = "otya.deployment/v1"
[application]
id = "opoint"
name = "Opoint"
version = "0.1.0"
[deployment]
provider = "cloudflare"
profile = "customer_owned_standalone"
environment = "development"
[[resources]]
id = "api"
kind = "worker"
name = "opoint-api"
"#;

    fn inventory(resources: Vec<ObservedResource>) -> Inventory {
        Inventory {
            schema_version: INVENTORY_SCHEMA_VERSION.to_owned(),
            provider: ProviderKind::Cloudflare,
            account_id: "account-for-test".to_owned(),
            environment: Environment::Development,
            coverage: vec![InventoryCoverage {
                kind: ResourceKind::Worker,
                status: CoverageStatus::Complete,
                required_permission: Some("Workers Scripts Read".to_owned()),
                issue_code: None,
            }],
            resources,
        }
    }

    #[test]
    fn empty_inventory_plans_only_declared_resources_for_creation() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let plan = build_plan(&manifest, &inventory(Vec::new())).expect("plan");

        assert!(plan.conflicts_resolved);
        assert!(!plan.apply_enabled);
        assert_eq!(plan.resources.len(), manifest.resources.len());
        assert!(
            plan.resources
                .iter()
                .all(|item| item.action == PlanAction::Create)
        );
        assert!(plan.approval_required);
    }

    #[test]
    fn matching_resources_are_kept_and_adopted_by_provider_id() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let first = &manifest.resources[0];
        let observed = ObservedResource {
            kind: first.kind.clone(),
            name: first.name.clone(),
            external_id: Some("existing-worker-id".to_owned()),
        };

        let plan = build_plan(&manifest, &inventory(vec![observed])).expect("plan");
        assert_eq!(plan.resources[0].action, PlanAction::Keep);
        assert_eq!(
            plan.resources[0].external_id.as_deref(),
            Some("existing-worker-id")
        );
    }

    #[test]
    fn ambiguous_duplicate_resources_are_conflicts() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let first = &manifest.resources[0];
        let observed = inventory(vec![
            ObservedResource {
                kind: first.kind.clone(),
                name: first.name.clone(),
                external_id: Some("worker-one".to_owned()),
            },
            ObservedResource {
                kind: first.kind.clone(),
                name: first.name.clone(),
                external_id: Some("worker-two".to_owned()),
            },
        ]);

        let plan = build_plan(&manifest, &observed).expect("plan");
        assert_eq!(plan.resources[0].action, PlanAction::Conflict);
        assert!(!plan.conflicts_resolved);
        assert!(!plan.apply_enabled);
    }

    #[test]
    fn matching_resources_without_provider_ids_are_conflicts() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let first = &manifest.resources[0];
        let observed = ObservedResource {
            kind: first.kind.clone(),
            name: first.name.clone(),
            external_id: None,
        };

        let plan = build_plan(&manifest, &inventory(vec![observed])).expect("plan");
        assert_eq!(plan.resources[0].action, PlanAction::Conflict);
        assert!(!plan.conflicts_resolved);
        assert!(!plan.apply_enabled);
    }

    #[test]
    fn missing_coverage_is_a_conflict_not_a_create_action() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let mut observed = inventory(Vec::new());
        observed.coverage.clear();

        let plan = build_plan(&manifest, &observed).expect("plan");
        assert_eq!(plan.resources[0].action, PlanAction::Conflict);
        assert!(!plan.conflicts_resolved);
        assert!(!plan.apply_enabled);
    }

    #[test]
    fn permission_missing_coverage_is_a_conflict_with_a_permission_hint() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let mut observed = inventory(Vec::new());
        observed.coverage[0].status = CoverageStatus::PermissionMissing;
        observed.coverage[0].issue_code = Some(10000);

        let plan = build_plan(&manifest, &observed).expect("plan");
        assert_eq!(plan.resources[0].action, PlanAction::Conflict);
        assert!(
            plan.resources[0]
                .reason
                .as_deref()
                .unwrap_or_default()
                .contains("Workers Scripts Read")
        );
        assert!(!plan.apply_enabled);
    }

    #[test]
    fn inventory_must_match_manifest_environment() {
        let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
        let mut observed = inventory(Vec::new());
        observed.environment = Environment::Production;
        assert_eq!(
            build_plan(&manifest, &observed),
            Err(PlannerError::EnvironmentMismatch)
        );
    }
}
