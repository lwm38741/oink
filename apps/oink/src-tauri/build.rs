fn main() {
    println!("cargo:rerun-if-env-changed=OINK_RELEASE_VERSION");
    println!("cargo:rerun-if-env-changed=OINK_RELEASE_BUILD");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "macos" && target_os != "windows" {
        return;
    }
    #[cfg(any(target_os = "macos", windows))]
    if target_os == "windows" {
        // Link the same Common Controls v6 manifest into every executable,
        // including libtest harnesses. Tauri's binary-only .res manifest leaves
        // library unit tests loading v5, which lacks TaskDialogIndirect and
        // fails before the harness runs on Windows 11 (0xc0000139).
        let manifest =
            std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        // Apply elevation to the shipped desktop executable only, never test harnesses.
        println!("cargo:rustc-link-arg-bin=oink=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
        // Avoid a second manifest resource; icons and other Tauri resources
        // remain generated normally. The product's dependency stays identical.
        tauri_build::try_build(
            tauri_build::Attributes::new()
                .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest()),
        )
        .expect("build Windows UI resources");
    } else {
        tauri_build::build();
    }
}
