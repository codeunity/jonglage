fn main() {
    println!("cargo:rerun-if-changed=windows/Jonglage.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        tauri_winres::WindowsResource::new()
            .set_icon("windows/Jonglage.ico")
            .set("FileDescription", "Jonglage")
            .set("ProductName", "Jonglage")
            .set("OriginalFilename", "jonglage.exe")
            .compile()
            .expect("embed Jonglage's Windows icon and name");
    }
}
