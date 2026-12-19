//! Embeds the exe icon and version info on Windows, and rebuilds when the built-in ID changes.

fn main() {
    println!("cargo:rerun-if-env-changed=WARP_RPC_CLIENT_ID");
    println!("cargo:rerun-if-changed=icon/warp.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (major, minor, patch) = (next(), next(), next());
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let icon = std::path::Path::new(&manifest)
        .join("icon")
        .join("warp.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let rc = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 1
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "040904B0"
    {{
      VALUE "ProductName", "Warp Discord Presence"
      VALUE "FileDescription", "Warp Discord Presence"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "warp-rpc.exe"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x0409, 1200
  }}
}}
"#
    );
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let rc_path = std::path::Path::new(&out).join("warp.rc");
    std::fs::write(&rc_path, rc).expect("can't write the resource script");
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("can't embed the exe resources");
}
