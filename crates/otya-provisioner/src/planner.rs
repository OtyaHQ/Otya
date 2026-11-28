use serde::{Deserialize, Serialize};

use crate::manifest::{
    DeploymentManifest, Environment, ProviderKind, ResourceKind,
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    #[serde(default)]
    pub resources: Vec<ObservedResource>,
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
    pub environment: Environment,
    pub approval_required: bool,
    pub safe_to_apply: bool,
    pub resources: Vec<PlannedResource>,
}

pub fn build_plan(manifest: &DeploymentManifest, inventory: &Inventory) -> DeploymentPlan {
    let resources = manifest
        .resources
        .iter()
        .map(|desired| {
            let matches: Vec<&ObservedResource> = inventory
                .resources
                .iter()
                .filter(|observed| {
                    observed.kind == desired.kind && observed.name == desired.name
                })
                .collect();

            if matches.len() == 1 {
                let found = matches[0];
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
                    action: PlanAction::Keep,
                    external_id: found.external_id.clone(),
                    reason: None,
                }
            } else if matches.len() > 1 {
                PlannedResource {
                    resource_id: desired.id.clone(),
                    kind: desired.kind.clone(),
                    name: desired.name.clone(),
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
                    action: PlanAction::Create,
                    external_id: None,
                    reason: None,
                }
            }
        })
        .collect::<Vec<_>>();

    let safe_to_apply = resources
        .iter()
        .all(|resource| resource.action != PlanAction::Conflict);

    DeploymentPlan {
        schema_version: "otya.plan/v1".to_owned(),
        application_id: manifest.application.id.clone(),
        application_version: manifest.application.version.clone(),
        provider: manifest.deployment.provider,
        environment: manifest.deployment.environment,
        approval_required: manifest.deployment.environment == Environment::Production,
        safe_to_apply,
        resources,
    }
}
