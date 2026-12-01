use otya_engine_deploy::{DistributionKind, DistributionManifest, TargetStatus};

const OPOINT: &str = include_str!("../../../examples/distributions/opoint.otya.dist.toml");

#[test]
fn opoint_is_one_platform_with_android_and_oweb_clients() {
    let manifest = DistributionManifest::from_toml(OPOINT).expect("Opoint distribution");
    assert_eq!(manifest.distribution.id, "opoint");
    assert_eq!(manifest.distribution.kind, DistributionKind::Application);
    assert!(manifest.distribution.dependencies.is_empty());
    assert_eq!(manifest.distribution.databases.len(), 3);
    let components = &manifest.distribution.components;
    for id in [
        "opoint-android-client",
        "oweb-opoint-web-client",
    ] {
        assert!(
            components.iter().any(|component| component.id == id),
            "missing {id}"
        );
    }
    assert!(
        manifest
            .distribution
            .targets
            .iter()
            .any(|target| target.host == "linux" && target.status == TargetStatus::Planned)
    );
    assert!(
        manifest
            .distribution
            .targets
            .iter()
            .any(|target| target.host == "web" && target.status == TargetStatus::Experimental)
    );
    assert!(
        components.iter().all(|component| ![
            "oweb-otya-public-site",
            "oweb-operator-console",
            "oweb-developer-portal"
        ].contains(&component.id.as_str())),
        "Otya public and owner-only portal features must not be bundled into customer Opoint installs"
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
