// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    #[cfg(feature = "demo")]
    tauri_build::build();

    // Without the gallery's application manifest, Tauri's TaskDialogIndirect
    // import still requires ComCtl32 v6 in the standalone unit test executable.
    // Link arguments stay local to this package, leaving the host app in charge
    // of its own Tauri configuration, resources and manifest.
    #[cfg(not(feature = "demo"))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
