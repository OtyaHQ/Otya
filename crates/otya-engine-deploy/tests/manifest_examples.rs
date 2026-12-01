use otya_engine_deploy::{
    DeploymentManifest, Environment, INVENTORY_SCHEMA_VERSION, Inventory, PlanAction, PlannerError,
    build_plan,
};

const OPOINT_MANIFEST: &str = include_str!("../../../examples/deployments/opoint.otya.toml");
const OWEB_MANIFEST: &str = include_str!("../../../examples/deployments/oweb.otya.toml");
const OPOINT_INVENTORY: &str =
    include_str!("../../../examples/deployments/opoint-inventory.example.json");

#[test]
fn opoint_customer_owned_manifest_is_valid_and_uses_customer_profile() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("Opoint manifest");
    assert_eq!(manifest.application.id, "opoint");
    assert_eq!(
        manifest.deployment.profile,
        otya_engine_deploy::DeploymentProfile::CustomerOwnedStandalone
    );
    assert_eq!(manifest.deployment.environment, Environment::Development);
    assert!(
        manifest
            .resources
            .iter()
            .any(|resource| { resource.kind == otya_engine_deploy::ResourceKind::D1Database })
    );
    assert!(manifest.secrets.iter().all(|secret| {
        secret.name.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
    }));
}

#[test]
fn oweb_contract_manifest_is_valid_but_does_not_claim_app_implementation() {
    let manifest = DeploymentManifest::from_toml(OWEB_MANIFEST).expect("OWeb manifest");
    assert_eq!(manifest.application.id, "oweb");
    assert!(
        manifest
            .resources
            .iter()
            .any(|resource| { resource.kind == otya_engine_deploy::ResourceKind::R2Bucket })
    );
}

#[test]
fn sample_inventory_matches_manifest_account_and_environment() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("Opoint manifest");
    let inventory: Inventory =
        serde_json::from_str(OPOINT_INVENTORY).expect("sample inventory JSON");

    assert_eq!(inventory.schema_version, INVENTORY_SCHEMA_VERSION);
    assert_eq!(inventory.environment, manifest.deployment.environment);

    let plan = build_plan(&manifest, &inventory).expect("non-destructive plan");
    assert!(plan.conflicts_resolved);
    assert!(!plan.apply_enabled);
    assert!(plan.approval_required);
    assert_eq!(plan.resources.len(), manifest.resources.len());
    assert!(
        plan.resources
            .iter()
            .all(|resource| resource.action == PlanAction::Create)
    );
}

#[test]
fn inventory_environment_must_match_target_manifest() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("Opoint manifest");
    let mut inventory: Inventory =
        serde_json::from_str(OPOINT_INVENTORY).expect("sample inventory JSON");
    inventory.environment = Environment::Production;

    assert_eq!(
        build_plan(&manifest, &inventory),
        Err(PlannerError::EnvironmentMismatch)
    );
}
