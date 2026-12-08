//! Windows resources and link fixups for NanaType.
//!
//! `TaskDialogIndirect` is pulled in by the tray stack, so the Common Controls 6
//! manifest matters here. When no Windows resource compiler is installed, a
//! development build only warns; release CI sets `NANATYPE_REQUIRE_RESOURCES=1`
//! to make it an error.

const BIN_NAME: &str = "nanatype";
const ICON_PATH: &str = "assets/nanatype.ico";
const PRODUCT_NAME: &str = "NanaType";

fn main() {
    let build = build_id();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // cargo run has no .app bundle. TCC still requires the usage strings
        // in the executable's Info.plist when requesting microphone/speech access.
        println!("cargo:rerun-if-changed=../packaging/Info.extra.plist");
        let plist = include_str!("../packaging/Info.extra.plist").replace(
            "<dict>",
            "<dict><key>CFBundleIdentifier</key><string>dev.sena-nana.nanatype</string><key>CFBundleName</key><string>NanaType</string>",
        );
        let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
            .join("speech-info.plist");
        std::fs::write(&path, plist).expect("write development Info.plist");
        println!(
            "cargo:rustc-link-arg-bin={BIN_NAME}=-Wl,-sectcreate,__TEXT,__info_plist,{}",
            path.display()
        );
    }
    if !targets_windows() {
        return;
    }
    if targets_msvc() {
        // Prebuilt libvpx omits vpxmd.pdb; Rust debug information is retained.
        println!("cargo:rustc-link-arg=/IGNORE:4099");

        if std::env::var("CARGO_CFG_TARGET_FEATURE")
            .unwrap_or_default()
            .split(',')
            .any(|feature| feature == "crt-static")
        {
            // Bind libvpx's DLL-imported CRT functions to Rust's static CRT.
            println!("cargo:rustc-link-arg=/NODEFAULTLIB:MSVCRT");
            for symbol in ["_beginthreadex", "fopen", "round"] {
                println!("cargo:rustc-link-arg=/INCLUDE:{symbol}");
            }
            // These are LINK's expected local-import fixups for that archive.
            println!("cargo:rustc-link-arg=/IGNORE:4217,4286");
        }

        common_controls(&format!("cargo:rustc-link-arg-bin={BIN_NAME}="));
        main_stack(&format!("cargo:rustc-link-arg-bin={BIN_NAME}="));
        // Standalone snapshot/performance tools link the same tray stack.
        common_controls("cargo:rustc-link-arg-examples=");
        main_stack("cargo:rustc-link-arg-examples=");
    }
    windows_resources(&build);
}

fn build_id() -> String {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON_PATH}");
    println!("cargo:rerun-if-env-changed=NANATYPE_REQUIRE_RESOURCES");
    println!("cargo:rerun-if-env-changed=NANATYPE_BUILD_ID");
    let build = std::env::var("NANATYPE_BUILD_ID").unwrap_or_else(|_| "dev".into());
    println!("cargo:rustc-env=NANATYPE_BUILD_ID={build}");
    build
}

fn targets_windows() -> bool {
    std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
}

fn targets_msvc() -> bool {
    std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
}

/// The Common Controls 6 activation context for the targets `link_arg`
/// names (`cargo:rustc-link-arg-bin=NAME=`, `cargo:rustc-link-arg-examples=`).
fn common_controls(link_arg: &str) {
    println!("{link_arg}/MANIFEST:EMBED");
    println!(
        "{link_arg}/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
    println!("{link_arg}/MANIFESTUAC:level='asInvoker' uiAccess='false'");
}

/// An 8 MiB main-thread stack for the targets `link_arg` names. Windows'
/// default is 1 MiB, and the UI runs on the main thread inside window
/// callbacks. NanaUI's layout recursion moves to a fresh segment when the
/// stack runs low, but the rest does not: unoptimized, the skins page needs
/// more than 512 KiB of it. Only the reservation grows; pages are committed
/// as they are touched.
fn main_stack(link_arg: &str) {
    println!("{link_arg}/STACK:8388608");
}

/// The development copy of the shader compiler, then the icon and version
/// resources (when building on Windows, which has the resource compiler).
fn windows_resources(build: &str) {
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    copy_dxc_for_dev(&out_dir);
    #[cfg(windows)]
    embed_resources(&out_dir, build);
    #[cfg(not(windows))]
    let _ = build;
}

/// Icon and version information.
#[cfg(windows)]
fn embed_resources(out_dir: &std::path::Path, build: &str) {
    let manifest_dir =
        std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = manifest_dir.join(ICON_PATH);
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts: Vec<u16> = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    parts.resize(4, 0);
    let numeric = parts
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "sena-nana"
      VALUE "FileDescription", "{PRODUCT_NAME}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{BIN_NAME}"
      VALUE "OriginalFilename", "{BIN_NAME}.exe"
      VALUE "ProductName", "{PRODUCT_NAME}"
      VALUE "ProductVersion", "{version} ({build})"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "/"),
    );
    let rc_path = out_dir.join(format!("{BIN_NAME}.rc"));
    std::fs::write(&rc_path, rc).expect("write rc");
    let required = std::env::var("NANATYPE_REQUIRE_RESOURCES").as_deref() == Ok("1");
    match embed_resource::compile(&rc_path, embed_resource::NONE).manifest_optional() {
        Ok(()) => {}
        Err(error) if required => panic!("icon/version resources: {error}"),
        Err(error) => println!(
            "cargo:warning=icon and version info not embedded ({error}); install the Windows SDK"
        ),
    }
}

/// NanaUI compiles its DX12 shaders with `dxcompiler.dll` when it sits next
/// to the executable (about twice as fast as the FXC fallback). For local
/// builds, copy it from the Windows SDK into the profile directory; packaged
/// builds ship it through their `nana-package.toml`.
fn copy_dxc_for_dev(out_dir: &std::path::Path) {
    let Some(profile_dir) = out_dir.ancestors().nth(3) else {
        return;
    };
    let target = profile_dir.join("dxcompiler.dll");
    if target.exists() {
        return;
    }
    let kits = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let Ok(entries) = std::fs::read_dir(kits) else {
        return;
    };
    let mut versions: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
    versions.sort();
    if let Some(dll) = versions
        .iter()
        .rev()
        .map(|v| v.join("x64").join("dxcompiler.dll"))
        .find(|p| p.is_file())
    {
        let _ = std::fs::copy(dll, target);
    }
}
