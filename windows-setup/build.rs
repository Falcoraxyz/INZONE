//! The setup exe wears the same face as the app it installs, and carries the
//! app compressed so the download stays well under a quick update's limits.

use std::io::Write;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../Icon/ZONE-icon-pack/desktop/zone.ico");
    println!("cargo:rerun-if-changed=../target/release/inzone.exe");

    let app = std::fs::read("../target/release/inzone.exe").expect("build the browser release first");
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&app).expect("compress the browser");
    let packed = encoder.finish().expect("finish compression");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    std::fs::write(out_dir.join("inzone.exe.z"), packed).expect("write packed browser");
    println!("cargo:rustc-env=INZONE_APP_BYTES={}", app.len());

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
