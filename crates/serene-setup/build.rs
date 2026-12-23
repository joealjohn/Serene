//! Puts Serene.exe inside the installer. Build Serene first, in release.
use std::path::PathBuf;

fn main() {
    let app = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../target/release/Serene.exe");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.bin");
    println!("cargo:rerun-if-changed={}", app.display());
    println!("cargo:rerun-if-changed=../../design/logo/serene.ico");
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    match std::fs::read(&app) {
        Ok(b) if release => std::fs::write(out, b).unwrap(),
        // Enough for tests, which bring their own.
        _ => {
            if release {
                println!("cargo:warning=Serene.exe isn't built yet, so this installer is empty");
            }
            std::fs::write(out, b"").unwrap()
        }
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../design/logo/serene.ico");
    r.set("ProductName", "Serene").set("FileDescription", "Serene Setup");
    // It installs for one person, so it never needs an administrator.
    r.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo></assembly>"#,
    );
    if let Err(e) = r.compile() {
        println!("cargo:warning=The icon wasn't added: {e}");
    }
}
