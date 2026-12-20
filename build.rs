//! Windows resources for the INZONE executable: the icon and the version
//! strings Explorer reads. Harmless everywhere else.

fn main() {
    println!("cargo:rerun-if-changed=Icon/ZONE-icon-pack/desktop/zone.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("Icon/ZONE-icon-pack/desktop/zone.ico");
    res.set("ProductName", "INZONE");
    res.set("FileDescription", "INZONE");
    res.set("CompanyName", "INZONE");
    res.set("LegalCopyright", "MIT licensed");
    if let Err(err) = res.compile() {
        // Never fail the build over a missing icon tool; the app draws fine
        // without the resource.
        println!("cargo:warning=window icon not embedded: {err}");
    }
}
