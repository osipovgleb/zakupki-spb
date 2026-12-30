fn main() {
    println!("cargo:rerun-if-changed=src/microphone.m");
    cc::Build::new()
        .file("src/microphone.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("microphone");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=CoreMedia");
    println!("cargo:rustc-link-lib=framework=Foundation");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["agent_bridge"])),
    )
    .unwrap()
}
