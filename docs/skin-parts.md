# Unified Skin Parts Contract v1

This is the normative public contract for NanaType skin styling. It covers
Skin Kit components, dialogue, history, and explicit template-exported parts.
The final architecture has one visual language:

- `skin.ntcss` is the sole visual stylesheet entry point.
- `package.toml`, plus the optional `skin.toml`, contain package-level
  functional configuration only.
- `nana-ui-css` is the only CSS engine. NanaType adds semantic part matching,
  `-nt-*` properties, package resource validation, and budgets.
- There is no legacy compatibility path for TOML visual fields or the former
  standalone component stylesheet mode.

## 1. Files And Ownership

The fixed visual file is `skin.ntcss` at the package root:

| File | Allowed content |
| --- | --- |
| `package.toml` | Package identity, capabilities, dependencies, parameters, data, scripts, sounds, and functional WGSL declarations |
| `skin.toml` (optional) | Package-level functional declarations only, such as named shader/material registration and static fallback paths |
| `skin.ntcss` | All visual decisions: tokens, selectors, layout, paint, typography, responsive rules, motion, frames, decor, material references, and shader attachment layers |
| `templates/*.vue` | Scene structure, data binding, controls, and static `part` export declarations |
| `shaders/*.wgsl` | Part-local WGSL programs referenced by functional names |

Neither TOML file may contain visual fields such as colors, palette entries,
theme roles, font sizes, component styles, dialogue/history geometry, surface
shapes, animation timings, breakpoints, decor placement, or shader layers.
The package format/schema selects this contract version. No TOML stylesheet
path or style-version table is used.

Functional program registration may look like this:

```toml
[shaders.hologram]
source = "shaders/hologram.wgsl"
static_fallback = "images/hologram.png"
```

The declaration names a program and fallback. It does not place the program on
a part. Placement belongs in `skin.ntcss`.

## 2. CSS Ownership And NanaUI Coverage

`nana-ui-css` owns tokenization, parsing, selectors, variables, cascade,
conditional rules, standard-property lowering, animation compilation, and
span-accurate diagnostics. NanaType does not maintain a second CSS parser or a
replacement standard-property table.

The following NanaUI capabilities are available in `skin.ntcss` where they
target a public part, subject to the budgets in section 4 and the semantic
guards in section 10:

| Feature | Contract |
| --- | --- |
| Cascade layers and importance | `@layer`, normal declarations, unlayered declarations, specificity, source order, and `!important` use NanaUI's CSS Cascade Level 5 ordering |
| Variables | Contract v1 supports unconditional `:root` `--*` declarations, `var()`, fallbacks, and cycle diagnostics through NanaUI's `VarScope`; element/part-scoped declarations are rejected with a source diagnostic |
| Conditional rules | `@media`, `@container`, and `@supports` use NanaUI's evaluators and supported query grammar |
| Motion | `transition`, `animation`, and `@keyframes` lower through NanaUI's motion model and remain subject to the host reduced-motion gate |
| Standard properties and selectors | NanaUI standard properties are allowed; selectors are limited to public contract tags, `[part]`, declared state attributes and explicit public attributes. Pseudo-elements are rejected in contract v1; pseudo-classes are allowed only when mapped to a declared state |
| Stylesheet composition | Skin inheritance contributes each ancestor's `skin.ntcss` as one ordered closure; CSS `@import`, network, absolute, and parent-traversal sources are rejected |
| Fonts | `@font-face` is allowed for package-local font resources; network and absolute sources are forbidden |

NanaUI e85ee26 rejects `::part(...)`. Contract v1 therefore uses a public
`part` attribute with ordinary attribute selectors. No stylesheet may mix
`::part()` with the contract syntax.

`@container` follows NanaUI's one-axis query model. NanaUI's nesting and
breakpoint limits remain in force. A NanaType part can be a query container
through standard container properties; unrecognized query forms do not become
a second NanaType query language.

For Skin Kit hosts, the component's resolved layout box supplies the default
query size. A host must not substitute the viewport when the component has its
own explicit width or height.

`@supports` is fully available for standard NanaUI/CSS features. A query that
names an `-nt-*` property is not supported by the pinned NanaUI revision,
because its supports evaluator has no host-property predicate; such a query
evaluates as unsupported. Standard-property queries continue to use NanaUI
without a NanaType replacement syntax.

### Selector Extension Seam

The contract selector form is:

```css
nana-card[part="surface"]
nana-dialogue[data-source="display"][part="box"]
nana-history[data-event="gift"][part="bubble"]
template[data-template="com.example.widgets/counter"][part="value"]
template[part="title"]
```

`part` is the public attribute synthesized by the typed `PartNode`. Component
internals expose their contract part through it. Template authors also write
`part="name"` directly on a template node; the compiler emits the corresponding
`PartNode`. Component names use normal type selectors such as `nana-card`; no
internal component attribute is exposed.

`nanatype-style` implements this through `PartSelectorAdapter` over NanaUI's
parsed selector AST. The adapter validates and matches semantic scope without
re-tokenizing CSS. If a future NanaUI revision adds a `::part()` AST node, that
adapter is the only extension seam. It does not make `::part()` valid in
contract v1; adopting it requires a contract-version change.

## 3. Part And State Model

A rendered visual node is a `PartNode`:

```text
PartNode {
  contract,
  part,
  states,
  public attributes,
  children
}
```

### Matching Rules

- A component tag without `[part]` targets the component's `root` part.
- A component tag plus `[part="name"]` targets that public part.
- A `template` tag without `[part]` targets the implicit template `root`.
- A template tag plus `[data-template="<canonical-id>"]` and
  `[part="name"]` targets a template-local export.
- `[data-template]` may be omitted only when `[part]` names a reserved
  shared template part from section 7.
- Documented public `data-*` selectors match either a declared ordinary
  attribute, such as `data-template`, or the target part's effective state map.
  States inherit from ancestors in the same component/template contract.
  Nested components have separate state scopes and are addressed with
  combinators.
- Every component is a descendant of its template's implicit `root`, so
  `template[data-template="nanatype.clock"] nana-frame[part="surface"]`
  styles that component in one template only.
- Interaction pseudo-classes supported by NanaUI map to host-owned state bits
  such as `hover`, `active`, `focus`, `focus-visible`, and `selected`.
- Classes, ids, private node names, and undocumented attributes are not public
  API even if an internal node happens to carry them.
- A missing or unknown public part is a load error. Pair-dependent template
  parts are checked when a skin and template are paired. Missing optional parts
  warn; missing required parts reject the pair.

Required (`req`) parts exist for every owning-node instance. Conditional
(`cond`) parts exist when their semantic payload exists; a host may retain one
during a transition with `data-visible="false"`. Repeatable (`rep`) parts carry
item-local state on every occurrence.

Styles never create a semantic part, change its role, or override a host
visibility/presence decision.

### Common States

These states, when applicable, inherit through parts of the same contract:

| State | Values | Owner |
| --- | --- | --- |
| `data-variant` | lowercase role id, 1-32 chars | component/node |
| `data-density` | `compact`, `normal`, `roomy` | Skin Kit components |
| `data-state` | whitespace token list declared by the component contract | Skin Kit components |
| `data-reduced-motion` | `true`, `false` | every node |
| `data-visible` | `true`, `false` | optional host part |

`data-visible="false"` is an authoritative host policy. CSS cannot make a
suppressed part appear.

`width-class` and `height-class` are stable convenience states measured in
logical pixels after the host safe-area clamp:

| State | Values |
| --- | --- |
| `data-width-class` | `narrow` below 320; `regular` 320-719; `wide` 720 or more |
| `data-height-class` | `short` below 240; `regular` 240-479; `tall` 480 or more |

These states complement, rather than replace, standard `@media` and
`@container` rules.

### Visual Facet Capabilities

The part tables use these capability letters:

- `F`: accepts `-nt-frame`.
- `D`: accepts `-nt-decor`.
- `M`: accepts `-nt-material`.
- `S`: accepts `-nt-shader` for one or more layers granted by the per-part
  matrix in section 8.

These properties never add semantic text, focus targets, hit boxes,
accessibility nodes, or pointer handling.

`-nt-decor` may carry a bounded single-line `text(...)` glyph as part of a
non-semantic ornament (for example a decorative mark or short motif label).
It is rendered as decorative paint, capped at 64 bytes, cannot contain control
characters, and is not exposed as document or accessibility content. Semantic
labels, status, names, prices, titles, and interactive copy remain
template/host content and cannot be supplied through this facet.

## 4. Budgets

The default NanaType style budget is:

| Budget | Default |
| --- | --- |
| `skin.ntcss` bytes | 512 KiB |
| Rules | 4096 |
| Selectors per rule | 64 |
| Declarations plus custom properties per rule | 256 |
| Package resource references | 256 |
| Compiled NanaType/NanaUI operations | 262144 |

NanaUI syntax limits also apply. In particular, at-rule nesting is bounded by
NanaUI's limit of 32, and one element/part can use at most 16 `@container`
breakpoints on one axis. Hosts may tighten these defaults but may not widen
NanaUI's hard limits.

Every inherited `skin.ntcss` counts toward the same closure, resource scan,
integrity fingerprint, and effective budget.

## 5. Dialogue Node

Canonical component tag: `nana-dialogue`.

```text
nana-dialogue
  root*
    backdrop
    box*
      decor*
      content*
        reply
          reply-rule
          reply-avatar
          reply-name
          reply-text
        body*
      decor*
    tail
    portrait
    nameplate
      nameplate-surface
      nameplate-text
    continue
      continue-mark
    decor*
```

| Part | Req | Semantic payload / slot | Hosts | Notes |
| --- | --- | --- | --- | --- |
| `root` | req | Outer overscan, safe area, stacking scope | `D` | Owns neither the box surface nor text. |
| `backdrop` | cond | Full-region authored background behind the box | `F M S` | Never used as the text background. |
| `box` | req | Primary box surface, clip, and frame | `F D M S` | `-nt-frame` frames this part. |
| `content` | req | Inner inset holding reply and body | none | Host owns overflow and text viewport. |
| `reply` | cond | Quoted chat container | none | Present only while quoting is enabled and a reply exists. |
| `reply-rule` | cond | Accent rule marking the quote | `M S` | Decorative; does not own quote text. |
| `reply-avatar` | cond | Quoted viewer avatar/fallback | `F M S` | Image and fallback are host content. |
| `reply-name` | cond | Quoted viewer name | `M S` | Text content is immutable. |
| `reply-text` | cond | Quoted message summary | `M S` | Text content is immutable. |
| `body` | req | Rich text viewport and host text slot | `M S` | Text material or mask/overlay effects only; see layer grants. |
| `nameplate` | cond | Nameplate anchor and speaker ornament host | `D` | Wrapper only; paint belongs on `nameplate-surface`. |
| `nameplate-surface` | cond | Speaker name plate surface | `F M S` | May be transparent while `nameplate-text` stays visible. Turns with the name in vertical writing: size it with `padding-inline` (along the name) and `padding-block`. |
| `nameplate-text` | cond | Speaker name and initial glyph | `M S` | Content and truncation are host-owned. |
| `portrait` | cond | Speaker or portrait image | `F D M S` | Portrait variant selection is host state. |
| `tail` | cond | Connected dialogue tail | `M S` | Geometry uses the tail variables below. |
| `continue` | cond | Continue-indicator anchor | `M S` | Exists only when host playback state advances the line. |
| `continue-mark` | cond | Continue glyph or sprite | `M S` | Host/template content, never CSS `content`. |
| `decor` | rep | Non-semantic ornament layer | `F M S` | Default self-drawn artwork host; never interactive or accessible. |

Required parts: `root`, `box`, `content`, `body`. Everything else is optional,
conditional, or repeatable.

### Dialogue States

The skin picker preview is always `data-presence="shown"` and `data-phase="settled"`.
The host only tracks a live state (`presence`, `phase`, `entrance`, `exit`,
`overflowing`) for stylesheets that select on it.

| State | Values | Scope | Meaning |
| --- | --- | --- | --- |
| `data-source` | `display`, `preview` | root and descendants | Live display versus skin picker preview. |
| `data-overflow` | `clip`, `scroll`, `page`, `ticker` | root/body | Configured host overflow mode. |
| `data-overflowing` | `true`, `false` | root/body | The text exceeded its viewport on this page. Holds until the page or the window size changes, so a rule that shrinks the text cannot toggle it. |
| `data-single-line` | `true`, `false` | root | Host forces the subtitle/ticker form. |
| `data-writing` | `horizontal`, `vertical` | root | Logical text direction. |
| `data-orientation` | `landscape`, `portrait`, `square` | root | Render viewport orientation. |
| `data-width-class` | `narrow`, `regular`, `wide` | root | Host width class. |
| `data-height-class` | `short`, `regular`, `tall` | root | Host height class. |
| `data-presence` | `hidden`, `entering`, `shown`, `leaving` | root/box | Presence state machine. |
| `data-phase` | `typing`, `settled`, `exiting` | body | Reveal phase. |
| `data-entrance` | `none`, `fade`, `pop`, `slide_up` | root | Resolved line entrance. |
| `data-exit` | `none`, `fade`, `presentation` | root/body | Resolved exit route. |
| `data-name-side` | `left`, `right` | root/nameplate | Name placement; only set in vertical writing. |
| `data-placement` | `anchored`, `column_start`, `column_end` | nameplate | Host-selected plate placement. |
| `data-anchor` | nine host anchor tokens, e.g. `top_left`, `bottom` | nameplate/decor | Resolved attachment anchor. |
| `data-speaker-color` | `true`, `false` | nameplate-text | Per-speaker color targets the initial glyph. |
| `data-side` | `left`, `right` | portrait | Portrait side. |
| `data-edge` | `top`, `right`, `bottom`, `left` | tail | Tail edge. |
| `data-flow` | `row`, `column` | reply | Quote direction in horizontal/vertical text. |
| `data-motion` | `none`, `bob`, `blink`, `pulse`, `float`, `breathe` | continue/decor | Configured host motion channel. |
| `data-layer` | `below`, `above` | decor | Layer relative to its host part. |
| `data-when` | `always`, `speaker`, `display` | decor | Host visibility condition. |

`transition` on `box` eases `transform` (the whole frame moves, name plate and
ornaments included) and `background-color` between these states. Shadows,
borders and `opacity` switch at once, and so do the other parts, which are
rebuilt when a state they follow changes. The built-in `love_letter`, `bubble`
and `terminal` show the pattern:

```css
nana-dialogue[part="box"] { transition: transform 260ms ease-out; }
nana-dialogue[data-phase="typing"][part="box"] { transform: scale(1.012); }
nana-dialogue[data-phase="exiting"][part="box"] { transform: scale(0.985); }
```

When `data-single-line="true"`, the host suppresses nameplate, portrait, tail,
and reply as content policy. A skin cannot opt them back in.

## 6. History Node

Canonical component tag: `nana-history`. Danmaku uses its own contract and
does not inherit history-specific rules merely because both contain rows.

```text
nana-history
  root*
    panel*
      title
        title-text
      list*
        row*
          avatar
          header
            name
              name-surface
              name-text
            role
            time
          reply
            reply-rule
            reply-avatar
            reply-name
            reply-text
          bubble*
            event-icon
            event-badge
            body
          separator
      decor*
    search
      search-field
      search-toggle
```

`row` repeats for every visible item. `separator` is emitted between speaker
groups. The history root's template slot is an overlay slot, not a public part;
templates must export any overlay nodes they want skins to style.

| Part | Req | Semantic payload / slot | Hosts | Notes |
| --- | --- | --- | --- | --- |
| `root` | req | Window layout, safe area, overlay slot | `D` | Outer geometry and temporary empty-state chrome are host-owned. |
| `panel` | req | Main panel shell; may be transparent | `F D M S` | Always present so layouts share a stable tree. |
| `title` | cond | Header layout and template title slot | none | Omitted when the template provides no title. |
| `title-text` | cond | Host/template title text | `M S` | Styles never supply title text. |
| `search` | cond | Search control group | none | Exists when `searchable`; `data-visible=false` when search is disabled. |
| `search-field` | cond | Focusable text input | `F M S` | Host owns focus, caret, selection, and label. |
| `search-toggle` | cond | Focusable open/close button | `F M S` | Host owns icon, hit target, and accessible label. |
| `list` | req | Scrolling viewport and row slot | none | Host owns scroll anchoring, overflow, and keyboard scrolling. |
| `row` | rep | One history item and its layout | `D` | Repeatable; all row states apply per instance. |
| `avatar` | cond | Speaker picture or fallback, with optional ring | `F M S` | Host content; fallback initials are not replaceable text. |
| `header` | cond | Name, role, and time row | none | Stable wrapper for CSS layout changes. |
| `name` | cond | Speaker-name wrapper | none | Exists when the host permits a name. |
| `name-surface` | cond | Optional name plate surface | `F M S` | May be transparent while `name-text` remains visible. |
| `name-text` | cond | Speaker name | `M S` | Content, truncation, and localization stay host-owned. |
| `role` | cond | Host/viewer role badge text | `M S` | Omitted for grouped follow-ups and separated streams. |
| `time` | cond | Local timestamp | `M S` | Formatting stays host-owned. |
| `reply` | cond | Quoted message container | none | Present only with a quoted reply. |
| `reply-rule` | cond | Quote accent rule | `M S` | Decorative. |
| `reply-avatar` | cond | Quoted viewer avatar | `F M S` | Image/fallback is host content. |
| `reply-name` | cond | Quoted viewer name | `M S` | Immutable text. |
| `reply-text` | cond | Quoted message | `M S` | Immutable text. |
| `bubble` | req | Message/event surface and content inset | `F D M S` | Host guarantees a stable surface even for card/notice presentations. |
| `event-icon` | cond | Event mark supplied by host/template | `M S` | Decorative content, not a CSS-generated glyph. |
| `event-badge` | cond | Amount pill | `F M S` | Carries data; never hidden by styles. |
| `body` | cond | Message rich text | `M S` | Text material or mask/overlay effects only. |
| `separator` | cond | Rule between speaker groups | `M S` | Decorative. |
| `decor` | rep | Non-semantic panel ornament | `F M S` | Default self-drawn artwork host; never interactive or accessible. |

### History States

| State | Values | Scope | Meaning |
| --- | --- | --- | --- |
| `data-direction` | `top_to_bottom`, `bottom_to_top` | root/row | Visual insertion direction. |
| `data-filtering` | `true`, `false` | root/list/row | A non-empty, permitted search is filtering the log. |
| `data-open` | `true`, `false` | search | Search field is unfolded. |
| `data-searchable` | `true`, `false` | root | Template requested the search affordance. |
| `data-orientation` | `landscape`, `portrait`, `square` | root | Render viewport orientation. |
| `data-width-class` | `narrow`, `regular`, `wide` | root | Host width class. |
| `data-height-class` | `short`, `regular`, `tall` | root | Host height class. |
| `data-entrance` | `none`, `slide_up`, `fade`, `slide_left`, `slide_right`, `drop`, `pop`, `stamp`, `unfold`, `tilt` | root/row | Resolved row entrance. |
| `data-source` | `typewriter`, `chat`, `event` | row and descendants | Semantic source of the row. |
| `data-event` | `none`, `gift`, `super_chat`, `member`, `notice` | row and descendants | Event kind; `none` for non-event rows. |
| `data-follows` | `true`, `false` | row and descendants | Row continues the previous speaker's group. |
| `data-centered` | `true`, `false` | row | Host alignment hint; CSS may override visual alignment. |
| `data-has-avatar` | `true`, `false` | row | Avatar payload is present. |
| `data-has-name` | `true`, `false` | row | Speaker name is present and shown. |
| `data-has-reply` | `true`, `false` | row | Quoted reply is present and shown. |
| `data-has-body` | `true`, `false` | row | Row has message text after host dressing. |
| `data-has-time` | `true`, `false` | row | Timestamp is present and shown. |
| `data-shape` | `circle`, `square`, `none` | avatar | Host avatar geometry policy. |
| `data-has-image` | `true`, `false` | avatar | Real image versus fallback. |

Reduced motion is exposed as `data-reduced-motion`. When true, the host does
not run entrance, exit, bob, float, or shader animation intervals.
`@media (prefers-reduced-motion)` and standard NanaUI motion remain available,
but neither can override this final host gate.

## 7. Skin Kit, Templates, And Shared Parts

### Skin Kit Components

The 12 Skin Kit contracts are unchanged in vocabulary:

- `nana-frame`
- `nana-panel`
- `nana-card`
- `nana-badge`
- `nana-progress`
- `nana-divider`
- `nana-avatar`
- `nana-header`
- `nana-list-item`
- `nana-alert`
- `nana-stat`
- `nana-canvas`

Their required and optional parts are selected with `[part]`, for example:

```css
nana-card[data-variant="accent"][part="surface"] {
  background: linear-gradient(180deg, var(--surface-alt), var(--surface));
  border: 1px solid var(--accent);
}
```

`root` is layout and `surface` is paint. Frames, materials, decor, and shaders
attach only to the part that owns the matching visual channel.

### Template Root And Local Exports

Each rendered template has an implicit `template` root:

```css
template[data-template="com.example.widgets/counter"][part="root"] {
  width: 100%;
}
```

`data-template` is the canonical resolved template ID:

- Built-in or requested built-in overlay: `nanatype.now_playing`,
  `nanatype.dialogue`, `nanatype.history`, and so on.
- Package template: `<package-id>/<file-stem>`, such as
  `com.example.widgets/counter`.

An override keeps the target ID, so
`template[data-template="nanatype.now_playing"]` continues to identify the
resolved template even when another package supplies it.

A template exports a part with a static `part` attribute:

```vue
<template>
  <NanaPanel class="counter-panel">
    <Row part="display" class="counter-row">
      <Image part="media" class="counter-icon" :src="..." />
      <Text part="value" role="heading">{{ state.count | int }}</Text>
      <Text part="meta" role="meta">{{ state.label }}</Text>
    </Row>
  </NanaPanel>
</template>
```

Its public selectors are:

```css
template[data-template="com.example.widgets/counter"][part="value"] {
  color: var(--accent);
}
```

Rules:

- `part` is a static, unprefixed kebab-case id:
  `[a-z][a-z0-9-]{0,31}`.
- Binding, interpolation, computed names, and `v-bind:part` are rejected.
- `root` is implicit and cannot be redeclared.
- A template declaration exports only the outer node receiving `part`.
- `part` on a `Nana*` node does not flatten or rename its internal parts.
- Alternative `v-if` branches may reuse a name. A non-repeatable name cannot
  occur twice in the same rendered branch.
- `item` and `decor` are repeatable names. Other repeated lists export the
  outer list once or use a local item part with item state.
- Part declarations are compiled into the template contract before rendering.

### Capability Inference

| Exported node | Role | Visual facets |
| --- | --- | --- |
| `Row`, `Column`, `Spacer`, `Marquee` | layout | Standard CSS layout/motion properties |
| `Box` | surface | `F M S`; standard surface properties |
| `Text`, `RichText`, `RichTextReveal` | text | `M S`; standard text properties |
| `Image` | media | `F M S`; standard media/surface properties |
| `Nana*` component root | component-root | Outer layout only; internals stay under the `nana-*` contract |
| `DisplayTrack`, `LogFeed` | host-root | Use `nana-dialogue` / `nana-history`; do not re-export an alias |

### Shared Template Vocabulary

A small reserved vocabulary supports generic skin rules:

| Shared part | Required primitive role | Meaning |
| --- | --- | --- |
| `root` | layout | Implicit outer template container |
| `surface` | surface | Primary painted surface |
| `content` | layout | Main content group |
| `item` | layout | Repeated list or collection item |
| `title` | text | Primary title text |
| `subtitle` | text | Supporting title text |
| `body` | text | Primary body text |
| `meta` | text | Secondary metadata text |
| `media` | media | Primary image, avatar, or canvas |
| `actions` | layout | Group of interactive controls |
| `decor` | decor | Non-semantic visual layer |

`decor` may be declared only on a `Box` or `Image`; that declaration gives the
node the decor role and removes content/interaction semantics.

Selectors:

- `template[part="title"]` matches the reserved shared name on any
  template.
- `template[data-template="<id>"][part="<local>"]` matches one
  template's local or shared export.
- A non-reserved name is never globally addressable.

### Versioning

- `skin.ntcss` implements the contract version selected by the package
  schema. Contract versions are never mixed in one package.
- Renaming or removing a public part, changing its role/capability, removing a
  state, or changing state meaning is breaking.
- A template's exported local part API is immutable for its canonical
  `data-template` ID. A breaking redesign requires a new template ID.
- An override must preserve every explicit public part and compatible role
  from the template it overrides. It may add parts. Removal or narrowing is
  rejected.

## 8. Extension Properties And WGSL

NanaType extension declarations use the `-nt-` namespace. NanaUI parses the
stylesheet and expands variables first; NanaType's registered parsers receive
NanaUI `ComponentValue`s and return typed `NanaStyleOp`s.

| Property | Output | Capability gate |
| --- | --- | --- |
| `-nt-frame` | Nine-slice frame resource and optional slice insets | `F` |
| `-nt-decor` | Non-semantic decoration resource and optional opacity | `D` |
| `-nt-contour` | Vector contour preset | Part granted `fill` or `border` shader capability |
| `-nt-motif` | Surface motif preset | Part granted `fill` shader capability |
| `-nt-material` | Named or package-local material program | `M` |
| `-nt-shader` | Named or package-local shader program plus attachment layer | `S` and exact layer grant |
| `-nt-motion` | Named motion preset and optional duration | Part with a declared motion channel |

Example:

```css
nana-dialogue[data-source="display"][part="box"] {
  -nt-frame: nine-slice("images/frame.png", 12px);
  -nt-material: paper;
  -nt-shader: effect("hologram") overlay;
}

nana-dialogue[part="decor"] {
  -nt-decor: image("images/ornament.png") top-right / 24px;
  -nt-shader: effect("aurora") artwork;
}
```

The exact value grammar is owned by the registered `-nt-*` property parsers.
Unknown names, invalid layers, invalid parameters, and capability violations
are compile errors with source spans.

### WGSL Attachment Layers

WGSL is part-local. A program can never attach to a scene, template, or
arbitrary private node.

| Layer or mode | Effect | Gate |
| --- | --- | --- |
| `fill` | Replaces or modulates the part's fill pixels | Part has a public fill channel and an `S` grant for `fill` |
| `border` | Replaces or modulates the part's border pixels | Part has a public border channel and an `S` grant for `border` |
| `overlay` | Composites foreground pixels above the part, clipped to the part | Part has an `S` grant for `overlay`; no pointer or accessibility output |
| `mask` | Modulates local coverage, reveal, alpha, or progress | Part has a public coverage/reveal channel and an `S` grant for `mask` |
| `artwork` | The shader owns the complete silhouette of that part | Part is explicitly declared self-drawn in its contract |

`-nt-material` is not a compositing layer. It computes the local pixels of the
part's native surface or text channel. It cannot relocate the part, change its
layout geometry, or provide hit testing.

Self-drawn `artwork` is never inferred from selecting `box`, a surface, or an
ordinary template `Box`. Contract v1 grants it by default only to `decor`.
Another public part must carry an explicit self-drawn grant in its host or
template contract before `artwork` is accepted there.

### Per-Part Shader Layer Grants

| Public parts | `fill` | `border` | `overlay` | `mask` | `artwork` |
| --- | --- | --- | --- | --- | --- |
| `backdrop` | yes | no | yes | yes | no |
| `box`, `panel`, `bubble` | yes | yes | yes | yes | no |
| `nameplate-surface`, `search-field`, `search-toggle`, `event-badge` | yes | yes | yes | yes | no |
| `tail` | yes | if border channel | yes | yes | no |
| `reply-rule`, `separator` | yes | no | yes | yes | no |
| `portrait`, `reply-avatar`, `avatar` | yes | if border/ring channel | yes | yes | no |
| `reply-name`, `reply-text`, `nameplate-text`, `title-text`, `role`, `time`, `name-text`, `event-icon`, `continue-mark` | no | no | yes | yes | no |
| `body` | no | no | yes | yes | no |
| `continue` | no | no | yes | no | no |
| `decor` | yes | if border channel | yes | yes | yes |
| Pure layout parts: `root`, `content`, `reply`, `nameplate`, `title`, `search`, `list`, `row`, `header`, `name` | no | no | no | no | no |

For surface and media parts, "if border channel" means the concrete part
contract exposes a border, outline, or ring channel. A surface-specific
program cannot silently retarget into another part.

### Shader And Resource Budgets

Per-program, per-part, and per-scene budgets are enforced in addition to the
stylesheet budgets:

1. Program limits cover source size, validated IR, call depth, parameters,
   texture bindings, and ABI.
2. Part limits cover shader-layer count, mutually exclusive layers, whether
   text/content may be covered, and whether `artwork` is granted.
3. Scene limits aggregate compiled program cost, live part instances, texture
   memory, and pass count.

Over-budget material or shader declarations fall back to the compiled CSS base
style or the functional `static_fallback`. They never hide required content.

## 9. Variables And Host Controls

Contract v1 resolves custom properties at the document root. Skins may define
aliases, override values, use fallbacks, and pass variables into standard
properties and `-nt-*` parsers. NanaUI's cascade, layer order, specificity,
source order, and `!important` rules decide the winning root variable value.
Custom-property declarations outside an unconditional `:root` rule are
rejected with a source diagnostic; element/part-local variables require a
later contract version.

Host design tokens are provided in the active style scope:

- Color: `--accent`, `--surface`, `--surface-alt`, `--surface-subtle`,
  `--border`, `--text`, `--text-muted`, `--text-on-accent`, `--name`,
  `--name-text`, `--success`, `--warning`, `--danger`,
  `--dynamic-cover-accent`, and `--sc-tier-1` through `--sc-tier-6`.
- Space and radius: `--space-xs` through `--space-xl` and `--radius-sm`
  through `--radius-lg`.
- Font roles: `--font-body`, `--font-name`, and `--font-accent`.
- Skin parameters: `--param-<id>` for every declared parameter. Numbers are
  unitless (`calc(var(--param-<id>) * 1px)`), switches are `1` or `0`, choices
  are their option id, colors and texts are CSS values.

The user's own settings (colors, sizes, fonts) are compiled as one more sheet:
the first anonymous `@layer`, with `!important` rules. Important declarations
reverse layer order, so nothing a skin writes can outrank them.

Host-computed per-row values remain host state and are exposed through
`data-*` selectors, not element-local CSS variables in contract v1. Skins may
style those states; they cannot replace the host's contrast-safe event colors.

## 10. Semantic Safety And Accessibility

Standard CSS is allowed by default within NanaUI coverage and the budgets.
NanaType rejects or clamps only declarations that would break semantic
ownership:

- CSS cannot insert, replace, remove, reorder in accessibility order, or
  rewrite text. `content`, generated text, and generated-box pseudo-elements
  (`::before`, `::after`) are forbidden on public skin parts. Contract v1
  rejects all pseudo-elements, including control-drawing pseudo-elements;
  dedicated public parts must be used instead.
- Required parts and parts carrying text, input, button semantics, event
  amounts, focus, or playback state cannot be removed by `display:none`,
  `visibility:hidden`, zero opacity, clipping, transforms, or equivalent
  declarations.
- Purely decorative leaves may be hidden. Contract v1 marks these as
  hideable: dialogue `backdrop`, `reply-rule`, `portrait`, `tail`, `decor`;
  history `avatar`, `reply-rule`, `reply-avatar`, `event-icon`, `separator`,
  `decor`. The host safety gate runs after stylesheet matching.
- Surface-only parts that contain no protected descendant may be made
  transparent. Required wrappers cannot be hidden merely because their
  background is transparent.
- Skins cannot change pointer-event policy, focusability, tab order,
  accessibility role/name, input selection/caret behavior, live-region
  behavior, scroll ownership, or host gesture arbitration.
- Focus indicators must remain visible. Rules that remove or make focus
  indication indistinguishable are rejected or clamped by the host.
- Security-sensitive standard properties such as `position`, `z-index`,
  transforms, clipping, and opacity are valid declarations, but the runtime
  preserves a readable and hittable protected region.
- CSS cannot create or remove template branches, change `v-if`/`v-for`, move a
  node into a different component contract, or redefine `part` exports.
- Standard properties may rearrange visual order inside a public layout part,
  but do not change semantic/accessibility order.
- Host-supplied `data-visible` and `data-reduced-motion` are final gates. CSS
  cannot make a suppressed part appear or force motion when the host reports
  reduced motion.

## 11. Host, Template, And Skin Responsibilities

| Owner | Owns | Never delegates |
| --- | --- | --- |
| Host renderer | Stable `PartTree`, required parts, truth of states, accessibility, focus, hit areas, content, overflow/paging, scrolling, selection/caret, platform contrast, safe clamps, GPU fallback | Content, interaction semantics, state truth |
| Template compiler/runtime | Scene structure, bindings, conditional branches, template content, explicit `part` exports, private wrapper layout | Host part semantics or component internals |
| `nanatype-style` | Part registry, selector adapter, `-nt-*` parsing, resource closure, contract validation, compiled style results | A second CSS parser or duplicate standard-property implementation |
| `nana-ui-css` | CSS syntax, variables, cascade, conditionals, keyframes, standard properties, source diagnostics | NanaType part semantics or template structure |
| Skin author | Declarations on public parts, package-local resource references, local variables, frames, decor, materials, shader layers within grants | Content, accessibility, focus, input behavior, template structure |

## 12. Migration Mapping

The former TOML visual model maps as below. Drawing has one path, `skin.ntcss`.
`[skin.kit]`, `[components.*]`, every `decor` and `shader_effects` under
`[dialogue]` and `[history]`, and `[history.separator]` are load errors.

So are the former colors, sizes, spacing, borders and materials of
`[dialogue]` and `[history]`. The host still needs some of them as plain values,
for text contrast, event-row colors, personalization defaults and window layout:
`crates/skin/src/look.rs` reads them back out of the resolved style. The manifest
keeps what a stylesheet can't express, such as the region, the name plate's
anchor and the arrangement of event rows.

| Current source | Target |
| --- | --- |
| `[skin.kit]`, `[components.*]`, old standalone component stylesheet | `skin.ntcss` rules using `nana-*[part="..."]` |
| `[design_system.palette]`, spacing, shadows, typography, surface roles | Variables and base rules in `skin.ntcss`; templates keep consuming public variables |
| `[fonts]` visual roles | Functional font resources stay in TOML; `skin.ntcss` names roles and applies typography |
| `[dialogue] region`, `overscan`, `padding`, `background` | `nana-dialogue` `root`, `content`, `backdrop`, and `box` rules |
| `[dialogue] overflow`, `overflow_auto_ms` | Host behavior plus `data-overflow` / `data-overflowing`; visual rules stay in `skin.ntcss` |
| `[dialogue.responsive]` | Standard `@media`/`@container` and host state selectors such as `data-orientation`, `data-single-line`, and size classes |
| `[dialogue.box]` | `nana-dialogue[part="box"]`: standard surface properties, `-nt-frame`, `-nt-material`, `-nt-shader`, `-nt-decor` |
| `[dialogue.text]` | `nana-dialogue[part="body"]` standard text properties and `-nt-material` / `-nt-shader` |
| `[dialogue.reveal]` pacing | Functional playback timing remains outside visuals; entrance/exit/light/scramble visuals become NanaUI motion and allowed body shader/material declarations |
| `[dialogue.nameplate]` and typography | `nameplate`, `nameplate-surface`, `nameplate-text`, and documented variables |
| `[dialogue.portrait]` | `nana-dialogue[part="portrait"]` media properties and states |
| `[dialogue.tail]`, `[dialogue.continue]` | `tail`, `continue`, and `continue-mark`; glyph content moves to host/template content |
| `[dialogue.reply]`, `[history.reply]` | `reply`, `reply-rule`, `reply-avatar`, `reply-name`, and `reply-text` |
| `[dialogue.decor]`, `[history.decor]` | `-nt-decor` on an allowed owner or explicit template-exported decor part |
| `[dialogue.sweep]`, `[dialogue.shader_effects]` | `-nt-shader` on `box`, `backdrop`, or `decor` with the correct layer |
| `[history]` geometry, gap, padding, alignment | Standard layout declarations on `root`, `panel`, `list`, and `row` |
| `[history]` grouping, fade, time formatting, name formatting, show flags | Functional host behavior; states such as `data-follows` and `data-has-*` expose the result |
| `[history.avatar]`, name, time, text, bubble | Corresponding `nana-history` parts and standard CSS plus allowed `-nt-*` facets |
| `[history.panel]`, `[history.title]` | `panel`, `title`, and `title-text`; title content moves to template content |
| `[history.chat]` | Rules qualified by `[data-source="chat"]` |
| `[history.event]`, gift/super-chat/member tables, badge | Rules qualified by `[data-source="event"]`, and `[data-event]` for one kind; the platform's own colour is painted by the host where `price_color` asks |
| `[history.entrance]`, `[history.separator]`, `[history.recede]` | NanaUI transitions/animations plus the documented entrance state, `separator` rules, and row variables |
| `[shaders.*]`, `[materials.*]`, `[pipelines.*]` program definitions | Functional declarations remain; placement, layer, and visual parameters move to `-nt-shader` / `-nt-material` |
| `history.title.text`, `continue.glyph`, `event.icon` | Host/template content or a template-exported part. CSS cannot recreate semantic content |
| `decor.text` used as a short ornamental glyph | `-nt-decor: decor(..., text("..."))`; non-semantic decoration only and bounded by the ornament contract |

## 13. Phase 3 And Phase 4 Gates

Phase 3 must freeze:

1. One part registry containing the 12 Skin Kit components, `nana-dialogue`,
   `nana-history`, and template-exported contracts.
2. The state tables above and the host code that emits every state.
3. The `[part="name"]` selector and the `PartSelectorAdapter` seam;
   contract v1 must reject `::part()`.
4. NanaUI-owned parsing, cascade, variables, at-rules, standard properties,
   animations, and diagnostics. NanaType must not reintroduce a parallel CSS
   parser or a reduced standard-property whitelist.
5. `-nt-*` parsers, capability checks, WGSL layer grants, resource closure,
   budgets, and static fallback resolution.
6. Static template `part` extraction, shared-name validation, duplicate checks,
   and override compatibility.
7. Diagnostics for unknown/private parts, invalid states, forbidden content
   generation, unsafe hiding, external resources, invalid layers, and
   over-budget styles.

Phase 4 must render:

1. Stable `PartTree` instances independent of skin CSS, including mixed rows,
   event kinds, replies, search, dialogue writing modes, and measure classes.
2. Standard NanaUI style operations and NanaType extension operations through
   one compiled/style-resolution path.
3. Package-local frames, decor, materials, and shaders with layer gating,
   caching, fallback, and scene/part budgets.
4. Post-style host safety gates for required content, accessibility, focus,
   input behavior, hit regions, reduced motion, and visibility.
5. Accessibility, keyboard, IME, truncation, overflow, contrast,
   reduced-motion, and GPU-fallback tests across every public part.

The TOML painting of components, decor, shader lists and separators, the
standalone component stylesheet path and the reference values of `skin.toml` are
removed.
