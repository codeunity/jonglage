//! The official MediaPipe wheel contains a standalone C runtime. Only
//! the Windows x64 DLL is used. It has no Python or browser dependencies.
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Cursor, Read},
    path::PathBuf,
    process::Command,
};

const URL: &str = "https://files.pythonhosted.org/packages/fe/63/c9172142521fc334fa891be9ef6259a3790502041b395127d63755cb3f0b/mediapipe-0.10.32-py3-none-win_amd64.whl";
const SHA: &str = "438d98977a4e1b0f88070ad16537a328912f847ce9debf236da047b0b483cbfd";

fn verified(bytes: &[u8]) -> bool {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        == SHA
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("TARGET")? != "x86_64-pc-windows-msvc" {
        return Ok(());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let cache = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| out.clone())
        .join("Jonglage")
        .join("runtime");
    fs::create_dir_all(&cache)?;
    let wheel = cache.join("mediapipe-0.10.32-win_amd64.whl");
    let data = if let Some(data) = fs::read(&wheel).ok().filter(|data| verified(data)) {
        data
    } else {
        let response = Command::new("curl.exe")
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--retry",
                "2",
                "--max-time",
                "90",
                URL,
            ])
            .output()?;
        if !response.status.success() || !verified(&response.stdout) {
            return Err(format!("Could not fetch and verify MediaPipe from {URL}. Offline builds need {} with SHA-256 {SHA}. {}", wheel.display(), String::from_utf8_lossy(&response.stderr)).into());
        }
        fs::write(&wheel, &response.stdout)?;
        response.stdout
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(data))?;
    let mut dll = Vec::new();
    archive
        .by_name("mediapipe/tasks/c/libmediapipe.dll")?
        .read_to_end(&mut dll)?;
    let library = out.join("libmediapipe.dll");
    // Windows locks a loaded DLL until the owning process exits.
    if fs::read(&library).ok().as_ref() != Some(&dll) {
        fs::write(&library, dll)?;
    }
    println!("cargo:rustc-env=JONGLAGE_MEDIAPIPE={}", library.display());
    Ok(())
}
