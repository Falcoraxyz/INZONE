//! The setup exe wears the same face as the app it installs.

fn main() {
    println!("cargo:rerun-if-changed=../Icon/ZONE-icon-pack/desktop/zone.ico");
    println!("cargo:rerun-if-changed=../target/release/inzone.exe");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../Icon/ZONE-icon-pack/desktop/zone.ico");
    res.set("ProductName", "INZONE");
    res.set("FileDescription", "INZONE Setup");
    res.set("CompanyName", "INZONE");
    res.set("LegalCopyright", "MIT licensed");
    if let Err(err) = res.compile() {
        println!("cargo:warning=setup icon not embedded: {err}");
    }
}
