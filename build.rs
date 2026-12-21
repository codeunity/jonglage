fn main() {
    println!("cargo:rerun-if-changed=windows/Jonglage.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The hybrid graphics driver reads these exports before the first
        // window or OpenGL context exists. Limit them to the desktop binary.
        if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some()
            && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        {
            for name in [
                "NvOptimusEnablement",
                "AmdPowerXpressRequestHighPerformance",
            ] {
                println!("cargo:rustc-link-arg-bin=jonglage=/EXPORT:{name},DATA");
            }
        }
        tauri_winres::WindowsResource::new()
            .set_icon("windows/Jonglage.ico")
            .set("FileDescription", "Jonglage")
            .set("ProductName", "Jonglage")
            .set("OriginalFilename", "jonglage.exe")
            .compile()
            .expect("embed Jonglage's Windows icon and name");
    }
}
