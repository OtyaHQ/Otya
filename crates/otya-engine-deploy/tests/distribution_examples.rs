use otya_engine_deploy::{
    DatabaseEngine, DistributionKind, DistributionManifest, DISTRIBUTION_SCHEMA_VERSION,
    HostTarget, ImplementationStatus,
};

const OPOINT: &str = include_str!("../../../examples/distributions/opoint.otya-distribution.toml");
const OWEB: &str = include_str!("../../../examples/distributions/oweb.otya-distribution.toml");

#[test]
fn opoint_distribution_descriptor_validates_and_marks_desktop_as_planned() {
    let manifest = DistributionManifest::from_toml(OPOINT).expect("Opoint distribution");
    assert_eq!(manifest.schema_version, DISTRIBUTION_SCHEMA_VERSION);
    assert_eq!(manifest.distribution.id, "opoint");
    assert_eq!(manifest.distribution.kind, DistributionKind::Application);
    assert!(manifest.databases.iter().any(|database| {
        database.engine == DatabaseEngine::Sqlite
            && database.status == ImplementationStatus::Implemented
    }));
    assert!(manifest.targets.iter().any(|target| {
        target.platform == HostTarget::Windows
            && target.status == ImplementationStatus::Planned
    }));
    assert!(manifest.components.iter().any(|component| {
        component.id == "desktop-client"
            && component.status == ImplementationStatus::Planned
    }));
    assert!(manifest.secrets.iter().all(|secret| secret.name != "value"));
}

#[test]
fn oweb_distribution_requires_compatible_opoint_api_and_no_direct_database() {
    let manifest = DistributionManifest::from_toml(OWEB).expect("OWeb distribution");
    assert_eq!(manifest.distribution.kind, DistributionKind::BrowserWorkspace);
    assert_eq!(manifest.dependencies.len(), 1);
    assert_eq!(manifest.dependencies[0].distribution_id, "opoint");
    assert_eq!(
        manifest.dependencies[0].api_version_requirement.as_deref(),
        Some(">=1.0.0, <2.0.0")
    );
    assert!(manifest.databases.is_empty());
}

#[test]
fn distribution_manifest_rejects_raw_secret_values_and_unknown_fields() {
    let invalid = OPOINT.replace(
        "purpose = \"Server-side signing secret; resolve from the customer's protected secret store.\"",
        "purpose = \"Server-side signing secret.\"\nvalue = \"must-never-be-here\"",
    );
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn distribution_manifest_rejects_invalid_semver_and_duplicate_targets() {
    let invalid_version = OWEB.replace(
        "version_requirement = \">=0.1.0, <0.2.0\"",
        "version_requirement = \"latest\"",
    );
    assert!(DistributionManifest::from_toml(&invalid_version).is_err());

    let duplicate_target = OWEB.replace(
        "[[components]]",
        "[[targets]]\nplatform = \"web_static\"\nstatus = \"prototype\"\n\n[[components]]",
    );
    let error = DistributionManifest::from_toml(&duplicate_target).expect_err("duplicate target");
    assert!(error.to_string().contains("host target is duplicated"));
}

#[test]
fn distribution_manifest_rejects_self_dependencies() {
    let invalid = OWEB.replace("distribution_id = \"opoint\"", "distribution_id = \"oweb\"");
    let error = DistributionManifest::from_toml(&invalid).expect_err("self dependency");
    assert!(error.to_string().contains("cannot depend on itself"));
}
