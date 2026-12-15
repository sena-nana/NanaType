//! Compile only the pinned application QuickJS-NG interpreter, never user-provided modules.
use sha2::{Digest, Sha256};

const PINNED_QUICKJS_SHA256: &str =
    "abe366a9860f0d1a864039d4647b5daf7e4d581f9cc0d4f1381033840183e0c8";

fn main() {
    println!("cargo:rerun-if-changed=runtime/quickjs-ng.wasm");
    let wasm = std::fs::read("runtime/quickjs-ng.wasm").expect("pinned QuickJS-NG interpreter");
    assert_eq!(
        format!("{:x}", Sha256::digest(&wasm)),
        PINNED_QUICKJS_SHA256,
        "QuickJS-NG interpreter differs from the reviewed artifact"
    );

    let mut config = wasmtime::Config::new();
    config
        .consume_fuel(true)
        .epoch_interruption(true)
        .memory_reservation(0)
        .memory_reservation_for_growth(0)
        .memory_guard_size(0);
    config
        .target(&std::env::var("TARGET").unwrap())
        .expect("supported plugin target");

    let engine = wasmtime::Engine::new(&config).expect("interpreter compiler");
    // Windows build-script main threads have a small default stack. Large
    // interpreter functions need a larger compilation stack in release too.
    let compiled = std::thread::Builder::new()
        .name("compile-pinned-quickjs".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || engine.precompile_module(&wasm))
        .expect("start interpreter compiler")
        .join()
        .expect("interpreter compiler thread")
        .expect("compile pinned QuickJS-NG interpreter");

    let output =
        std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("quickjs-ng.cwasm");
    std::fs::write(output, compiled).expect("write application-owned interpreter artifact");
}
