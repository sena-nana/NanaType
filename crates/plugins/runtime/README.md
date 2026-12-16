# Pinned QuickJS-NG Interpreter

`quickjs-ng.wasm` is a capability-free WebAssembly reactor build of [QuickJS-NG](https://github.com/quickjs-ng/quickjs) (sourced from `rquickjs-sys 0.15.0`) paired with the thin host ABI shim [`qjs_host.c`](qjs_host.c).

- **Wasm SHA-256**: `eefd055825f4c5ccfc1c15e36691f85b01d73828c21abd0f45277f307bed95bf`
- **Size**: `715648` bytes
- **Imports**: `1` (`nanatype::host_data_query(req_ptr, req_len, out_ptr, out_cap) -> i32`, pure read-only declared data lookup; all WASI OS-tail syscall wrappers remain 0-authority stubs in `qjs_host.c` with no filesystem, network, clock, or process authority)
- **Exports**: includes `qjs_set_clock(wall_ms, mono_ms)` and `qjs_clear_outputs()` to immediately release `g_diff_cstr`/`g_meta_cstr`/`g_err_cstr`/`g_canvas_val` after the host reads them
- **Baseline Linear Memory**: `18` Wasm pages (`1.125 MiB`)

QuickJS-NG is MIT licensed (`QUICKJS-LICENSE`). Preserve it when redistributing.

## Rebuilding `quickjs-ng.wasm`

Run [`scripts/build-quickjs-wasm.ps1`](../../../scripts/build-quickjs-wasm.ps1) (or invoke `zig cc` `0.17.1` with the pinned `rquickjs-sys 0.15.0` QuickJS-NG C sources in PowerShell 5.1):

```powershell
$zig = "C:\Users\Administrator\AppData\Local\Microsoft\WinGet\Packages\zig.zig_Microsoft.Winget.Source_8wekyb3d8bbwe\zig-x86_64-windows-0.17.1\zig.exe"
$qjs = "G:\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\rquickjs-sys-0.15.0\quickjs"
& $zig cc -target wasm32-wasi -Oz -mexec-model=reactor "-Wl,-z,stack-size=1048576" `
  -D_GNU_SOURCE -DEMSCRIPTEN=1 -DFE_DOWNWARD=0 -DFE_UPWARD=0 -DNDEBUG `
  -I $qjs `
  "$qjs\quickjs.c" "$qjs\libregexp.c" "$qjs\libunicode.c" "$qjs\dtoa.c" `
  "crates\plugins\runtime\qjs_host.c" `
  -o "crates\plugins\runtime\quickjs-ng.wasm"
```

After rebuilding, update `PINNED_QUICKJS_SHA256` in `crates/plugins/build.rs` and the metadata above.

`build.rs` verifies the SHA-256 at build time and precompiles `quickjs-ng.wasm` with Wasmtime (`consume_fuel`, `epoch_interruption`, `memory_reservation(0)`, `memory_guard_size(0)`) into `$OUT_DIR/quickjs-ng.cwasm`. At runtime, `nanatype-plugins` deserializes only those embedded bytes inside the host process—never package-supplied Wasm or writable disk caches.
