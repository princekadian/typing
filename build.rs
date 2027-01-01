fn main() {
    println!("cargo:rerun-if-changed=assets/icons/keywright.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/keywright.ico");
        res.set("ProductName", "Keywright");
        res.set("FileDescription", "Keywright typing trainer");
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Windows resources were not embedded: {e}");
        }
    }
}
