# Otya Provisioner

Experimental Rust crate for Otya Engine deployment manifests and safe deployment planning.

## Current commands

~~~sh
cargo run -p otya-provisioner -- manifest check examples/deployments/opoint.otya.toml
cargo run -p otya-provisioner -- deploy plan --manifest examples/deployments/opoint.otya.toml
cargo test --workspace
~~~

The planner is offline and non-destructive. It does not yet authenticate to Cloudflare, create or modify resources, deploy Workers or inject secrets. Do not use it as a production deployment tool.

See Deployment Manifest v1 in the Otya architecture documentation.
