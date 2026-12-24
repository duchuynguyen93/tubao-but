//! Windows only: embed the icon (resource id 1, which GPUI windows load) and a version block into
//! `tubao-but.exe`. Runs on the host, so the target comes from a Cargo variable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon/icon.ico", "1");
        res.set("ProductName", "Tứ Bảo Bút");
        res.set("FileDescription", "Tứ Bảo Bút");
        res.set("OriginalFilename", "tubao-but.exe");
        res.set("LegalCopyright", "MIT OR Apache-2.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=cannot embed Windows resources: {e}");
        }
    }
}
