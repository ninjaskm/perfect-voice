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
    stage_music_model(Path::new(&manifest_dir));
    embed_icon(Path::new(&manifest_dir));
}

/// Stages the personal music model for `include_bytes!` in the
/// pipeline. The model file is gitignored and never published
/// (trained on the author's own songs), so a public clone and CI
/// do not have it: stage an empty file instead, the pipeline then
/// falls back to the stock RNNoise model. On the author's PC the
/// real file is copied and embedded exactly as before.
fn stage_music_model(manifest_dir: &Path) {
    let source = manifest_dir
        .join("src")
        .join("shell")
        .join("pipeline")
        .join("weights-music.rnn");
    println!("cargo:rerun-if-changed={}", source.display());
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    let staged = Path::new(&out_dir).join("weights-music.rnn");
    if source.exists() {
        fs::copy(&source, &staged).expect("copy personal music model to OUT_DIR");
    } else {
        fs::write(&staged, []).expect("write empty music model placeholder to OUT_DIR");
        println!(
            "cargo:warning=personal music model not found; \
             building with the stock RNNoise model"
        );
    }
}

/// Embeds assets/perfect-voice.ico into the Windows executable.
/// The icon is cosmetic: if the resource compiler is unavailable
/// the build continues and the window/tray icon still shows.
#[cfg(windows)]
fn embed_icon(manifest_dir: &Path) {
    let icon = manifest_dir.join("assets").join("perfect-voice.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(&icon.to_string_lossy());
    if let Err(err) = resource.compile() {
        println!("cargo:warning=could not embed the app icon: {err}");
    }
}

#[cfg(not(windows))]
fn embed_icon(_manifest_dir: &Path) {}
