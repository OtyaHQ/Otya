use otya_engine_deploy::{DistributionKind, DistributionManifest, TargetStatus};

const OPOINT: &str = include_str!("../../../examples/distributions/opoint.otya.dist.toml");
const OWEB: &str = include_str!("../../../examples/distributions/oweb.otya.dist.toml");

#[test]
fn opoint_distribution_declares_customer_owned_database_options() {
    let manifest = DistributionManifest::from_toml(OPOINT).expect("Opoint distribution");
    assert_eq!(manifest.distribution.id, "opoint");
    assert_eq!(manifest.distribution.kind, DistributionKind::Application);
    assert_eq!(manifest.distribution.databases.len(), 2);
    assert!(
        manifest
            .distribution
            .databases
            .iter()
            .all(|item| item.purpose == otya_engine_deploy::DatabasePurpose::Primary)
    );
    assert!(
        manifest
            .distribution
            .targets
            .iter()
            .any(|target| target.status == TargetStatus::Experimental)
    );
    assert!(
        manifest
            .distribution
            .secrets
            .iter()
            .all(|secret| secret.name != "secret-value")
    );
}

#[test]
fn oweb_is_a_companion_distribution_that_depends_on_opoint_api() {
    let manifest = DistributionManifest::from_toml(OWEB).expect("OWeb distribution");
    assert_eq!(
        manifest.distribution.kind,
        DistributionKind::CompanionWebsite
    );
    assert!(manifest.distribution.databases.is_empty());
    assert_eq!(manifest.distribution.dependencies.len(), 1);
    assert_eq!(
        manifest.distribution.dependencies[0].distribution_id,
        "opoint"
    );
    assert_eq!(manifest.distribution.dependencies[0].api, ">=0.1.0, <0.2.0");
    assert!(!manifest.distribution.dependencies[0].required);
}

#[test]
fn unknown_fields_are_rejected() {
    let invalid = OPOINT.replace(
        "kind = \"application\"",
        "kind = \"application\"\nunexpected = true",
    );
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn secret_values_cannot_be_added_to_manifest() {
    let invalid = OPOINT.replace(
        "scope = \"database\"",
        "scope = \"database\"\nvalue = \"do-not-accept-secret-material\"",
    );
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn invalid_digest_is_rejected() {
    let invalid = OPOINT.replace("sha256:", "md5:");
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn invalid_engine_api_range_is_rejected() {
    let invalid = OPOINT.replace(">=0.1.0, <0.2.0", "not-a-version-range");
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn duplicated_component_ids_are_rejected() {
    let invalid = OPOINT.replace("id = \"opoint-business-modules\"", "id = \"opoint-api\"");
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn invalid_product_dependency_range_is_rejected() {
    let invalid = OWEB.replace("api = \">=0.1.0, <0.2.0\"", "api = \"all-versions\"");
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}

#[test]
fn self_dependency_is_rejected() {
    let invalid = OWEB.replace("distribution_id = \"opoint\"", "distribution_id = \"oweb\"");
    assert!(DistributionManifest::from_toml(&invalid).is_err());
}
