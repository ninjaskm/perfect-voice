use std::env;
use std::fs;
use std::path::Path;

// Single version source: the VERSION file (product version, e.g. 0.001).
// Cargo needs semver, so 0.001 maps to 0.0.1 (major . 0 . thousandths).
// This build script fails fast if Cargo.toml and VERSION disagree.
fn main() {
    println!("cargo:rerun-if-changed=VERSION");
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let version_path = Path::new(&manifest_dir).join("VERSION");
    let product = fs::read_to_string(&version_path)
        .expect("VERSION file must exist")
        .trim()
        .to_string();

    let (major, thousandths) = product
        .split_once('.')
        .unwrap_or_else(|| panic!("VERSION must look like 0.001, got {product:?}"));
    let major: u64 = major
        .parse()
        .unwrap_or_else(|_| panic!("VERSION major must be a number, got {product:?}"));
    if thousandths.len() != 3 {
        panic!("VERSION must have exactly 3 digits after the dot, got {product:?}");
    }
    let patch: u64 = thousandths
        .parse()
        .unwrap_or_else(|_| panic!("VERSION digits must be a number, got {product:?}"));

    let expected_cargo = format!("{major}.0.{patch}");
    let cargo_version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    if cargo_version != expected_cargo {
        panic!(
            "version mismatch: VERSION is {product} (Cargo should be {expected_cargo}) \
             but Cargo.toml says {cargo_version}"
        );
    }

    println!("cargo:rustc-env=PERFECT_VOICE_VERSION={product}");
}
