param(
    [string]$Zig = "C:\Users\Administrator\AppData\Local\Microsoft\WinGet\Packages\zig.zig_Microsoft.Winget.Source_8wekyb3d8bbwe\zig-x86_64-windows-0.17.1\zig.exe",
    [string]$QuickJsDir = "G:\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\rquickjs-sys-0.15.0\quickjs"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$RuntimeDir = Join-Path $RepoRoot "crates\plugins\runtime"
$HostC = Join-Path $RuntimeDir "qjs_host.c"
$OutWasm = Join-Path $RuntimeDir "quickjs-ng.wasm"

if (-not (Test-Path -LiteralPath $Zig)) {
    throw "zig compiler not found at $Zig"
}
if (-not (Test-Path -LiteralPath $QuickJsDir)) {
    throw "QuickJS-NG C source directory not found at $QuickJsDir"
}

$args = @(
    "cc",
    "-target", "wasm32-wasi",
    "-Oz",
    "-mexec-model=reactor",
    "-Wl,-z,stack-size=1048576",
    "-D_GNU_SOURCE",
    "-DEMSCRIPTEN=1",
    "-DFE_DOWNWARD=0",
    "-DFE_UPWARD=0",
    "-DNDEBUG",
    "-I", $QuickJsDir,
    (Join-Path $QuickJsDir "quickjs.c"),
    (Join-Path $QuickJsDir "libregexp.c"),
    (Join-Path $QuickJsDir "libunicode.c"),
    (Join-Path $QuickJsDir "dtoa.c"),
    $HostC,
    "-o", $OutWasm
)

& $Zig @args
if ($LASTEXITCODE -ne 0) {
    throw "zig cc failed with exit code $LASTEXITCODE"
}

$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $OutWasm).Hash.ToLowerInvariant()
$size = (Get-Item -LiteralPath $OutWasm).Length
Write-Host "Built $OutWasm ($size bytes, sha256=$hash)"
