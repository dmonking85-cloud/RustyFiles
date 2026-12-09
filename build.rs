use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-env-changed=SKIP_THUNK");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_os == "windows" && target_env == "msvc" {
        if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") {
            let manifest_path = PathBuf::from(manifest_dir).join("app.manifest");
            if manifest_path.exists() {
                println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
                println!(
                    "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
                    manifest_path.display()
                );
            }
        }

        // Apply VC-LTL5 + YY-Thunks (configured with `win7` feature, covering Win7/8/8.1)
        // Set SKIP_THUNK=1 if doing a syntax-only check without thunking tools installed.
        if cfg!(target_os = "windows") && env::var_os("SKIP_THUNK").is_none() {
            thunk::thunk();
        }
    }
}
