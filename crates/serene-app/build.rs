fn main() {
    println!("cargo:rerun-if-changed=../../design/logo/serene.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../design/logo/serene.ico");
    r.set("ProductName", "Serene").set("FileDescription", "Serene");
    if let Err(e) = r.compile() {
        println!("cargo:warning=The app icon wasn't added: {e}");
    }
}
