use otya_provisioner::{
    build_plan, DeploymentManifest, Environment, Inventory, ObservedResource, PlanAction,
    ResourceKind,
};

const OPOINT_MANIFEST: &str = include_str!("../../../examples/deployments/opoint.otya.toml");

#[test]
fn empty_inventory_plans_only_declared_resources_for_creation() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
    let plan = build_plan(&manifest, &Inventory::default());

    assert!(plan.safe_to_apply);
    assert_eq!(plan.resources.len(), manifest.resources.len());
    assert!(plan
        .resources
        .iter()
        .all(|item| item.action == PlanAction::Create));
    assert!(plan.approval_required);
}

#[test]
fn matching_resources_are_kept_and_adopted_by_provider_id() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
    let first = &manifest.resources[0];
    let inventory = Inventory {
        resources: vec![ObservedResource {
            kind: first.kind.clone(),
            name: first.name.clone(),
            external_id: Some("existing-worker-id".to_owned()),
        }],
    };

    let plan = build_plan(&manifest, &inventory);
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
    let inventory = Inventory {
        resources: vec![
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
        ],
    };

    let plan = build_plan(&manifest, &inventory);
    assert_eq!(plan.resources[0].action, PlanAction::Conflict);
    assert!(!plan.safe_to_apply);
}

#[test]
fn non_production_plans_do_not_require_production_approval() {
    let mut manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
    manifest.deployment.environment = Environment::Development;

    let plan = build_plan(&manifest, &Inventory::default());
    assert!(!plan.approval_required);
}

#[test]
fn provider_resource_names_are_preserved_exactly() {
    let manifest = DeploymentManifest::from_toml(OPOINT_MANIFEST).expect("manifest");
    assert!(manifest
        .resources
        .iter()
        .any(|r| { r.kind == ResourceKind::D1Database && r.name == "opoint-primary" }));
}
