use serde::Serialize;

use crate::manifest::{DeploymentManifest, Environment, ResourceSpec};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeploymentPlan {
    pub plan_version: u32,
    pub application_id: String,
    pub application_version: String,
    pub profile: String,
    pub environment: Environment,
    pub requires_live_inventory: bool,
    pub apply_enabled: bool,
    pub steps: Vec<PlanStep>,
    pub secret_references: Vec<SecretPlanEntry>,
    pub safety_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PlanStep {
    pub resource_kind: String,
    pub resource_name: String,
    pub binding: Option<String>,
    pub target_worker: Option<String>,
    pub operation: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SecretPlanEntry {
    pub name: String,
    pub target_worker: String,
    pub required: bool,
    pub value_included: bool,
}

impl DeploymentPlan {
    /// Build a desired-state preview only. This does not inspect or mutate Cloudflare.
    pub fn from_manifest(manifest: &DeploymentManifest) -> Self {
        let steps = manifest
            .resources
            .iter()
            .map(|resource| PlanStep {
                resource_kind: resource.kind().to_owned(),
                resource_name: resource.name().to_owned(),
                binding: resource.binding().map(str::to_owned),
                target_worker: resource.target_worker().map(str::to_owned),
                operation: operation_for(resource).to_owned(),
            })
            .collect();

        let secret_references = manifest
            .secrets
            .iter()
            .map(|secret| SecretPlanEntry {
                name: secret.name.clone(),
                target_worker: secret.worker.clone(),
                required: secret.required,
                value_included: false,
            })
            .collect();

        let profile = match manifest.deployment.profile {
            crate::manifest::DeploymentProfile::CustomerOwnedStandalone => {
                "customer_owned_standalone"
            }
            crate::manifest::DeploymentProfile::OtyaEcosystem => "otya_ecosystem",
        };

        Self {
            plan_version: 1,
            application_id: manifest.application.id.clone(),
            application_version: manifest.application.version.clone(),
            profile: profile.to_owned(),
            environment: manifest.deployment.environment,
            requires_live_inventory: true,
            apply_enabled: false,
            steps,
            secret_references,
            safety_note: "Preview only: no account inventory was read and no resources were changed. A live provider inventory, permission check, reviewed plan, and explicit customer approval are required before apply can be implemented.".to_owned(),
        }
    }
}

fn operation_for(resource: &ResourceSpec) -> &'static str {
    match resource {
        ResourceSpec::Worker { .. } => "inspect_then_deploy_or_adopt",
        ResourceSpec::D1 { .. }
        | ResourceSpec::R2 { .. }
        | ResourceSpec::Kv { .. }
        | ResourceSpec::Queue { .. } => "inspect_then_create_or_adopt",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::DeploymentManifest;

    #[test]
    fn plan_is_explicitly_read_only_until_inventory_and_approval_exist() {
        let manifest = DeploymentManifest::parse(
            r#"
schema_version = 1
[application]
id = "oweb"
version = "0.1.0"
[deployment]
profile = "customer_owned_standalone"
environment = "staging"
[[resources]]
kind = "worker"
name = "oweb-site"
entrypoint = "worker/index.mjs"
"#,
        )
        .expect("valid manifest");

        let plan = DeploymentPlan::from_manifest(&manifest);
        assert!(plan.requires_live_inventory);
        assert!(!plan.apply_enabled);
        assert_eq!(plan.steps[0].operation, "inspect_then_deploy_or_adopt");
    }
}
