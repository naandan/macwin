//! Embeds the application icon and version information into macwin.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/macwin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/macwin.ico").set("ProductName", "MacWin").set("FileDescription", "MacWin");
        res.compile().expect("embed icon");
    }
}
