//! Gives the Windows program its icon, its name in the task manager, and paths longer than 260 letters.

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "RCode")
        .set("FileDescription", "RCode")
        .set("CompanyName", "RCode contributors")
        .set("OriginalFilename", "rcode.exe")
        .set("LegalCopyright", "RCode contributors, MIT licence")
        .set_manifest(MANIFEST)
        .compile()
        .expect("the resources of the Windows program could not be compiled");
}
