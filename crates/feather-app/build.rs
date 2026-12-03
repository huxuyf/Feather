use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // 生成 VERSIONINFO 资源（exe 文件属性里显示的版本号），版本取自 CARGO_PKG_VERSION，
    // 与根 Cargo.toml 保持单一来源。字符串仅用 ASCII，避免 rc.exe/windres 代码页问题。
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let num = |i: usize| -> u32 {
        version
            .split('.')
            .nth(i)
            .and_then(|p| p.parse().ok())
            .unwrap_or(0)
    };
    let mut rc = String::new();
    let _ = writeln!(rc, "1 VERSIONINFO");
    let _ = writeln!(rc, "FILEVERSION {},{},{},0", num(0), num(1), num(2));
    let _ = writeln!(rc, "PRODUCTVERSION {},{},{},0", num(0), num(1), num(2));
    let _ = writeln!(rc, "FILEOS 0x40004"); // VOS_NT_WINDOWS32
    let _ = writeln!(rc, "FILETYPE 0x1"); // VFT_APP
    let _ = writeln!(rc, "BEGIN");
    let _ = writeln!(rc, "  BLOCK \"StringFileInfo\"");
    let _ = writeln!(rc, "  BEGIN");
    let _ = writeln!(rc, "    BLOCK \"040904b0\""); // 英语(美国) + Unicode
    let _ = writeln!(rc, "    BEGIN");
    let _ = writeln!(rc, "      VALUE \"CompanyName\", \"Feather contributors\"");
    let _ = writeln!(rc, "      VALUE \"FileDescription\", \"Feather lightweight text editor\"");
    let _ = writeln!(rc, "      VALUE \"FileVersion\", \"{version}\"");
    let _ = writeln!(rc, "      VALUE \"InternalName\", \"feather\"");
    let _ = writeln!(rc, "      VALUE \"LegalCopyright\", \"MIT OR Apache-2.0\"");
    let _ = writeln!(rc, "      VALUE \"OriginalFilename\", \"feather.exe\"");
    let _ = writeln!(rc, "      VALUE \"ProductName\", \"Feather\"");
    let _ = writeln!(rc, "      VALUE \"ProductVersion\", \"{version}\"");
    let _ = writeln!(rc, "    END");
    let _ = writeln!(rc, "  END");
    let _ = writeln!(rc, "  BLOCK \"VarFileInfo\"");
    let _ = writeln!(rc, "  BEGIN");
    let _ = writeln!(rc, "    VALUE \"Translation\", 0x409, 1200");
    let _ = writeln!(rc, "  END");
    let _ = writeln!(rc, "END");
    let version_rc = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("version.rc");
    std::fs::write(&version_rc, rc).expect("write version.rc");

    let resource = embed_resource::compile("assets/app.rc", embed_resource::NONE);
    let _ = resource.manifest_optional();
    let resource = embed_resource::compile(&version_rc, embed_resource::NONE);
    let _ = resource.manifest_optional();
}
