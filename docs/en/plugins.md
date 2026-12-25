[简体中文](../plugins.md) · [English](plugins.md) · [日本語](../ja/plugins.md)

# Plugin, Template and Package Authoring Guide

This guide is for skin authors, template authors, and scripted plugin authors. It targets the current NanaType 1.0 model: **unified `.ntpkg` packages, Schema 4 / Skin Kit v1, and the in-process QuickJS-NG runtime**. It covers how to build an importable, previewable package and where the host boundary ends.

The public API types are declared in [`@nanatype/vue`](../../packages/nanatype-vue/nanatype-vue.d.ts). AI assistants can use the repository [plugin authoring skill](../../.agents/skills/nanatype-plugin-authoring/SKILL.md) for a repeatable workflow.

## 1. Choose the package shape

A package can provide one capability or a valid combination. Every item in `capabilities` must match real package contents:

| `capabilities` | Purpose | Contents |
| --- | --- | --- |
| `["template"]` | Pure declarative scene template | `templates/*.vue`; only static macros, so zero Wasm |
| `["template", "script"]` | Template with runtime interaction | `templates/*.vue`, with at least one runtime `<script setup>` |
| `["resources"]` | Extra images, fonts, or data | At least one non-manifest resource; data also needs `[data.<id>]` |
| `["skin"]` (add `template` or `script` when bundling templates) | Skin package, optionally with its own templates | `skin.ntcss`, optional functional `skin.toml`, and styling assets |
| `["sounds"]` | Sound pack | `sounds.toml` and audio |

The current format is `format = 1`, `schema = 4`. Legacy `.ntskin`, TOML templates, and Lua `main.lua` entries are not supported.

Minimal layout:

```text
example.counter/
├── package.toml
└── templates/
    └── counter.vue
```

The file stem under `templates/` is the template ID: `counter.vue` registers as `counter`. An external replacement for a standard template should use the target ID as its file name, such as `templates/nanatype.now_playing.vue`.

## 2. Quick start: line counter

This script plugin uses parameters, Skin Kit components, reactive state, an event subscription, a local command, and a binary canvas. It needs no extra resources and no `[script]` table.

```toml
# package.toml
format = 1
schema = 4
id = "example.counter"
version = "1.0.0"
capabilities = ["template", "script"]
name = { zh-CN = "Line counter", en-US = "Line counter" }
description = { zh-CN = "Counts played lines", en-US = "Counts played lines" }
author = "Your name"
license = "MIT"
created_at = "2026-12-16"
licensed_to = "All users"
```

```vue
<!-- templates/counter.vue -->
<script setup>
defineMeta({
  name: { "zh-CN": "Line counter", "en-US": "Line counter" },
  default_size: [320, 156],
  overscan: 6,
  fit: "scale",
});

defineParams({
  title: {
    type: "text",
    default: "LINE COUNTER",
    order: 1,
    name: { "zh-CN": "Title", "en-US": "Title" },
  },
  show_meter: {
    type: "bool",
    default: true,
    order: 2,
    name: { "zh-CN": "Show meter", "en-US": "Show meter" },
  },
});

const state = reactive({ count: 0 });

function redraw() {
  const reached = Math.min(state.count, 20);
  drawCanvas("meter", 240, 24, (ctx) => {
    ctx.clear([0, 0, 0, 0]);
    ctx.roundRect(0, 0, 240, 24, 8, [225, 230, 235, 255]);
    if (reached > 0) {
      ctx.roundRect(0, 0, reached * 12, 24, 8, [60, 150, 210, 255]);
    }
  });
}

onEvent("line_start", () => {
  state.count += 1;
  redraw();
});

defineCommand("reset", () => {
  state.count = 0;
  redraw();
}, {
  label: { "zh-CN": "Reset counter", "en-US": "Reset counter" },
});

redraw();
</script>

<template>
  <NanaPanel class="counter-panel">
    <Col gap="8" align="stretch">
      <Text role="meta" color="text_muted">{{ param.title }}</Text>
      <Text role="heading" align="center">{{ state.count | int }}</Text>
      <NanaProgress :value="state.count" max="20" thickness="6" />
      <NanaCanvas v-if="param.show_meter" id="meter" width="240" height="24" />
      <NanaBadge variant="accent" @click="reset">Reset</NanaBadge>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.counter-panel {
  width: fill;
  height: fill;
  padding: 14px;
}
</style>
```

Import and inspect:

1. Open **Settings › Plugins & packages** and choose the package folder or `.ntpkg` with **Import package**. Import validates; it never executes scripts.
2. Turn on the package switch. Review origin, author, license, declared data, commands, bindings, and the content fingerprint, then confirm the source is trusted and choose **Consent and start this plugin**.
3. Once enabled, the **Packages** page shows command buttons and a template preview. To run a template in its own overlay, pick it under **Settings › Look & Playback › Skins & components › Add component**. Its template parameters are under **Template** once that component is selected; they take effect with **Apply to stream** and are stored per component.

Complete importable sources are in [`docs/examples/counter-plugin/`](../examples/counter-plugin/) and [`docs/examples/phrase-plugin/`](../examples/phrase-plugin/). Their archives are `counter-plugin.ntpkg` and `phrase-plugin.ntpkg` beside them.

## 3. Manifest, dependencies, and budgets

### `package.toml`

The manifest is parsed strictly. Unknown or misspelled keys and mismatched capabilities fail import.

| Field | Meaning |
| --- | --- |
| `format = 1`, `schema = 4` | The only current format |
| `id` | 1–64 bytes; begins with a lowercase letter or digit; only lowercase letters, digits, `.`, `_`, `-`; no trailing `.` or `..` |
| `version` | Exact numeric `major.minor.patch`, such as `1.0.0`; dependency versions are exact too |
| `capabilities` | Non-empty combination of the five capabilities above |
| `name`, `description` | String or locale map such as `{ "en-US": "...", "ja-JP": "..." }` |
| `author`, `license`, `licensed_to` | Author, license, and license recipient |
| `created_at` | Optional valid `YYYY-MM-DD` |
| `min_app`, `base`, `preview`, `tags`, `catalogue_order`, `derived_from` | Optional metadata; `base` is skin inheritance; `derived_from` identifies an unsigned derived copy |

Dependencies must be declared and present in the resolved closure:

```toml
[dependencies]
"example.words" = "1.2.0"
"example.shared" = "1.0.4"
```

A package may declare up to 32 dependencies. Package-local paths are relative. Cross-package resources use `pkg:example.shared/images/paper.png`; built-in fonts use `builtin:fonts/LXGWWenKai-Regular.ttf`. Paths must not escape the root. Missing dependencies, cycles, conflicts, and version wildcards are rejected.

### `[script]`

Only script packages may declare `[script]`. It is optional; without it the package reads no data and uses the default 8 MiB memory cap.

```toml
[script]
reads = ["phrases", "pkg:example.words/common"]
memory_mb = 8
```

- `reads`: up to 32 unique references, each naming local `[data.<id>]` or data in a direct declared dependency.
- `memory_mb`: 2 through 16; default 8.

### `[data.<id>]`

The declaration chooses the format; the extension never does. Supported formats are `text`, `json`, and `nthz`, all at format version 1:

```toml
[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "Written for this package"
license = "MIT"
constraints = {
  type = "object",
  required = ["phrases"],
  max_depth = 4,
  max_items = 100,
  max_string = 256,
}
```

- Every data entry needs non-empty `source` and `license`; a package may declare up to 64 entries.
- `text`: UTF-8, max 4 MiB raw and 1,000,000 lines.
- `json`: max 8 MiB raw. Optional `constraints` support `type`, `required`, `max_depth`, `max_items`, `max_string`, and `number_range`.
- `nthz`: stroke container, max 32 MiB; import validates every block and stroke.
- Import validates all local and dependency data. Scripts receive value snapshots only for the `reads` they declared.

### Package budgets

- Maximum 4,096 files and 256 MiB across a package and its dependency closure; maximum 64 MiB per file.
- `package.toml` max 64 KiB; each `.vue` max 512 KiB; max 16 templates per package.
- Each template: max 128 nodes, nesting depth 16, condition depth 8, and 16 interpolation placeholders per text node.
- Combined runtime script source per package: max 128 KiB. One encoded event/message: max 256 KiB.
- Symlinks, case collisions, and reserved Windows device names are rejected.

## 4. Authoring Vue SFC templates

### File structure and script mode

An SFC may contain at most one `<template>`, one `<script setup>`, and one `<style scoped>`. Other top-level blocks, duplicate blocks, non-setup scripts, non-scoped styles, and CSS preprocessors are rejected.

- Pure declarative templates (`["template"]`) allow only top-level static literal macros: `defineMeta`, `defineParams`, `definePresets`, and `defineParamGroups`. Arguments cannot be variables, calls, or dynamic expressions. Extracting macros leaves no runtime script and starts no Wasm.
- Any other statement or runtime API requires `["template", "script"]`. Runtime `<script setup>` blocks in one package combine into one package-level script instance with one memory ceiling, event mask, and `state` namespace.
- Shipped scripts must be pure JavaScript (`<script setup>`); import and runtime reject untranspiled `lang="ts"`.
- Plain-JS templates do not need `import`. The TypeScript path only supports declarations/types imported from `@nanatype/vue`; export removes those imports. Other module imports are unsupported.

### `defineMeta`

The argument must be a static literal. Default size is 480 × 140 and default `overscan` is 12:

| Field | Meaning |
| --- | --- |
| `name`, `description` | Localized display text; `name` is not the template ID |
| `default_size` | `[width, height]`, width 160–4096, height 48–4096 |
| `overscan` | Outer transparent margin, 0–256 logical pixels |
| `fit` | `"reflow"` (default) relayouts in small windows; `"scale"` lays out at design size then scales uniformly |
| `supports_vertical` | Declares vertical-writing support |
| `overrides` | Optional target ID. Skin-bundled overrides use it for required-parameter checks; external templates still register by file stem |

### Parameters, presets, and groups

`defineParams` allows up to 64 parameters, `defineParamGroups` up to 16 groups, and `definePresets` up to 32 presets. Access values in templates as `param.<id>`. Edits save per overlay and redraw immediately.

| `type` | Required/optional fields |
| --- | --- |
| `bool` | Boolean `default` |
| `number` | Required `default`, `min`, `max` with `min < max`; optional `step`, `unit`; default must lie in range and on the step grid |
| `color` | Hex `default`; optional `alpha` |
| `enum` | `default` and 1–16 `options`, each with `id` and optional localized `name` |
| `text` | `default`; optional `max_len` in grapheme clusters (1–64, default 64) and `allow_empty` |

All specs may also set `name`, `description`, `order`, and `group`; a group must first be declared with `defineParamGroups`. Preset `values` may only name declared parameters. Omitted parameters keep their defaults.

```vue
<script setup>
defineMeta({ name: "Caption card", default_size: [480, 96], fit: "scale" });

defineParamGroups({
  typography: { name: { "en-US": "Text", "ja-JP": "テキスト" }, order: 1 },
});

defineParams({
  size: {
    type: "number",
    default: 28,
    min: 16,
    max: 72,
    step: 1,
    group: "typography",
    name: { "en-US": "Size", "ja-JP": "文字サイズ" },
  },
});
</script>

<template>
  <NanaPanel>
    <Text role="body" :size="param.size">{{ stream.caption.text }}</Text>
  </NanaPanel>
</template>
```

Properties that change structure or data source cannot bind to user parameters: `v-if`, `:src`, `bind`, and `id`, for example. The compiler validates every parameter binding against the full allowed range and rejects a template if any legal value would make it invalid.

### Components and layout primitives

The **12 Skin Kit v1 host components** provide skin-owned surfaces, text roles, variants, and density. Tags accept PascalCase, kebab-case, or snake_case. Common variants are `default`, `muted`, `accent`, `warning`, `danger`, and `subtle`; densities are `compact`, `normal`, and `roomy`.

| Component | Purpose |
| --- | --- |
| `NanaFrame` | Top-level skin-owned frame |
| `NanaPanel` | Panel with title and footer slots |
| `NanaCard` | Card with leading/title/trailing/footer slots |
| `NanaBadge` | Pill label using `label`/`text` or default content |
| `NanaProgress` | Bar or ring using `value`, `max`/`max_bind`, `thickness` |
| `NanaDivider` | Horizontal or vertical divider |
| `NanaAvatar` | Avatar with initial fallback and border |
| `NanaHeader` | Heading, subtitle, leading and trailing slots |
| `NanaListItem` | List row container |
| `NanaAlert` | Emphasis callout or thank-you alert |
| `NanaStat` | Label, main value, and delta |
| `DisplayTrack` / `RichTextReveal` | Built-in declarative host primitives for the standard dialogue box; `<DisplayTrack single-line>` makes the window running it draw a single-line subtitle bar (the built-in `nanatype.subtitle_line` template does this) |
| `LogFeed` | Built-in declarative host primitive for the standard history or danmaku log; `feed` is `history` or `danmaku` |
| `NanaCanvas` | Bounded 2D canvas addressed by `id` |

**Only these layout/content primitives exist in the runtime template compiler:** `Row`, `Col`/`Column`, `Box`, `Marquee`, `Spacer`, `Text`, `RichText`, and `Image` (`img`). A `div` with a `.row`, `.col`, or `.marquee` class maps to that stack; `span` and `p` map to `Text`. The current Vue compiler does not provide standalone `Overlay`, `Progress`, `Badge`, or `Divider` aliases, nor removed `DialogueFrame` / `LogFrame` parts, `Decor`, `Shader`, or `Component` tags. Use the corresponding `Nana*` component.

### Template syntax subset

- Directives are limited to `v-if`, `v-else-if`, `v-else`, `v-for`, `:prop`/`v-bind:prop`, and `@click`/`v-on:click`. Unknown `v-*` directives fail compilation.
- `v-for="item in chat.messages"` or `v-for="(item, idx) in list"` creates a list. It supports `:key`, `gap`, `direction="row|column"`, `reverse`, and `max-items`. `item.*` is valid only inside an item subtree.
- Text accepts only `{{ binding.path }}` or `{{ binding.path | formatter }}`; no calls, arithmetic, or arbitrary Vue expressions. Formatters are `int`, `percent`, `mm:ss`, `upper`, and `lower`. Any `{{ ... }}` in text is parsed as interpolation; put literal braces in script state if needed.
- Conditions accept binding paths, boolean/number/string literals, `!`, `&&`, `||`, parentheses, `==`, and `!=`.
- `@click` belongs on a `Nana*` component and names a `defineCommand` ID; it is not arbitrary inline JavaScript.
- NanaUI-style attributes may appear on tags: `width`, `height`, `min/max-width/height`, `flex-grow`, `flex-shrink`, `padding`, `margin`, `gap`, `align`, `justify`, `wrap`, `opacity`, `rotate`, and `clip`. Sizes accept pixels, `px`, `%`, `auto`, and `fill`.

### Restricted `<style scoped>`

Only single-class selectors such as `.counter-panel` are accepted. Multiple classes on an element merge in attribute order. Allowed properties are:

`width`, `height`, `min-width`, `max-width`, `min-height`, `max-height`, `padding`, `margin` (and individual sides), `gap`, `flex-grow`, `flex-shrink`, `align-items`, `justify-content`, `overflow: hidden|visible`, `position: static|relative|absolute`, `top/right/bottom/left`, `inset`, `z-index`, `opacity`, `border-radius`, and `color`.

A `padding` the template gives a `Nana*` component outranks the skin's; without one the skin's applies. Room for frames and corner ornaments is always kept.

Backgrounds, borders, shadows, and hardcoded colors are rejected because the active skin's Design System / Skin Kit owns them. `color` accepts only `var(--accent)`, `var(--text)`, `var(--text-muted)`, `var(--text-on-accent)`, and `var(--sc-tier-1)` through `var(--sc-tier-6)`. Prefer semantic component props and `Text`'s `role` / `color`.

`<Text light>` makes text gather and scatter in the current skin’s light: only the characters that changed move, and the whole text does when `v-if` brings it in or takes it away. It is ordinary text when the skin has no `[dialogue.reveal.light]`, when advanced effects are off, or under reduced motion.

Where a `<Text>` in `--accent` or `--sc-tier-1..6` has less than 3:1 contrast on the current skin's cards, its colour is darkened or lightened just far enough to be read.

### Host binding namespaces

Templates read host snapshots, parameters, and script exports directly. These names exist in `<template>`, **not as JavaScript globals inside `<script setup>`**.

| Namespace | Contents |
| --- | --- |
| `dialogue.*` | Current dialogue document, text, speaker, reply, portrait, waiting/visible state |
| `media.*` | Title, artist, album, playback state, cover, duration, progress |
| `lyrics.*` | Current/next/secondary line, interlude state, line list, sync state |
| `history.*` | `items` and title |
| `partner.*` | Connected partner name, avatar, portrait, connection, speaking, typing, seat |
| `chat.*` | Super chats, supporters, recent messages, gifts, memberships, totals, vote, song requests, keyword counts |
| `stream.*` | Manual counter, countdown, to-do list, live captions, OBS connection and scene |
| `clock.*` | Formatted time/date, hour/minute/second/weekday, Unix ms, session duration |
| `param.*` | Template parameters declared by `defineParams` |
| `state.*` | State exported by this package via `reactive` / `exportBinding` |
| `plugin.<package-id>.*` | Exported state from another enabled script package |
| `overlay.*` | Current overlay width/height and horizontal, vertical, or single-line state (single-line when the window's template has `<DisplayTrack single-line>`) |

Nullable objects normally pair with `has_*` booleans such as `media.has_cover`, `media.has_track`, `chat.has_superchats`, `chat.vote.has_timer`, and `stream.has_todos`. List item fields for `chat.supporters`, `chat.messages`, `chat.superchats`, `chat.keywords`, `chat.songs`, `chat.vote.options`, and `stream.todos` are declared in the type file. `item.*` is available only inside the matching `v-for` subtree.

## 5. Runtime `<script setup>` API

### Reactive state and exports

```js
const state = reactive({ count: 0, label: "Ready", rows: [] });
const doubled = computed(() => state.count * 2);
exportBinding("doubled", doubled);
```

- Mutating top-level `reactive` properties marks those keys; a microtask flush coalesces them into one incremental `state` update containing only changed keys.
- Exported values may be booleans, finite numbers, strings, or arrays of flat objects containing scalar values. Nested objects cannot be exported.
- Per update: at most 64 keys, 32 KiB total, one string max 2,048 bytes, one list max 64 items, each item max 16 scalar fields.
- `computed` can initialize a reactive field or be exported with `exportBinding(key, computedRef)` / `exportBinding(key, getter)`.

### Events

`onEvent(type, handler)` subscribes to one type; `onEvent(handler)` subscribes to all events. Subscribe at top level: the host filters unsubscribed event bits before queueing.

| `type` | Payload fields |
| --- | --- |
| `init` | None; dispatched once after load |
| `line_start` | `{ id, text, markup, speaker }` |
| `line_end` | `{ id }` |
| `speaking` | `{ speaking }` |
| `expression` | `{ name, intensity? }` |
| `portrait` | `{ variant }` |
| `shake` | `{ amp, ms }` |
| `vts` | `{ action }` |
| `chat_message` | `{ platform, author, text }` |
| `danmaku` | `{ platform, author, text, guard }` |
| `superchat` | `{ platform, author, text, price }` |
| `gift` | `{ platform, author, text, gift, num, coin, price }` |
| `media_update` | `{ has_track, title, artist, album, app_name, status, playing, duration_ms, has_cover }` |
| `lyric_line` | `{ text, secondary, is_interlude }` |
| `param_change` | `{ skin }`; only the active skin ID, not template values |
| `command` | `{ id, payload? }` |
| `tick` | `{ now_ms }`; normally use `onTick` |

Every event object also contains `type`. `onTick(handler, intervalMs?)` receives `{ nowMs, dtMs }`. Host ticks run at 1 Hz; `onTick`, `setInterval`, and `setTimeout` delays are clamped to at least 1,000 ms, with at most 16 global timers active. `requestAnimationFrame` and `cancelAnimationFrame` do not exist.

### Local commands

```js
defineCommand("reset", (event) => {
  state.count = 0;
}, { label: { "en-US": "Reset", "ja-JP": "リセット" } });
```

The handler receives the full command event `{ type: "command", id, payload? }`. Commands become buttons on the package page and can be used as `<NanaBadge @click="reset">Reset</NanaBadge>`. Up to 64 commands are allowed; IDs are at most 64 bytes and labels at most 256 bytes.

### Declared data queries

`useData(id, query?)` is synchronous. It performs no network or filesystem request; it returns a value snapshot fixed at activation from data the host validated. Omitting `query` means `{ kind: "whole" }`:

| `query.kind` | Formats | Result |
| --- | --- | --- |
| `info` | `text` / `json` / `nthz` | Format, version, bytes, and line/item/glyph count summary |
| `whole` | `text` / `json` | Full text or JSON value |
| `lines` | `text` | Line strings for `{ start, count }` |
| `pointer` | `json` | Value at an RFC 6901 pointer |
| `slice` | `json` | Array or object slice at a pointer for `{ start, count }`; objects return `{ key, value }` rows |
| `glyph` | `nthz` | `{ strokes, medians }` for one Unicode character, or `null` |

Per dispatch: at most 8 queries; serialized query max 1 KiB; one result max 64 KiB; all results max 120 KiB; result nesting max 32; `lines` / `slice` page max 1,024 rows; pointer max 1 KiB. Exceeding a budget throws, so query smaller ranges rather than repeatedly loading a whole large file in events.

### Canvas

`drawCanvas` supports the following forms. `id` must match `<NanaCanvas id="...">`:

```js
drawCanvas("meter", 240, 24, (ctx) => {
  ctx.clear([0, 0, 0, 0]);
  ctx.rect(0, 0, 120, 24, "#3c96d2", 6);
  ctx.circle(12, 12, 6, [255, 255, 255, 255]);
  ctx.line(0, 12, 240, 12, "#ffffff", 2);
  ctx.polyline([[0, 0], [24, 12], [0, 24]], "#ffb000", 2, false);
  ctx.text(8, 18, "24 fps", [255, 255, 255, 255], 14);
});

const ctx = drawCanvas("other", 160, 96);
ctx.roundRect(0, 0, 160, 96, 12, "#1f2937");
```

- Methods: `clear(color?)`, `rect(x, y, w, h, color, radius?)`, `roundRect(x, y, w, h, radius, color)`, `circle(cx, cy, r, color)`, `line(x1, y1, x2, y2, color, width?)`, `polyline(points, color, width?, closed?)`, and `text(x, y, str, color, size?)`.
- Colors are `[r, g, b, a]` in 0–255, or `#rgb` / `#rgba` / `#rrggbb` / `#rrggbbaa`.
- Per update: at most 2,048 draw commands, 256 KiB, and 16 dirty canvases; one polyline max 256 points; one text command max 2,048 bytes. The host receives one packed binary `NCAN` buffer per update, not per-command JSON.

### Logging

`console.debug/info/warn/error(...)` and `nana.log(level, message)` share one path. `level` must be `debug`, `info`, `warn`, or `error`. Each dispatch keeps at most 16 lines of at most 512 bytes and counts the rest as dropped; the host records at most 10 lines per package per second. `debug`/`info` require detailed logs. URL query strings, cookies, tokens, and the home directory are redacted. Do not log chat secrets or credentials.

## 6. Packaging, TypeScript, and verification

### Building `.ntpkg`

An `.ntpkg` is a Deflate ZIP containing the package directory: `package.toml` at the archive root or under one wrapper folder. Names must be unique without case collisions. Do not hand-edit example archives. After changing sources under `docs/examples/*-plugin/`, run:

```powershell
python scripts/assets/package-example-plugins.py
```

Exports can carry the full dependency closure under `dependencies/<package-id>/`, including resource license files. A package folder can be imported directly; `.ntpkg` is for distribution.

### TypeScript declarations and stripping

Point editor typing at [`packages/nanatype-vue/nanatype-vue.d.ts`](../../packages/nanatype-vue/nanatype-vue.d.ts) for ambient API completion. Shipped `.vue` templates must contain auditable pure readable JavaScript `<script setup>`:

```powershell
cargo test -p nanatype-template -p nanatype-skin
```

The runtime intentionally rejects untranspiled `lang="ts"` and does not resolve general ES module imports into QuickJS. The simplest authoring path is plain JavaScript. Rust exporters can call `PackageProject::strip_typescript()` / `export()` before sealing and distribution.

### Local checks

No Node.js or Lua installation is needed. Validate a directory or archive:

```powershell
cargo run -p nanatype-skin --example check_package -- docs/examples/counter-plugin
cargo run -p nanatype-skin --example check_package -- docs/examples/phrase-plugin.ntpkg
cargo test -p nanatype-template -p nanatype-skin
cargo test -p nanatype-plugins
```

Troubleshooting order:

1. Check strict `package.toml` keys, capability/content agreement, paths, and dependencies.
2. Check each SFC's blocks, tags, directives, parameters, and 512 KiB / 128-node budgets.
3. `runtime script statements are not allowed` means either remove runtime statements or declare `["template", "script"]`.
4. If UI or data does not update, verify top-level event subscriptions, declared `[script].reads`, matching canvas IDs, and exported value types.

## 7. Security, consent, and seals

- **Review before execution.** Only packages with `script` require execution consent. Skins, pure templates, resources, and shaders never start scripts during import, selection, or preview. Activation shows author, date, license, recipient, script entries, commands, state bindings, readable data with source/license/size, package location, seal state, and content fingerprint. The user explicitly confirms a trusted source before startup.
- **In-process QuickJS-NG sandbox.** The app AOT-compiles the pinned `crates/plugins/runtime/quickjs-ng.wasm` with Wasmtime. Each plugin has a separate `Store` and linear memory ceiling (default 8 MiB, declared `[script].memory_mb` 2–16 MiB), sharing one background scheduler thread and a 2 ms sleeping epoch watchdog that uses no idle CPU. The interpreter imports only read-only `nanatype::host_data_query`; WASI files, network, clocks, processes, and environment authority are absent.
- **Execution limits.** Defaults: 100,000,000 fuel per event, 500,000,000 for initialization; about 50 ms event deadline and 200 ms init deadline; 32 queued events per plugin. Three consecutive timeouts, fuel exhaustion, OOM, or runtime traps trip a per-package circuit breaker and unload only that package. Traps/timeouts immediately discard damaged VM memory. See [plugin performance, budgets and isolation](../plugin-performance.md).
- **Capability boundary.** Scripts have no network, filesystem, external process, clipboard, account, credential, or persistent storage API, and cannot load native modules, bytecode, or host memory. They may process subscribed host events, read declared data by value, and return bounded template/canvas/command output.
- **Integrity seals.** Optional `package.integrity.json` uses Ed25519 to cover its protection policy, file inventory, and BLAKE3 digests of protected files; `package.toml` must be protected. A valid seal matches content to a public key; it does not authenticate a real-world author and is not encryption or DRM. Private keys stay in OS-protected storage (macOS Keychain, Windows DPAPI).
- **Changes invalidate consent.** Consent binds the BLAKE3 fingerprint of the package and dependency closure and is versioned by consent policy (currently 2, which adds declared data reads). Changes to content, dependencies, protection policy, or capability scope invalidate approval. Disabling revokes consent; changing a running package or dependency stops the script and asks for fresh review.

For the full architecture and measurements, continue with [Unified package design](../package-design.md), [Plugin performance, budgets and isolation](../plugin-performance.md), and the [skin format](../skins.md).
