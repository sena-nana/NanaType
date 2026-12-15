[简体中文](../plugins.md) · [English](plugins.md) · [日本語](../ja/plugins.md)

# Unified packages and Vue SFC script plugins

> **Purpose:** Build and review Vue 3 SFC templates and QuickJS-NG script plugins in unified `.ntpkg` packages, including their API, Skin Kit contract, limits, and security model.
>
> **On this page:** [Vue SFC API](#vue-sfc-api) · [Declared data](#declared-data) · [Security and lifecycle](#security-and-lifecycle) · [Verification](#verification)

A package's identity comes from `package.toml`, styling from `skin.toml` (Schema 4 DesignSystem + Skin Kit v1), and templates/scripts from `templates/*.vue`. `capabilities` can combine `skin`, `template`, `script`, `resources`, and `sounds` ([sound packs](../skins.md#sound-packs)).

- Built-in skins and user packages share the exact same format and strict validation rules.
- The current format is `format = 1`, `schema = 4`.
- Skin IDs only drive selection, indexing, and dependency resolution — never conditional rendering logic. Templates must declare standard **Skin Kit v1** components (`<NanaFrame>` .. `<NanaCanvas>`), and preflight checks strictly verify `template.used_components ⊆ skin.provided_components` (zero silent fallback).

## Vue SFC API

Pure declarative templates (`capabilities = ["template"]`) use only static literal macros (`defineMeta`, `defineParams`, `definePresets`, `defineParamGroups`) and run with zero Wasm overhead. Adding runtime script APIs (`reactive`, `computed`, `onEvent`, `onTick`, `defineCommand`, `useData`, `drawCanvas`, `exportBinding`) requires `capabilities = ["template", "script"]` and `[script]`:

```toml
[script]
reads = ["phrases"]          # this package's data; a dependency's data is "pkg:<package ID>/<data ID>"
memory_mb = 8                # optional linear memory cap (default 8 MiB, 2..=16 MiB)

[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "Author"
license = "MIT"
constraints = { type = "object", required = ["phrases"], max_depth = 3 }
```

Authors can write `<script setup lang="ts">` with `@nanatype/vue` (`packages/nanatype-vue/nanatype-vue.d.ts`). Export tooling strips TypeScript types with `oxc` (optional `ts-export` feature on `nanatype-theme`) so `.ntpkg` archives always contain human-readable pure JS `.vue`; the runtime loader rejects untranspiled `lang="ts"`.

- Events: `init`, `line_start`, `line_end`, `speaking`, `expression`, `portrait`, `shake`, `vts`, `chat_message`, `danmaku`, `superchat`, `gift`, `media_update`, `lyric_line`, `param_change`, `command`, and `tick` (`onTick` / timers clamped to `>= 1000 ms`, no `requestAnimationFrame`). Unsubscribed events are dropped by an `EventMask` before reaching the JS queue.
- Fine-grained reactive bindings: mutating top-level properties of `reactive(...)` or `exportBinding(...)` coalesces microtask dirty keys into a single `memory.read(ptr, len)` diff and updates per-field `state.<key>` NanaUI signals.
- `<NanaCanvas id="..." />` renders packed binary `f32`/`u32` draw buffers (`clear`, `rect`, `roundRect`, `circle`, `line`, `polyline`, `text`; up to 2048 commands / 256 KiB per canvas) read in one host memory read.

### Declared data & logging

`useData(id, query?)` queries declared `text`/`json`/`nthz` data from `[script].reads` synchronously by value through the single capability-free read-only host import `nanatype::host_data_query` (`info`, `whole`, `lines`, `pointer`, `slice`, `glyph`; up to 8 queries per dispatch, 64 KiB per result, 120 KiB per-dispatch budget). `console.*` / `nana.log(level, message)` logs redacted lines (max 16 lines/dispatch, 10 lines/s).

Installable examples live in `docs/examples/counter-plugin/` ([counter-plugin.ntpkg](../examples/counter-plugin.ntpkg)) and `docs/examples/phrase-plugin/` ([phrase-plugin.ntpkg](../examples/phrase-plugin.ntpkg)). Rebuild archives with `python scripts/assets/package-example-plugins.py`.

## Security and lifecycle

1. **Consent & Ed25519 seals**: Pure `["skin"]` / `["template"]` packages never trigger script consent. `["script"]` packages require explicit source review and activation consent bound to the BLAKE3 fingerprint of the package + dependency closure (and honor `package.integrity.json` Ed25519 seals).
2. **In-process QuickJS-NG Wasmtime sandbox**: The app precompiles `crates/plugins/runtime/quickjs-ng.wasm` to `.cwasm` (`zig cc`, all WASI OS stubs zero-authority, keeping only 1 read-only `nanatype::host_data_query` import). Scripts share one background scheduler thread + 2 ms sleeping Epoch watchdog (`0%` idle CPU), with `memory_reservation(0)` and an 8 MiB (2–16 MiB declared) linear memory cap per Store.
3. **Fault isolation (Circuit Breaker)**: Repeated fuel exhaustion, 2 ms Epoch deadline traps, or OOM automatically unload only the faulting package's Store while keeping the host and other plugins running; traps and timeouts immediately drop the faulted VM memory.

See [Plugin performance, budgets and isolation](../plugin-performance.md) for current budgets and release measurements.

## Verification

- `cargo test -p nanatype-plugins -- --nocapture`
- `cargo test -p nanatype-theme` and `cargo test -p nanatype-theme --features ts-export`
