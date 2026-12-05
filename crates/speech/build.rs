fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if target == "macos" {
        println!("cargo:rerun-if-changed=native/macos.m");
        cc::Build::new()
            .file("native/macos.m")
            .flag("-fobjc-arc")
            .compile("nanatype_speech_native");
        for framework in ["Speech", "AVFoundation", "Foundation"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    } else if target == "windows" {
        println!("cargo:rerun-if-changed=native/windows.cpp");
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .flag_if_supported("/EHsc")
            .file("native/windows.cpp")
            .compile("nanatype_speech_native");
        for lib in ["ole32", "sapi", "uuid"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        copy_sherpa_dlls_to_deps();
    }
}

/// `sherpa-onnx-sys` copies its shared DLLs to `<profile>` and `<profile>/examples`,
/// but `cargo test` executes binaries inside `<profile>/deps`. Mirror those DLLs
/// into `deps` so unit and integration tests can load them without PATH changes.
fn copy_sherpa_dlls_to_deps() {
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let out_path = std::path::PathBuf::from(&out_dir);
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let Some(profile_dir) = out_path
        .ancestors()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(&profile))
        .or_else(|| out_path.ancestors().nth(3))
    else {
        return;
    };
    let deps_dir = profile_dir.join("deps");
    let _ = std::fs::create_dir_all(&deps_dir);

    for name in ["sherpa-onnx-c-api.dll", "onnxruntime.dll"] {
        let src = profile_dir.join(name);
        if !src.is_file() {
            continue;
        }
        let dst = deps_dir.join(name);
        let needs_copy = match (std::fs::metadata(&src), std::fs::metadata(&dst)) {
            (Ok(sm), Ok(dm)) => sm.len() != dm.len() || sm.modified().ok() > dm.modified().ok(),
            (Ok(_), Err(_)) => true,
            _ => false,
        };
        if needs_copy {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}
