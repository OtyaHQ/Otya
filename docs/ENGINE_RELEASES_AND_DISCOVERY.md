# Otya Engine releases and AI discovery

**Status:** release design. There is no general-purpose Engine installer or production Opoint offline package.

## Where the Engine lives

- Source code: https://github.com/OtyaHQ/Otya
- Binary distribution: https://github.com/OtyaHQ/Otya/releases
- Official discovery/download page: https://otya.site, served by OWeb
- Machine-readable descriptor: https://otya.site/.well-known/otya-engine.json

GitHub stores source, CI workflow results and versioned release files. It does not run the Engine. Otya does not need a permanent cloud server, daemon or hosted download API to distribute software.

OWeb is a discovery front door. It reads public GitHub Releases metadata and links to the exact browser_download_url returned for each asset. It must not guess asset names or construct arbitrary release download URLs.

## Public API for websites and AI agents

The public GitHub Releases REST API is the source of truth:

- List published releases, including prereleases: GET https://api.github.com/repos/OtyaHQ/Otya/releases
- Latest stable release: GET https://api.github.com/repos/OtyaHQ/Otya/releases/latest
- Release by tag: GET https://api.github.com/repos/OtyaHQ/Otya/releases/tags/{tag}

For each published release, use its tag_name, html_url, assets[].name and assets[].browser_download_url. Public release metadata and assets can be read without a customer account. The website and an AI agent must not guess asset names.

Official references:
- https://docs.github.com/en/rest/releases
- https://docs.github.com/en/rest/releases/assets

The OWeb descriptor publishes the repository, release-page URL, API endpoints, runtime ownership rule and MCP architecture link. This lets agents and software catalogues discover the source and current releases without a separate Otya-hosted binary API.

## Initial release pipeline scope

The first release workflow is intentionally narrow:

- Tag prefix: engine-cli-v
- Asset: the experimental otya operator CLI for Linux x86_64 GNU
- Release type: GitHub prerelease
- Package: tar archive containing the CLI, a release manifest and a clear installation/scope notice
- Integrity: SHA-256 checksum sidecar and checksum list
- Provenance: GitHub artifact attestation generated for the package using the official actions/attest workflow

This is not the general Otya Engine product installer. The initial binary is an operator CLI preview, not a complete daemon/runtime installer, Opoint server, Opoint Android APK, OWeb deployment, database provisioning tool or offline retail release. Linux x86_64 is the only packaged CLI target in this first workflow. Android/WASM portability checks are not release builds of those complete products.

The workflow runs only when an explicitly created engine-cli-vX.Y.Z tag is pushed. Do not create that tag until the PR is reviewed, the commit is on the intended release branch and the release operator has confirmed the version.

## Provenance is not the future package signature

GitHub artifact attestations bind an artifact digest to build provenance using a short-lived Sigstore certificate. Consumers can verify an attestation using the GitHub CLI:

    gh attestation verify otya-engine-cli-0.1.0-linux-x86_64.tar.gz --repo OtyaHQ/Otya

This is build provenance, not the same as the future otya.distribution/v1 Ed25519 package signature. The current distribution manifest validator checks signature metadata shape only; it does not cryptographically verify signatures or provide a trusted keyring.

Before calling an .otya product package signed or production-installable, implement a trusted keyring, rotation and revocation, cryptographic verification, package extraction safety, SBOM generation and verification, and an installer that fails closed. Do not invent signing keys or reuse example manifest signatures.

Official references:
- https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations
- https://github.com/actions/attest

## How a customer installs the Engine

The operator discovers a release through OWeb or GitHub, downloads the asset, verifies its checksum and provenance, and runs it on the computer or server they control. The Engine does not need to remain hosted by GitHub; GitHub only distributes the files.

The operator owns the host OS, runtime process, database, secrets, provider accounts, backups, domain, network and update decisions. A laptop or phone used to download or inspect the release is not the customer's Engine host. Otya's Cloudflare account is not required.

For local retail, the future Opoint distribution must provide the API/domain runtime and a validated durable local database. A CLI binary alone cannot make Opoint operate offline. The current local SQLite adapter only proves early Engine key/value storage behavior; it does not prove Opoint's financial schema, multi-device operation, recovery or offline synchronization.

## Release gates before broader support

1. Build and test the exact target binary on the release runner.
2. Publish checksums and GitHub provenance attestation.
3. Publish an honest release manifest describing target, dependencies and maturity.
4. Verify assets from a clean Linux host.
5. Add other CPU/OS targets only after native builds, tests and packaging pass.
6. Add the signed .otya distribution format and trusted keyring.
7. Add the real local service supervisor, installer, backup/restore and update/rollback flow.
8. Add Opoint's local API, financial schema, migrations and offline retail tests before listing an offline Opoint package.