use std::env;

/// Compile-time updater trust configuration arrives through environment
/// variables read by `option_env!` in `src/updater.rs` (zenkai-core) and
/// `src/main.rs` (zenkai-ui). Without `rerun-if-env-changed`, cargo may
/// reuse cached artifacts compiled under a *previous* value of these
/// variables — which could silently anchor a "release" build to the
/// development fallback key even after the ceremony key is configured.
/// Declaring them here forces a rebuild whenever any of them changes.
fn main() {
    for var in [
        "ZENKAI_UPDATE_PUBLIC_KEY_B64",
        "ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64",
        "ZENKAI_UPDATE_ALLOW_DEV_KEY",
        "ZENKAI_BUILD_VERSION",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
        // Referencing the value keeps the variable visible to build-script
        // cache keys without printing secrets (these are public keys only,
        // but stay conservative anyway).
        let _ = env::var(var);
    }
    println!("cargo:rerun-if-changed=build.rs");
}
