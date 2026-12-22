---
name: nanatype-plugin-authoring
description: Create, repair, review, or package NanaType creator plugins and declarative Vue SFC templates for format 1 / schema 4 packages, including Skin Kit v1 UI, QuickJS-NG event scripts, declared data queries, and .ntpkg verification.
---

# NanaType Plugin Authoring

Use this workflow when a task asks for a NanaType `.ntpkg`, plugin, template package, custom scene overlay, creator example, or review of one.

## Read Before Writing

Read the current sources rather than relying on old snippets:

1. `docs/plugins.md` for the creator-facing contract.
2. `crates/pkg/src/package.rs`, `data.rs`, and `project.rs` for manifest, data, and export rules.
3. `crates/template/src/vue_sfc/template.rs` and `script.rs` for the accepted Vue subset and script policy.
4. `crates/template/src/skin_kit.rs` for the exact 12 Skin Kit names.
5. `crates/plugins/runtime/__nanatype_prelude.js` and `crates/plugins/src/protocol.rs` for runtime behavior and limits.
6. `packages/nanatype-vue/nanatype-vue.d.ts` for TypeScript authoring.
7. `crates/template/templates/*.vue`, `docs/examples/counter-plugin/`, and `docs/examples/phrase-plugin/` for working examples.

## Choose the Package Shape

Set `capabilities` from actual content, never aspiration:

- `["template"]`: pure declarative Vue SFC; only static literal macros; no Wasm and no script consent.
- `["template", "script"]`: runtime `<script setup>` plus the template that displays or controls it.
- `["resources"]`: required when extra non-manifest assets or data files exist.
- `["skin"]`: package also supplies `skin.ntcss`, plus an optional functional `skin.toml`; can bundle templates and resources.
- `["sounds"]`: package also supplies `sounds.toml`.

Every package uses `format = 1`, `schema = 4`, a valid lowercase package ID, an exact numeric `x.y.z` version, and an exact-version dependency table when needed. Unknown `package.toml` keys fail import.

## Build the Package

Use this layout:

```text
<package>/
  package.toml
  templates/<template-id>.vue
  data/<name>.<ext>          # only when declared under [data.<id>]
  preview.png / images/...   # only when referenced
```

The template ID is the file stem under `templates/`. For an external replacement of a built-in template, name the file after the target ID, for example `templates/nanatype.now_playing.vue`.

### Manifest and Data

- `id` and version must be exact; dependencies use `"package.id" = "x.y.z"`.
- `[script]` is optional for a script package. Its `reads` list contains unique local data IDs or `pkg:<dependency>/<data-id>` references, at most 32. `memory_mb` is optional and must be 2 through 16.
- `[data.<id>]` supports `text`, `json`, and `nthz`, all with `format_version = 1`, plus non-empty `source` and `license`.
- JSON `constraints` support `type`, `required`, `max_depth`, `max_items`, `max_string`, and `number_range`. They are constraints on import, not a runtime query language.
- Put package-relative paths in `path`; cross-package resources use `pkg:<package-id>/<path>`.

### Vue SFC

Use at most one `<template>`, one `<script setup>`, and one `<style scoped>`. Runtime input must be UTF-8 JavaScript, max 512 KiB per file.

Static compile-time macros are `defineMeta`, `defineParams`, `definePresets`, and `defineParamGroups`. Their arguments must be literal JSON-like values, and the calls must be top-level statements. Any other statement makes the SFC a runtime script.

Template restrictions:

- Skin Kit components: `NanaFrame`, `NanaPanel`, `NanaCard`, `NanaBadge`, `NanaProgress`, `NanaDivider`, `NanaAvatar`, `NanaHeader`, `NanaListItem`, `NanaAlert`, `NanaStat`, `NanaCanvas` (plus built-in declarative host primitives `DisplayTrack`, `RichTextReveal`, `LogFeed`).
- Primitives: `Row`, `Col`/`Column`, `Box`, `Marquee`, `Spacer`, `Text`, `RichText`, `Image`.
- Directives: `v-if`, `v-else-if`, `v-else`, `v-for`, `:prop`, `v-bind:prop`, and `@click` on a `Nana*` component.
- Interpolations accept binding paths and an optional formatter, not JavaScript expressions: `{{ state.count | int }}`. Supported formatters are `int`, `percent`, `mm:ss`, `upper`, and `lower`.
- Conditions support `!`, `&&`, `||`, parentheses, `==`, and `!=` with binding paths and literals.
- This runtime does not support specialized `DialogueFrame` / `LogFrame` parts, `Decor`, `Shader`, `Component`, or primitive aliases `Overlay`, `Progress`, `Badge`, or `Divider`.
- `<style scoped>` accepts single-class selectors and constrained layout properties. Do not hardcode backgrounds, borders, shadows, or arbitrary colors; use `var(--accent)`, `var(--text)`, `var(--text-muted)`, `var(--text-on-accent)`, or `var(--sc-tier-1)` through `var(--sc-tier-6)` where a color token is accepted.

Template host bindings such as `chat.*`, `media.*`, `lyrics.*`, `dialogue.*`, `history.*`, `partner.*`, `clock.*`, `stream.*`, `param.*`, `overlay.*`, `state.*`, and `plugin.<package-id>.*` belong in `<template>`. They are not JavaScript variables inside `<script setup>`. Read script data through `onEvent` payloads, `useData`, and script state instead.

### Runtime Script

Use `capabilities = ["template", "script"]`. Available APIs:

- `reactive(initial)`, `computed(getter)`, `exportBinding(key, value)` for `state.<key>`.
- `onEvent(type, handler)` or `onEvent(handler)` for wildcard events. Subscribe at top level before dispatch; unsubscribed event bits never enter the sandbox.
- `onTick(handler, intervalMs?)` and `setTimeout` / `setInterval`; delays are clamped to at least 1000 ms, at most 16 global timers are active, and `requestAnimationFrame` does not exist.
- `defineCommand(id, handler, label?)`; the handler receives a `{ type: "command", id, payload? }` event. Local commands appear on the plugin's package page and can be wired with `@click="id"`.
- `useData(id, query?)` for synchronous read-only queries over `[script].reads`.
- `drawCanvas(...)` for `<NanaCanvas id="...">`; pack at most 2048 draw commands and 256 KiB per update.

State bindings may be booleans, finite numbers, strings, or lists of flat objects containing only scalar values. Per update: at most 64 keys and 32 KiB total; strings max 2048 bytes; lists max 64 items with at most 16 fields each.

Do not invent persistence, networking, file access, clocks, UUIDs, modules, `nana.data`, or arbitrary host objects. Use valid declared data and host snapshots.

### TypeScript Authoring

Point the editor at `packages/nanatype-vue/nanatype-vue.d.ts` for type-checking and ambient API completion. Shipped `.ntpkg` archives must contain pure JavaScript `<script setup>`; the runtime rejects `lang="ts"` and does not support arbitrary module imports.

## Verify

1. Validate a package directory or `.ntpkg`:

   ```powershell
   cargo run -p nanatype-skin --example check_package -- <package-dir-or-file.ntpkg>
   ```

2. For repository example sources changed under `docs/examples/*-plugin/`, rebuild archives:

   ```powershell
   python scripts/assets/package-example-plugins.py
   ```

3. Run focused gates when runtime or theme code was touched:

   ```powershell
   cargo test -p nanatype-template -p nanatype-skin
   cargo test -p nanatype-plugins
   ```

4. Inspect the final archive: `package.toml` at the root (or under one wrapper folder), no `lang="ts"`, no stale `main.lua`, no undeclared files that violate capabilities, and no secrets.

## Review Checklist

- Template ID matches the file stem and any requested overlay selection.
- Static-only SFCs use `["template"]`; any runtime statement uses `["template", "script"]`.
- Every `useData` reference appears in `[script].reads`; every read exists in `[data]` or a declared dependency.
- Event subscriptions are top-level and use real event names; timers respect the 1 Hz clamp.
- `drawCanvas` ID has a matching `<NanaCanvas id="...">`; state keys referenced by the template are exported or declared reactive fields.
- Style uses only supported scoped classes and DesignSystem tokens.
- `docs/plugins.md`, `docs/en/plugins.md`, and `docs/ja/plugins.md` stay aligned when the creator contract changes.
