//! Embeds icon, version information and manifest into macwin.exe.

/// Runs without admin rights; Windows 10 and 11; sharp on every screen.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="naandan.MacWin" version="@VERSION@.0"/>
  <description>MacWin</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/macwin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // File and product version come from Cargo.toml.
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/macwin.ico")
            .set("ProductName", "MacWin")
            .set("FileDescription", "MacWin")
            .set("CompanyName", "naandan")
            .set("LegalCopyright", "Copyright (c) 2026 naandan. MIT License.")
            .set("Comments", "https://github.com/naandan/macwin")
            .set("InternalName", "macwin")
            .set("OriginalFilename", "macwin.exe")
            .set_manifest(&MANIFEST.replace("@VERSION@", &std::env::var("CARGO_PKG_VERSION").unwrap()));
        res.compile().expect("embed resources");
    }
}
