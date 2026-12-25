[简体中文](../skins.md) · [English](skins.md) · [日本語](../ja/skins.md)

# Skin format

> **Purpose:** Create skin and sound packages with `package.toml`, `skin.ntcss`, optional functional TOML, assets, materials, and part-local WGSL effects.
>
> **On this page:** [Package identity](#package-identity-and-shared-resources) · [Built-in skins](#built-in-skins) · [Sound packs](#sound-packs) · [Skin schema](#manifest) · [Validation](#validation-rules)


A skin is one capability in the unified package system.

Every directory package declares its identity, version, capabilities and dependencies in `package.toml`. Visuals live exclusively in `skin.ntcss`; the optional `skin.toml` contains package-level functional configuration only. Images, shaders, fonts, sounds and license files remain package-local.

The compressed distribution format is `.ntpkg`; the old `.ntskin` format is no longer supported. **Settings › Plugins & packages** manages every package; the Skins page lists only packages that provide the skin capability.

The framework defaults are transparent and frameless, with the system font, black body text and no motion — they carry no particular skin design.

All 28 built-in skins declare their own look; Halo is just an ordinary package that the app selects by default.

To inherit from another skin with `base` in the package manifest, you must also declare an exact-version dependency on it.

Tables merge layer by layer, arrays are replaced whole, and `decor = []` clears decorations.

Package identity, name and tags are never inherited from the parent.

## Package identity and shared resources

```toml
# package.toml
format = 1
schema = 6
id = "my.sakura"
version = "1.0.0"
capabilities = ["skin"]          # any combination of skin, resources, template, script, sounds
name = { zh-CN = "樱", en-US = "Sakura" }
author = "你的名字"
license = "CC-BY-4.0"
base = "nanatype.halo"           # optional; inherits configuration only

[dependencies]
"nanatype.halo" = "2.1.0"
"my.shared" = "1.0.0"
```

`package.toml` is parsed strictly: unknown keys stop the package from loading. Declared capabilities must match the contents — `skin` needs `skin.ntcss` (plus optional functional `skin.toml`), `script` executes `<script setup>` modules in-process via QuickJS-NG + Wasmtime alongside `[script]` declarations, `template` needs `templates/*.vue`, `sounds` needs `sounds/sounds.toml`, and `resources` must carry resource files. TOML never contains colours, typography, component styles, dialogue/history geometry, or WGSL layer placement. Files inside a package use relative paths; cross-package references look like `pkg:my.shared/images/paper.png`. Common fonts are still referenced as `builtin:fonts/LXGWWenKai-Regular.ttf`. Only the declared dependency closure is visible; missing dependencies, version mismatches, conflicts, cycles and paths that escape the package all stop it from loading. Inherited relative resources keep the namespace of the parent package they came from.

Exports carry the full set of dependencies and license files, with dependencies stored under `dependencies/<package ID>/`; within one dependency closure each ID is pinned to a single exact version. Referencing another package's resources never runs that package's scripts. See [Plugin interface](plugins.md) for details.

The general UI uses NanaUI's own neutral palette; pick Follow system, Light or Dark under **Settings › General › Appearance**.

Only the display box, the history window and the input editing area follow the skin; thumbnails, samples and swatches in the skin picker keep the skin's look too.

The input window's toolbar, status bar and chat panel all use the general palette. `chrome` supplies the content accent, inline tag background and text contrast color; it does not change the app's interface.

## Built-in skins

Each entry below is a separate skin package living in `crates/skin/builtin/<ID without the nanatype. prefix>/`; its manifest, styling and assets ship with the package.

The built-in skins are not compiled into the executable. They ship as a folder of the package: `runtime/resources/skins/` on Windows and Linux, `NanaType.app/Contents/Resources/skins/` on macOS, so changing one skin updates only its own files; the fonts they name are in `fonts/` beside it (see [fonts.md](fonts.md)). The package scripts copy `crates/skin/builtin`, leaving out SVG masters and dotfiles. A development build (`cargo run`, tests) reads `crates/skin/builtin` in the source tree; `NANATYPE_BUILTIN_SKINS` names another folder. The folder is read-only: it is read once at startup, not watched, and nothing is installed into or removed from it; your own skins go in the user skin folder. The default skin, Halo, also has a copy in the executable and cannot be deleted: with its folder or the whole `skins/` gone the program still starts and Halo is still there. Any other built-in skin whose folder is deleted simply leaves the library; reinstalling brings it back.

**Settings › Look & Playback › Skins & components** lists the whole skin and the components in use on the left; the right side edits the one you select, and the preview follows it.

- **Whole skin**: **Colours & font** holds the body font family, the base palette (text, accent, surface and secondary colors), params and presets, and reaches every component that follows the skin; **Effects** holds its motion. The preview draws the display box, the Now Playing card and the history together, and **Change skin** opens the skin library.
- **One component**: **Template** picks its template and that template's parameters, and for the display also overflow, auto page turn and name plate visibility. **Look** follows the whole skin or gives the component a skin of its own, and sets font size and line height, plus name plate scale and box ornament scale for the display. **Window** holds locking, always on top, size, vertical text and so on. A component that follows the whole skin has no colors or font of its own; one that wears its own skin edits that skin's colors, font and params right in its **Look**.

Changes to templates, looks and effects show only in the preview first. A bar at the bottom counts them: **Apply to stream** saves them all at once, and **Discard** or closing Settings drops them. Window visibility, OBS output, everything under **Window** and reloading on file changes take effect immediately. When you change the whole skin, a component the new skin cannot draw keeps the skin it had, as its own. Controls start at the skin's defaults, and setting one back to its default follows the skin again; the reset icon button does that for a group and also has to be applied. Personal settings never modify the skin's files.

The two icons on each row under **In use** control its desktop window and its Spout2 / Syphon output, and **Add component** lists what can be added by purpose. The input window is not a component; its visibility and always-on-top switches live under **Settings › General**.

Once the display box and history window are unlocked, you can drag any edge or corner to resize them independently; text keeps its size and rewraps.

Windows can be 160–8192 × 96–8192 logical pixels, font size 8–200 px and line height 1–3×.

A very short history window folds away its title and tightens vertical padding to leave room for messages.

| id | Name | Tags | Highlights |
|---|---|---|---|
| `nanatype.machine_learning` | Machine Learning | minimal, game | Graphite ground, cool white text and a faint violet node network; characters compute rapidly before locking in, and whole lines dissolve as random glyph noise; widgets are figures from a training run: a network lighting up layer by layer beside the clock, a countdown descending its contour lines |
| `nanatype.crayon` | Crayon | cute, elegant | Off-white drawing paper, soft crayon colors and little flower doodles, dark colored-pencil text; static GPU material; widgets carry crayon drawings cut out and stuck on, and the countdown is a rainbow being rubbed out |
| `nanatype.halo` | Halo | classic, minimal | The default. A frosted white capsule with two sky-blue ones glowing through it from behind; the countdown is a capsule running empty |
| `nanatype.sonnet` | Sonnet | elegant, minimal | Transparent verse subtitles in WenKai for Chinese and a script face for Latin; each glyph glints gold with spark filaments, and the whole line turns to light dust together; widgets have no panel, their digits and gifts gather out of light and scatter the same way, and the countdown is a poem written line by line |
| `nanatype.love_letter` | Love Letter | cute, elegant | Ivory deckle-edged stationery with ruled lines and chain marks, a burgundy wax seal and a script "From" signature; WenKai strokes are written in stroke order, staggered, and the line melts away together; see the [Love Letter notes](../love-letter.md) |
| `nanatype.night` | Night | classic | A neon tube sign: aubergine-black ground, magenta tubes and clips, the name a lit-up stretch of tubing; the tubes flicker twice on a new line |
| `nanatype.parchment` | Parchment | classic, elegant | Vellum, a double pressed rule, acanthus scrolls in the corners, a leather name tab with an inlaid gold line, serif type; widgets are cut from the same sheet with nothing added |
| `nanatype.adv` | ADV Classic | game | A 1280-wide cinema letterbox: transparent at the top fading to deep black, a thin white rule, the name in white serif with a short underline; widgets fade in from the picture to black, and the countdown is a film leader |
| `nanatype.rpg` | RPG Window | game, retro | A royal-blue enamel window with a triple bevel, a separate little nameplate window and pixel type; a crystal bounces while waiting; the countdown is a large crystal going dark from the top |
| `nanatype.vanilla` | Vanilla | streaming, minimal | Swiss editorial layout: warm white square-cornered paper, a dark vanilla-pod rule and a column-style name |
| `nanatype.bubble` | Bubble | streaming, cute | Candy sticker: pale pink ground, a thick deep-plum outline, an offset pink shadow, a candy capsule nameplate and a bouncy heart; the widgets are a chat, and the countdown fills with incoming messages |
| `nanatype.subtitle` | Subtitle | streaming, minimal | Frameless, centered white text with a heavy outline; the name is gold outlined text with no plate |
| `nanatype.livechat` | Live Chat | streaming | Round avatar, plain-text name, rounded comment bubble and a LIVE badge; the countdown is the on-air ring round an avatar, gifts are combo banners and the goal is a player’s seek bar |
| `nanatype.comic` | Comic | game, cute | Black-and-white print plus process yellow: variable-weight ink lines, a pointed tail, halftone in two corners, speed lines and a tilted yellow caption box; the widgets are slanted panels with sound words breaking out |
| `nanatype.terminal` | Terminal | retro, minimal | Amber phosphor screen, a title-bar path and busy indicator, very faint scanlines, a hollow cursor; the widgets are programs with a window behind, and the countdown frees memory cell by cell |
| `nanatype.pixel` | Pocket Pixel | game, retro | Four shades of green, a stepped frame with pixel grooves, pixel type; the clock shows falling blocks and the countdown a trail of blocks that gets shorter |
| `nanatype.sakura` | Sakura | cute | Pink frosted glass that thickens towards the text, with no tail; a blossoming branch lies over the top-right rim, a few petals fall outside the box, and a small blossom leads into the name; the countdown is a flower losing its petals |
| `nanatype.ink` | Ink Wash | elegant | Blank raw xuan paper with pale far hills and a single dry-brush stroke along the bottom, ink bamboo growing past the edge, a vermilion seal and regular-script type |
| `nanatype.echo_vanilla` | Echo-Live Vanilla | streaming, minimal | Recreates the original Echo-Live: white ground, a gray rule at the top, a top-right triangle, a name tab sticking out on the left, a menu bar at the bottom |
| `nanatype.echo_glass` | Echo-Live Glass | streaming | Recreates Echo-Live Glass: a black gradient rising from the bottom, white text with a black outline, the menu bar on the right |
| `nanatype.echo_bubble` | Echo-Live Bubble | streaming, cute | Recreates Echo-Live Bubble: a white rounded box, a thick gray border and a hard bottom-right drop shadow |
| `nanatype.echo_void` | Echo-Live Void | streaming, minimal | Recreates Echo-Live Void: fully transparent, just black text and a gray menu bar |
| `nanatype.gothic` | Rose Gothic | streaming, elegant | Broken glass and a Gothic rose: a dark pane with cut corners, red and violet facets, and a glass rose with its briar breaking out of the top-right corner; its petals come away as the countdown runs |
| `nanatype.celestial` | Celestial | streaming, elegant | A starry ground with a great disc rising from the bottom-right corner: a magic circle behind, gold star trails in front, turning slowly in opposite directions |
| `nanatype.forest` | Forest Sprite | streaming, cute | A plant notebook: a slim sage-green mount, a washi-tape nameplate and a fern frond reaching over the top edge; the goal is a ruler that grows grass |
| `nanatype.tidal` | Tidal Aquarium | streaming, elegant | A tank seen from the side: jellyfish drifting in the distance, light on the floor and a pearl nameplate |
| `nanatype.lantern` | Vermilion Lantern | streaming, elegant | Black lacquer with a flat vermilion edge and gilt lines; two lanterns hang outside the frame; the widgets use only lozenges, circles and rays, and the countdown is a round window going dark pane by pane |
| `nanatype.citrus` | Citrus Soda | streaming, cute | A slant-cut soda label on mint halftone, a lemon slice bleeding off the corner and a tilted sticker nameplate; the countdown is a glass of soda going down |

![Built-in skins](../skins-preview.png)

Stream widgets carry each skin’s material, outline and progress bar rather than repeated ornaments. A few skins put their theme into the one widget it suits: Comic, for one, uses focus lines for the countdown. Vermilion Lantern, Celestial, Tidal Aquarium, Love Letter, Ink Wash, Night, Vanilla, Halo, Sakura, Forest Sprite, Rose Gothic, Parchment, Citrus Soda, Bubble, Comic, RPG Window, Terminal, Pocket Pixel, ADV Classic, Live Chat, Crayon, Sonnet and Machine Learning bring their own templates for some widgets; these apply automatically with the skin and take the same parameters as the built-in ones. `Subtitle` and `Echo-Live Void` only cover dialogue and history, and ADV has no song queue, Super Chat board, supporter list or to-do list.

![Widgets of the built-in skins](../skins-widgets-preview.webp)

The preview card at the top of the skin library (**Settings › Look & Playback › Skins & components › Whole skin › Change skin**) draws the selected skin live with sample lines (including personalization).

Clicking a skin previews it without switching; **Use** goes back to the page, where applying puts it on stream (copy, export and other actions are in the "⋯" menu at the end of the row); tags and Light / Dark filter the list.

Ink Wash keeps its openly licensed ink-bamboo artwork, the procedural prints carry matching static fallbacks, and complex branches and scrolls use original transparent textures; use **Duplicate to edit** if you want to rework them.

Thumbnails use the same static decorations, tails and surface drawing as the display box, with room left for decorations and shadows that extend outside; skins without a continue indicator show no placeholder dot.


The history window carries over the display box's nameplate, rules and typography: paper themes use static fibers, double rules or a vermilion seal; the six new themes each keep their burgundy binding, star tracks, binding holes, glass waterline, vermilion stamp and mint paper layers.

History decorations stay static and never run the display box's animation.

Name plates and placeholder avatars for both the streamer and viewers follow the same skin palette; real avatars keep their original image.

Pocket Pixel and RPG Window use font sizes that are integer multiples of 12px for body text, names, times and quotes; Subtitle shows no avatars.

To regenerate the display / history comparison images for every skin, and check long nicknames, multi-line text, reply quotes and line spacing at the default width and in a 300px narrow window:

```powershell
cargo build -p nanatype --example snapshots
$env:NANATYPE_THEME_SNAPSHOTS_ONLY='1'
$env:NANATYPE_SNAPSHOT_VIEWS='display,history'
$env:NANATYPE_SNAPSHOT_TRANSPARENT='1'
& target/debug/examples/snapshots.exe target/history-style-fixed all zh-CN
```

The [real-time motion preview](../skins-motion.webp) of the six new themes shows the jellyfish swimming at a tilt, leaves bending, lanterns swaying gently, star tracks and gilded edges catching light, and bubbles rising behind the citrus slice. Text, nameplates and frames stay put; amplitudes, periods and how to inspect frame by frame are in the [design notes](../skin-art-direction.md).

Ink Wash overlays a detail of the ink bamboo from Zheng Xie's [Bamboo and Poem](https://www.metmuseum.org/art/collection/search/52946), an open-access image from The Metropolitan Museum of Art (Public Domain). It was only cropped and had the paper background removed — no lines were redrawn or recolored; the source and processing record ship with the skin in `ink/ART-LICENSE.txt`.

### Echo-Live design source

The `echo_vanilla`, `echo_glass`, `echo_bubble` and `echo_void` skins are designed after [sheep-realms/Echo-Live](https://github.com/sheep-realms/Echo-Live), by Sheep-realms and the project's contributors.

NanaType implements and adapts these styles in its own TOML skin format.

The original project is GPL-3.0-or-later; see its [license and statement](https://github.com/sheep-realms/Echo-Live/blob/master/copyright.md).

The CC0-1.0 declaration in the local manifests covers only NanaType's own contributions.

## Sound packs

A sound pack is a package that declares `capabilities = ["sounds"]` and has a `sounds.toml` at its root, with the same contents as a skin's `[sounds]` table:

```toml
[sounds]
open = "sounds/open.ogg"
[sounds.typing]
files = ["sounds/key-1.wav", "sounds/key-2.wav"]
volume = 0.5
max_voices = 1                    # optional, default 1; older voices fade out when exceeded (0 = unlimited)
fade_out_ms = 15                  # optional, default 15; soft fade-out duration in milliseconds
[sounds.keys] # optional; input keystrokes fall back to sounds.typing when omitted
files = ["sounds/key-1.wav", "sounds/key-2.wav"]
enter = "sounds/enter.wav"
backspace = "sounds/backspace.wav"
volume = 1.0
pitch_jitter = 0.03
backspace_pitch = 1.0
max_voices = 2                    # optional, default 2
fade_out_ms = 20                  # optional, default 20
[sounds.se]
coin = "sounds/coin.ogg"
```

Once you pick it under **Settings › Look & Playback › Sound & Typing › Sound pack**: if the pack defines `typing`, it replaces the skin's typing sound and its rhythm (`every_n`, `skip_punct` and so on); if it defines `keys`, it replaces the input window's keystroke sounds (omitting `keys` reuses the pack's `typing.files`); if it defines `open` or `advance`, it replaces those sounds. `se` overrides or adds entries by name; the skin's other named sounds remain, so `[se=…]` markup written for the skin still plays.

Referenced files must be inside the pack (or in a dependency, `pkg:<package ID>/<path>`); if any is missing, the whole pack is rejected.

If the selected sound pack is deleted, fails to load or isn't visible in the current build, the skin's own sounds are used for now with a one-time notice, and the setting is left as it is. A sound pack can live in the same package as a skin (`capabilities = ["skin", "sounds"]`).

## General layout of the history window

`history.group_speakers` controls whether consecutive messages from the same speaker share a name row. The padding of the list is written on `nana-history[part="list"]`, the margin of the panel on `[part="panel"]` and the horizontal padding of each row on `[part="row"]`. `history.column_inset` is extra width reserved beside the body column. Avatar size and `history.text.size` are set by the skin and overridden by the user's personalization as usual; nothing is rewritten based on a skin ID.

New messages enter according to `history.entrance`: `slide_up` rises, `fade` fades in, `slide_left` / `slide_right` come in from the left / right, `drop` falls from above, `pop` grows out of its lower corner, `stamp` lands from slightly larger, `unfold` opens downwards from its top edge, and `tilt` is set down at an angle and straightened; `none` makes them just appear. `history.entrance_ms` is how long that takes (220 by default) and `history.entrance_ease` the curve: `smooth` (quick out, soft landing), `gentle` (slow at both ends), `overshoot` (a little past its place and back) or `linear`. Every built-in skin picks the entrance and pace that suit its theme. With reduced motion only the fade remains.

`history.name_format` changes how a name is written (`"【{name}】"`, `"> {name}"`); names on event cards stay as they are. `history.align = "center"` centres names and lines, for subtitle- or verse-like skins without avatars. `nana-history[part="separator"]` in the stylesheet rules a line between two speakers, for log-style layouts without bubbles. `[history.recede]` lets older messages step back one by one while the newest stays opaque; a search shows them all at full strength.

Messages already on screen move to their new positions over the same time (on the `smooth` curve when the entrance overshoots): the list moves up as a whole when a new message pushes it, and when the oldest message leaves because of the display limit, the ones below fill the gap.

The framework default is `none`; every built-in skin turns entrance on.

With reduced motion, messages land in place immediately.

Gifts, Super Chats and memberships are event rows. A skin dresses them in `[history.event]` (a card, a strip or a bubble; an icon, an amount pill, the platform's price colour), with `gift`, `super_chat` and `member` overriding it field by field. A field nobody wrote falls back to the message row, so a skin without the table shows events as chat. All built-in skins have their own event looks.

## Manifest

`skin.toml` declares behaviour only: fonts, pacing, sounds, programs and parameters, plus the host layout a stylesheet can't express (the dialogue region, the name plate's anchor, how event rows are arranged and so on). Colors, sizes, spacing, borders, radii, shadows, outlines, materials and nine-slices are written in `skin.ntcss`, their only source: when the host works out text contrast, the colors of event rows and the amount pill, window layout and the starting colors in Settings, it reads the resolved stylesheet too. In the stylesheet, event rows are `[data-source="event"]` and single kinds `[data-event="gift"]` and so on. The platform's `price_color` stands above both, except when only `[history.event]` asks for it and the rule of that kind changes the same color.

These forms are removed. A manifest that contains one is rejected; write them in `skin.ntcss`:

| Former field | Now |
|---|---|
| `[skin.kit]`, `[components.*]` | `nana-*[part="..."]` rules; having a rule is what provides the component |
| `[[dialogue.decor]]` (also `decor` in responsive layouts) | `-nt-decor: decor(...)` on `nana-dialogue[data-layer="above"][part="decor"]` or `"below"`, inside `@media` when it depends on the window size |
| `[[history.decor]]` | `-nt-decor` on `nana-history[data-layer="above"][part="decor"]` |
| `dialogue.shader_effects` (also in responsive layouts) | `-nt-shader: effect("...") <target>` |
| `[history.separator]` | `nana-history[part="separator"]` |
| `[dialogue.box]`, `dialogue.padding`, `[dialogue.text]` | `box`, `content` and `body` of `nana-dialogue` |
| Colors, size, padding, borders, outline and so on of `[dialogue.nameplate]` | `nameplate-surface` and `nameplate-text` |
| `size`, `offset`, `radius` of `[dialogue.portrait]`; `color`, `size` of `[dialogue.continue]` | `width`, `height`, `left`, `bottom` and so on of `portrait`; `continue` |
| `[history.bubble]`, `history.panel`, `history.name_plate`, `[history.text]` | `bubble`, `panel`, `name-surface` and `body` of `nana-history` |
| `history.padding`, `margin`, `row_padding`, `gap` | `padding` of `list`, `margin` of `panel`, `padding` of `row`, `row-gap` of `list` |
| `history.name_*`, `history.time_*`, the look of `avatar` and `title` | `name-text`, `time`, `avatar`, `title`, `title-text` |
| `size`, `color`, `opacity` of `[dialogue.reply]` and `[history.reply]` | `reply-text` |
| Colors, borders, radii, padding and `badge = { … }` of `[history.event]` and its kinds | `bubble`, `body`, `name-text`, `event-icon` and `event-badge` under `[data-source="event"]` or `[data-event="…"]`; `badge = true` says whether the pill is shown |

```toml
[meta]                           # these identity fields actually live at the root of package.toml; listed here as a field index
id = "my.sakura"                  # a-z 0-9 . - _, up to 64
version = "1.0.0"
min_app = "0.1.0"                 # minimum NanaType version required
base = "nanatype.halo"            # optional: the skin to inherit from
name = { zh-CN = "樱", en-US = "Sakura", ja-JP = "さくら" }
description = { zh-CN = "粉色樱花", en-US = "Pink blossoms" }   # one-line description in the picker (optional)
author = "你的名字"
license = "CC-BY-4.0"
preview = "preview.png"
tags = ["cute", "streaming"]      # picker categories: classic streaming game retro cute elegant minimal

[design_system.palette]           # content colors; does not affect Settings, the toolbar or other general UI
appearance = "light"              # light | dark, the skin picker's light/dark category
accent = "#e86a92"                # accent for decorations, quoted nicknames, inline tags and so on
surface = "#ffffff"               # background reference for inline markup in the editor
text = "#3a2230"                  # candidate color for the content text's contrast outline

[fonts.body]                      # dialogue font; name (nameplate) and accent (decorative text) work the same way
file = "fonts/LXGWWenKai.ttf"     # font shipped with the skin (optional)
families = ["LXGW WenKai", "Microsoft YaHei UI", "PingFang SC"]   # the first installed one wins, in order
weight = 500

[dialogue]
region = [760, 150]               # dialogue region (logical pixels)
overscan = 18                     # transparent margin all round, so jitter / outlines aren't clipped
background = "images/bg.png"      # optional
overflow = "scroll"               # long text: clip cuts off / scroll follows (default) / page waits when full, then clears
                                  # / ticker never wraps: the line slides along as typing reaches the box's end (down a column in vertical text); explicit breaks still scroll up
overflow_auto_ms = 1500           # in page mode, wait this long before turning a full page; omit to wait for the continue key

[dialogue.tail]                   # optional: speech-bubble tail, reuses the box's fill and border automatically
side = "bottom"                   # top | right | bottom | left
at = 0.15                         # where the tail's root sits along that side (0–1)
width = 34                        # root width
length = 24                       # how far it sticks out of the box
lean = -10                        # offset of the tip along the side
shadow = true                     # copy the box's hard shadow (outer shadow with blur = 0) onto the tail
# color = "#ffe6ef"               # fill, defaults to the box color

[dialogue.nameplate]
anchor = "top_left"               # this point of the nameplate lines up with the same-named point of the box
offset = [16, -12]                # then offset; negative values sit on the border
rotate = -3

[dialogue.portrait]               # character art / avatar
visible = true
side = "left"
image = "images/portrait.png"
variants = { smile = "images/portrait-smile.png", angry = "images/portrait-angry.png" }

[dialogue.continue]               # indicator shown while waiting to continue
glyph = "▼"
image = "images/continue.png"     # optional: use an image instead of a character
frames = 1                        # frame count if the image is a horizontal sprite strip
fps = 8
image_size = [22, 22]
anchor = "bottom_right"
offset = [-14, -8]
motion = "bob"                    # bob | blink | pulse (scale) | none
period_s = 0.83                   # one motion cycle
bob_px = 3
# not shown when glyph = "" and there is no image

[dialogue.reveal]                 # typing rhythm
base_ms = 50                      # per Latin character
cjk_factor = 2.0                  # how many beats one CJK character counts as
space_ms = 50                     # per space
punct = { comma_ms = 120, stop_ms = 260, ellipsis_ms = 300 }
entrance = { kind = "fade", ms = 140 }   # none | fade | pop | slide_up

[history]                         # history window (live-chat style)
width = 420
height = 560
avatar = { shape = "circle" }
entrance = "slide_up"             # none | slide_up | fade | slide_left | slide_right | drop | pop | stamp | unfold | tilt
entrance_ms = 220                 # how long the entrance takes (ms, 0–2000); rows on screen make room over the same time
entrance_ease = "smooth"          # smooth | gentle | overshoot | linear
name_format = "【{name}】"        # how names are written; must contain {name}, at most 32 characters
align = "start"                   # start | center (name and line centred; not for the inline layout)
layout = "stack"                  # stack: name and time above the bubble | inline: name, line and time on one row (chat-log style)
                                  # in stack, consecutive messages from the same person within 2 minutes merge: only the first shows avatar, name and time
name_width = 96                   # name column width for inline; shrinks in narrow windows to keep room for text and @ tags
time_seconds = false              # true shows HH:MM:SS
hide_latest = false               # true: the line still showing in the display box stays out of history for now (Settings › History can override)
title = { text = "HISTORY" }

[history.recede]                  # older messages step back one by one (optional)
step = 0.12                       # opacity lost per row above the newest
floor = 0.4                       # lowest opacity

[history.chat]                    # live chat rows (appear once Settings › History › Live chat is on)
text_scale = 0.88                 # chat text size relative to history.text
bubble_opacity = 0.7              # opacity of the whole chat bubble backing (including gradient, border, shadow and nine-slice image); text stays opaque

[history.event]                   # gift, Super Chat and membership rows; without this table an event row looks exactly like a chat row
layout = "card"                   # bubble: laid out like a message (default) | card: one card across the row with the avatar, name and amount inside | notice: a strip across the row without an avatar, name and text on one line
icon = "✿"                        # a mark before the text, at most 8 characters, set in fonts.accent
price_color = "none"              # where the platform's colour for the amount (a Super Chat's price band) goes: none | fill (the whole surface; text turns black or white) | border | badge (the amount pill only)
opacity = 1.0                     # opacity of the surface; 1 with a surface of its own, else history.chat.bubble_opacity
text_scale = 0.88                 # defaults to history.chat.text_scale
badge = true                      # show the amount pill (¥30); without badge, and unless price_color is badge, no pill is drawn and a Super Chat keeps its amount at the start of its text

[history.event.super_chat]        # per-kind overrides: gift, super_chat (paid messages) and member (memberships)
price_color = "badge"             # the same fields as [history.event], overriding one by one; a field left out comes from [history.event], and failing that from the message row

[history.event.member]
icon = "★"

[history.reply]                   # for lines replying to chat, a one-line quote above the bubble: avatar · nickname: original (in inline layout, above the whole row, aligned with the text column)
visible = true


[dialogue.reply]                  # reply quote on the dialogue box, same fields as [history.reply]
visible = true                    # users can also turn it off in the Chat panel settings

[mention]                         # [at=…] in a line: a tag with avatar and nickname, consistent across input box, dialogue box and history
fill = "accent"                   # tag background, accepts color roles; darkened automatically if contrast with text_color is below 4.5:1
text_color = "#ffffff"            # always used as is; the line's shadow or glow isn't drawn under the tag
scale = 0.82                      # font size relative to the surrounding text
avatar = true                     # show the avatar before the nickname

[sounds]
typing = { files = ["sounds/key1.ogg", "sounds/key2.ogg"], volume = 0.6, pitch_jitter = 0.05, every_n = 1, min_interval_ms = 30, skip_punct = true, max_voices = 1, fade_out_ms = 15 }   # skip_punct: punctuation is silent; max_voices/fade_out_ms: anti-overlap cap & fade-out ms
open = "sounds/open.ogg"          # a line begins
advance = "sounds/advance.ogg"    # continue is pressed
se = { coin = "se/coin.ogg", boom = "se/boom.wav" }   # [se=coin]

[effects]                         # default amplitudes for per-character effects
shake_px = 1.6
shake_hz = 14                     # shake frequency
wave_px = 3
wave_period_s = 1.2               # seconds per wave cycle
jump_px = 6
jump_period_s = 0.9               # seconds per jump cycle
rainbow_period_s = 2.4
screen_shake_px = 6
contrast_guard = 3.0              # add a 1.5px outline when colored text contrasts less than 3:1 with the box color (0 = off)
```

The stylesheet that goes with it:

```css
/* the box */
nana-dialogue[part="box"] {
  background: linear-gradient(160deg, #ffffff, #ffe9f1);
  border: 2px solid #f0cfdc;
  border-radius: 18px;
  box-shadow: 0 3px 8px #00000030;
  margin: 0 0 26px;
}
nana-dialogue[part="content"] { padding: 22px 20px 14px; }
/* body text */
nana-dialogue[part="body"] { color: #3a2230; font-size: 28px; line-height: 1.4; }
nana-dialogue[part="nameplate-surface"] { background: #e86a92; border-radius: 10px; padding: 4px 10px; }
nana-dialogue[part="nameplate-text"] { color: #ffffff; font-size: 18px; }
nana-dialogue[part="continue"] { color: #e86a92; font-size: 16px; }

/* history panel and list */
nana-history[part="panel"] { background: #edeef0; }
nana-history[part="list"] { padding: 18px; row-gap: 10px; }
nana-history[part="bubble"] { background: #ffffffee; border: 1px solid #f0cfdc; border-radius: 14px; padding: 8px 12px; }
nana-history[part="body"] { color: #3a2230; font-size: 18px; }
nana-history[part="name-text"] { color: #e86a92; font-size: 14px; }
/* gifts */
nana-history[data-event="gift"][part="bubble"] { background: #fff0f5; border-color: #f2c4d5; }
nana-history[data-event="gift"][part="event-badge"] { background: var(--accent); color: #ffffff; border-radius: 999px; }
```

## Restricted WGSL effects

The `package.toml` at the package root declares `format = 1`, `schema = 6` and `capabilities = ["skin"]`; `skin.toml` defines effects in a `shaders` table and `skin.ntcss` references them from `-nt-shader` or a decoration's `shader(...)`.

Older formats are no longer supported.

Exports carry dependencies and all resources, so a package loads offline on its own.

Several declarations in one rule form a list, and a later winning rule replaces it whole: `-nt-shader: none` clears inherited effects and `-nt-decor: none` clears decorations.

Named effect tables merge by key; an inherited effect that is no longer referenced isn't drawn.

```toml
# package.toml
format = 1
schema = 6
id = "my.aurora"
version = "1.0.0"
capabilities = ["skin"]
base = "nanatype.halo"
[dependencies]
"nanatype.halo" = "2.1.0"

# save the following as skin.toml
[shaders.world]
source = "effects/aurora.wgsl"
period_s = 12                    # 0.5–3600 seconds
intensity = 0.16                 # 0–1, multiplied into opacity by the host at the end
textures = []                    # up to two images from the skin; sampling returns linear RGBA
params = [0.35]                  # up to eight finite floats
```

```css
/* save the following as skin.ntcss */
nana-dialogue[part="box"] {
  -nt-shader: effect("world") fill; /* fill | border | overlay | mask | artwork */
}

nana-dialogue[data-layer="above"][part="decor"] {
  /* overlay the effect inside this decoration's shape */
  -nt-decor: decor(motif(moon), shader(effect("world")), color(#b5a1e8), anchor(top-right), offset(-12px -12px), size(36px 36px));
}
```

A WGSL file implements only `fn effect(input: EffectInput) -> vec4<f32>`, plus any pure helper functions. It returns non-premultiplied linear RGBA; the host clamps the color range, multiplies in the coverage mask and intensity, then premultiplies and hands it to the output pipeline for color conversion. Body text, names and quotes are always drawn above these effects; effects cannot read the frame or change text.

`EffectInput` contains `uv: vec2<f32>` (local 0–1), `size: vec2<f32>` (logical pixels), `phase: f32` (loop phase 0–1) and `seed: f32` (a fixed seed); `line_age` / `speaker_age` are the seconds since the corresponding event, `reveal` is the typing progress of the current page, and `waiting` is 0 or 1; `base`, `accent`, `border` and `text` are linear `vec4<f32>` theme colors; `params0` / `params1` hold four parameters each, with unsupplied values at zero; `progress` is how far a meter has come (0–1). It is set only for shaders on `nana-progress[part="surface"]`, is zero everywhere else, and redraws in steps of 1/400.

The host provides `sample0(uv)`, `sample1(uv)`, `particles(uv, phase, seed)` and `param(i)`.

Sampling only touches declared images, UVs are clamped to the image edge, and an unbound slot returns transparent. `particles` uses a fixed set of sixteen points and needs no cross-frame state. `param(i: u32) -> vec4<f32>` reads item `i` of `bindings` (see [Skin parameters](#skin-parameters)); unbound slots are zero.

Programs can combine phase, trigonometry and the fixed seed into light streaks, caustics, star rings, bubbles and brief responses to events.

The shader interface is ABI 4: `param(i)` and its bindings date from ABI 2, `EffectInput.progress` from ABI 4. Like the `fx_` prefix, `param` is reserved by the host, and a custom function with that name is rejected.

```toml
[shaders.art]
source = "art.wgsl"
bindings = [
    [34, 100, 100, 40],                     # literals
    ["ear_height", "ear_width", "tail", 3], # up to four scalars: numbers as is, booleans as 0/1, enums as option index
    "fur",                                  # color: linear rgba (straight alpha), same as base/accent
]
owns_continue = true                        # while the artwork plays, the program draws its own continue indicator
```

`bindings` holds up to 64 items, each taking one `vec4`. Text parameters can't be bound, and a color parameter must take an item of its own. Changing a parameter only updates this uniform block; the shader isn't recompiled. `owns_continue = true` applies only to programs with `target = "artwork"`: while the program is playing, the host hides `dialogue.continue`; when frozen, with advanced effects off or after a compile failure, the host draws it as usual, so static frames still have a continue indicator.

```wgsl
fn effect(i: EffectInput) -> vec4<f32> {
    let wave = 0.5 + 0.5 * sin(i.uv.x * 12.0 + i.phase * 6.28318);
    let event = 1.0 - clamp(i.line_age, 0.0, 1.0);
    return vec4(i.accent.rgb, wave * (0.15 + event * 0.15));
}
```

Limits: at most four effect instances per box and sixteen named definitions; source must be UTF-8, at most 64 KiB per file, with no control characters other than tab and newline; IR and per-call expanded complexity are at most 4096 nodes each, with call depth at most eight; a single statement (between two of `;`, `{`, `}`) may have at most 256 operators, calls, commas, member accesses and subscripts, a single expression may nest operations at most 64 deep, and `if`/`switch`/`{}` may nest at most 32 deep — split with `let` when you exceed them.

User functions may not use loops, custom entry points, global variables, bindings, pointer interfaces, atomics, storage resources, discard, extensions or diagnostic directives; `compute`, `workgroup`, `storage`, `ptr`, `atomic…`, `texture_storage_…`, `textureStore`, any barrier, `arrayLength` and `subgroup…` are rejected wherever they appear in the source (comments excepted); `fx_`, `nm_` and `__` are prefixes reserved by the host.

The module, once merged with the host wrapper, can only have the host's vertex and fragment entry points, and compute shaders are never run.

Fixed arrays have at most 64 elements, a single type at most 4096 bytes, and a function's local variables at most 16 KiB.

Each texture's longest side is at most 2048, decoded textures per skin at most 32 MiB, and the proxy's texture and mask cache has a total budget of 64 MiB.

Runtime isolation: WGSL validation runs on a separate thread, so a validator crash only fails that shader while the rest of the skin loads normally.

GPU compilation likewise runs on a separate thread inside an error scope, and a failure disables that effect.

All skin programs share a per-second deterministic work budget (per-pixel expanded complexity × covered pixels, accumulated per draw). It is a cross-backend work proxy, not a measured GPU frame-time guarantee: when it's exceeded within a second, the costliest program is frozen first (drawn as with motion off), and if it's still exceeded once frozen, the program is disabled with a notice.

After a GPU device loss, every program drawn in the two seconds before the loss gets a strike, and a second strike disables it.

Crash protection records a program's first draw in `config/shader-guard.json` and removes the record after about two seconds or 120 normal draws; if the app or driver exits in that window, the program stays disabled from the next launch on.

Turning **Advanced skin effects** off and on again clears these disabled and frozen records and retries; when a skin changes a program, its hash changes and it's tried again too. `materials.*` are drawn by the UI framework under the same budget and crash protection, and count toward device-loss strikes when the device they're on also drew effects: the framework asks the host before every compile and draw, and charges by shape area or text draw extent; materials themselves are static with no animation to freeze, so exceeding the budget disables them, and a disabled material draws in its original style. The current NanaUI Material admission interface does not supply the covered pixel area before drawing, so a material's first crossing can still execute once and is disabled immediately afterward; later draws are rejected by admission.

These measures limit damage after a fault; they can't prevent a single driver failure.

`cargo run -p nanatype-skin --example check_package -- <package>` also lists each shader's expression nesting depth.

**Settings › Look & Playback › Skins & components › Whole skin › Effects › Advanced skin effects** is on by default; reduced motion turns off the dynamic WGSL in this section but keeps the static general materials in the next one.

The editor, history and thumbnails stay static; the current theme only plays when you click play on the preview card.

Loops only request draw frames; a skin's own loop runs at 30 fps by default, which you can change to 60 fps in **Settings › Look & Playback › Skins & components › Whole skin › Effects › Skin frame rate**; typing and per-character effects in the display box aren't limited by this setting. **Settings › Look & Playback › Skins & components › Whole skin › Effects › Skin motion** is on by default; turning it off freezes every skin program and light band the way reduced motion does — each program draws one still frame off-screen and every later frame just copies it (redrawn once when the size, scale or device changes), with no shader running per frame; static general materials are unaffected.

Import errors show the file path and WGSL diagnostics (line and column map directly to the skin file); an invalid hot reload keeps the last valid skin, and a GPU compile failure disables that effect while keeping the static look.

A complete author example is [aurora/skin.toml](../examples/aurora/skin.toml) with [aurora/skin.ntcss](../examples/aurora/skin.ntcss), and [aurora.ntpkg](../examples/aurora.ntpkg) can be imported directly.

Each of the six new built-in themes uses one WGSL, one transparent decoration texture, zero custom parameters and zero decoration nodes; composition and static fallbacks are in the [design notes](../skin-art-direction.md), and art references and vector sources are in the [source log](../skin-art-sources.md).

`target = "artwork"` is for full artwork: the program draws its own transparent outline, material, border and decorations, and the host provides the display-box rectangle as the canvas without using the original box's coverage mask. Multiple artwork instances stack in the order of their `-nt-shader` declarations; when a single program exceeds the node limit, split it into a back layer and a front layer. Set the complete static fallback with `-nt-frame` on `box`; run `cargo run -p nanatype --example skin_artwork -- crates/skin/builtin` to re-bake the built-in images, or `-- --package <dir> [--preset <preset>] [--out <png>] [--at <ms>] [--scale <factor>]` to bake one package (stacking all its artwork layers in order; `--at` renders another moment of the 16-second loop to check motion; `--scale` renders at a high-DPI factor to check line widths and antialiasing). `cargo run -p nanatype-skin --example check_package -- <dir or .ntpkg>` validates a package the way the app does and lists each shader's IR and expansion cost, reporting when limits are exceeded. Both the fallback and the WGSL are drawn before body text, quotes and names; third-party programs without a declared static fallback submit no user code when motion is off; responsive prints with `static_fallback = true` freeze the clock to keep their full material and decorations and stop requesting animation frames. A `fill` shader on a widget part tints what that part paints; when the part paints nothing (transparent background, no border), the alpha the program returns is the outline, which allows slants, cut corners and other shapes a rounded rectangle cannot make.

## Content color reference (design_system.palette)

`[design_system.palette]` defines the skin's semantic palette (`appearance`, `accent`, `surface`, `surface_alt`, `surface_subtle`, `border`, `text`, `text_muted`, `text_on_accent`, plus optional `success`/`warning`/`danger`). `appearance` is used for the skin picker's light/dark category; `accent` supplies the accent for decorations, quoted nicknames, inline tags and so on; `surface` is the background for inline markup in the editor; `text` is the candidate color for the content text's contrast outline.

The UI's light or dark mode is decided by **Settings › General › Appearance**, following the system by default. Whether the history shows times is decided in **Settings › History**, and the list always starts at the top of the content area.

The general UI uses NanaUI's standard light and dark palettes and a fixed accent, keeping the existing corner radii, spacing, card shadows and motion. A skin's personalized accent only affects skin content; it doesn't change the app's buttons or selection states.

## General materials

![Crayon as rendered](../crayon-preview.png)

Schema 6 skins can use NanaUI's general fragment materials to draw textures inside boxes or glyphs. The Crayon skin uses static paper grain, a crayon border and colored-pencil hatching; body text, names, quotes and ruby use the text material for their area, and the editor doesn't enable text materials.


```powershell
$env:NANATYPE_MATERIAL_AUDIT = '1'
$env:NANATYPE_THEME_AUDIT = '1'
cargo run -p nanatype --example snapshots -- target/crayon-audit nanatype.crayon zh-CN
```

```toml
[materials.paper]
source = "materials/paper.wgsl"
params = [0]                    # up to eight finite floats; zero-padded into two vec4s
textures = []                   # up to two slots: an image path or a pipeline texture output; images at most 2048×2048
# uniforms = [{ pipeline = "…", output = "…" }]  # pipeline vec4 outputs, placed after params

[materials.pencil]
source = "materials/pencil.wgsl"
```

```css
nana-dialogue[part="box"], nana-history[part="bubble"] { -nt-material: material("paper"); }
nana-dialogue[part="body"], nana-history[part="body"] { -nt-material: material("pencil"); }
```

`-nt-material` also works on nameplates, panels and other surfaces; decorations use `decor(..., material(...), border-material(...))`.

Materials currently apply to plain rectangles, rounded rectangles and polygon clipping; custom path drawing with contour/motif is left as is.

Tables merge by name, and referenced files are packed in full on duplicate and export.

There are at most sixteen material definitions in total, and decoded material textures are capped at 32 MiB overall; source, file paths and computational complexity follow the same restricted validation as skin shaders.

### Declarative processing pipelines

Data used only by shaders is transformed by processors registered with the host; no script runs.

Data is declared in `package.toml` as `[data.<id>]` (see the [unified package design](../package-design.md)); `[pipelines.<name>]` in `skin.toml` picks a `processor` and its `version`, and in `inputs` binds each input to a data reference `{ data = "<id>" }` (written `pkg:<package ID>/<id>` for a dependency) or to another pipeline's output `{ pipeline = "…", output = "…" }`; `params` only accepts the finite numbers the processor declares.

A material's `textures` slots can be written as `{ pipeline = "…", output = "…" }`, and `uniforms` binds `vec4` outputs, placed in order after the static `params`.

```toml
[pipelines.stroke_map]
processor = "text.stroke_time_map"   # takes nthz stroke-order data and the current text layout
version = 1
inputs = { strokes = { data = "strokes" } }

[materials.write]
source = "write.wgsl"
textures = [{ pipeline = "stroke_map", output = "time" }]   # time texture
uniforms = [{ pipeline = "stroke_map", output = "extent" }] # material_param(0u)
```

The only registered processor right now is `text.stroke_time_map` v1 (outputs a `time` texture and `extent`).

There can be at most 8 pipelines with a chain depth of at most 4, and they must be acyclic; unregistered processors or versions, missing or extra inputs, mismatched port types, out-of-range parameters, more than 2 texture slots, or more than 4 vec4s of `params` plus `uniforms` all stop loading, and pipelines unused by any material produce a warning.

Materials that depend on text layout can only be used in `dialogue.reveal.entrance.material`; in places without that context, such as history or the editing box, pipeline texture slots are transparent placeholders and the shader falls back to a plain fade-in.

Results are cached by data content hash, material and layout, rebuilt only when the text, font, layout, size or writing direction changes, and playback progress is computed on the GPU.

WGSL implements only `fn material(i: MaterialInput) -> vec4<f32>`, plus any pure helper functions. `i.position` is in local logical pixels, `i.uv` is normalized, and `i.size` is the local size; for text the local area is the current glyph cell, with `i.glyph_uv` as its normalized coordinates (zero for shapes). `i.color.rgb` is the resolved linear text or shape color, with alpha 1; return non-premultiplied linear RGBA, where alpha acts as extra coverage.

The framework multiplies in the original opacity, glyph/shape mask and clipping, so a material can't enlarge what it draws.

Textures are sampled with `material_sample0(uv)` / `material_sample1(uv)`; `material_param(0u)` and `material_param(1u)` read parameters.

Materials stay static and never request continuous frames on their own. Reduced motion keeps them; turning advanced effects off removes them and shows the static box and plain fonts. A compile failure or unavailable resource falls back to the base style. Explicit text colors, contrast outlines, the typewriter and existing text effects still apply; images and color emoji don't get text materials.

Crayon's static box is generated by the production material adapter and is reproducible:

```powershell
cargo run -p nanatype --example material_artwork -- crates/skin/builtin/crayon/paper.wgsl crates/skin/builtin/crayon/still.png 860 230
cargo run -p nanatype --example material_artwork -- crates/skin/builtin/crayon/paper.wgsl crates/skin/builtin/crayon/bubble.png 320 108 1
```

## Text effects and contrast

- **Glow**: when text with `[shadow=color,0,0,blur]` (no offset means glow) sits on a light box, its opacity is capped at 55% and blur raised to at least 10px, so it reads as light rather than a smudge. Glows inserted from the toolbar use the skin's `accent` by default.
- **Contrast guard** (`effects.contrast_guard`): when a run of colored text contrasts less than this value with the fill of the box (of the bubble in the history), a 1.5px outline is added beneath it, using whichever ink among the skin's text and border colors is furthest from that text (`#0f380f` for pixel). Text that already has an outline is left alone; boxes less than 50% opaque aren't checked. The built-in light skins, pixel and terminal default to 3.0; the rest default to 0 (off).
- **Skin text shadow**: when the `text-shadow` of the body is a colored glow (like terminal's green or night's blue), colored text glows in its own color instead of getting the skin's green glow; neutral drop shadows such as black stay unchanged.
- All of the above only apply to the display box, history and skin preview; text in the input box always shows exactly as written so it can be saved as is.

## Colors, gradients and shadows

Colors are written as `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`. The color fields of the manifest (design system surfaces, the tail, inline tags and so on) also accept color roles, which follow the corresponding color in the skin as well as the user's personalization; a stylesheet uses variables such as `var(--accent)`:

| Role | Maps to |
|---|---|
| `surface` | `design_system.palette.surface` |
| `border` | `design_system.palette.border` |
| `accent` | `design_system.palette.accent` |
| `text` | `design_system.palette.text` |
| `name` | the fill of `nameplate-surface` |
| `name_text` | the text color of `nameplate-text` |

Boxes, nameplates, history panels, history bubbles, history name capsules and decorations support an optional contour: `-nt-contour` in the stylesheet, `contour` on a design system surface.

The presets are `rounded` (smooth corners and a continuous curved tail), `orbit` (offset rounded corners), `hud` (instrument-panel chamfers), `parchment` (paper edge), `cinema` (widescreen chamfers), `rpg` (stepped frame), `slant` (bevel cut), `cloud`, `chat` (comment bubble), `comic` (comic panel), `terminal` (device casing), `pixel` (pixel grooves), `sakura` (petal edge), `ink` (irregular paper), `ribbon` and `seal` (stamp).

Without it, the original rectangle, corners and per-side borders are kept.

A shaped box's fill, stroke and shadow share one path; the position, width, length and lean of `dialogue.tail` are merged into the contour, and the tail shares the box's fill and shadow — `tail.color` / `tail.shadow` only apply to the original standalone triangle tail.

The content area is still a rectangle and the contour doesn't clip body text; on smaller history bubbles and nameplates, edge undulation is reduced automatically.

Decorations can set a `motif`: `orbit` (orbit arcs), `sparkle` (curved star burst), `blossom` (five-petal notched cherry blossom), `petal`, `flourish` (curling leaf), `rays`, `halftone`, `fold` (folded corner) or `circuit` (circuit traces).

Motifs use the decoration's existing color, gradient and border color.

A decoration can also reference a PNG, JPEG, WebP or GIF in the package with `image`, shown whole within `size` at its own aspect ratio; images keep `opacity`, `rotate` and motion, and once loaded they override the decoration's fill, gradient, `motif`, `contour` and `polygon`.

Images are exported with the skin, and inheriting skins can use the original image directly.

For other surfaces, the priority is an available nine-slice image, then `motif`, then `contour`, then the original rectangle / `polygon`; image-based skins keep their original drawing.

Preview, thumbnails, history and display share the same Surface drawing and Painter, and never load external scripts or SVG.

Custom contours and motifs also follow the existing `rotate`, `opacity`, decoration layering and color roles.

Decorations can set `motion = { kind, period_s, amplitude, phase }`: `kind` is `float` (bobbing up and down, `amplitude` in pixels, 0–32) or `breathe` (opacity breathing, `amplitude` is the maximum fraction of opacity removed, 0–1).

The period `period_s` is 0.5–120 seconds; `phase` is a 0–1 cycle offset.

Defaults are `float`, 6 seconds, 0.1px, 0; without `motion` the decoration stays completely still.

Recommended: float no more than 2px, breathe no more than 0.15, and a period of at least 5 seconds.

Motion stacks on top of the existing rotation and opacity and only changes drawing, never layout or wrapping.

Only the display box plays it; the editing area, history, skin preview and thumbnails use the resting pose.

When reduced motion is enabled in the app, the resting pose is used too.

An empty display box doesn't keep requesting frames for decorations; a hidden window still draws as usual while it has OBS output.

Gradients of a design system surface are `gradient = { kind, angle, center, circle, stops }`: `kind` is `linear` (default; `angle` works as in CSS, 0 = up, 90 = right, default 180) or `radial` (`center` in percent, default `[50, 50]`); `stops` is 2–8 entries of `[position 0–1, color]`, and positions may not decrease.

Gradients can't be drawn on borders; for a gradient border, place a decoration with `layer = "below"` and a negative `inset` under the box.

Each design system surface supports up to 4 unified `shadows` layers (outer shadows, outer glows via `dx = 0, dy = 0, blur > 0`, and inner borders/shadows via `inset = true`).

Overriding the palette's `surface` color in Settings turns off the primary surface's gradient, material and frame decoration; overriding `secondary` turns off its surface gradient, so the chosen color is visible.

## Fonts

NanaUI uses only one font name at a time, so NanaType picks the first installed font from `families` and puts it first; if none is installed, the system default font is used. A `file` font shipped with the skin always takes priority.

`file = "builtin:fonts/X.ttf"` references a font shipped with the program (`crates/skin/fonts/`, see [fonts.md](fonts.md)); built-in skins bring their fonts this way, and user skins can reference them too. A font is only registered when its skin is selected, and registered just once when several roles or skins share it. If this build doesn't include the font, there's no error — it simply falls back to `families`. The skin library only marks a skin with **Fallback font** when none of its `families` is available (installed, or the Noto Sans SC bundled with NanaUI) and it ships no usable font file either.

Built-in fonts currently shipped (versions, sources and SHA-256 are in [fonts.md](fonts.md)):

| Reference | Font | Version | Size | Built-in skins using it |
| --- | --- | --- | --- | --- |
| `builtin:fonts/FusionPixel12pxProportionalSC.ttf` | Fusion Pixel 12px Proportional SC (GB2312 subset) | 2026.09.25 | 1.39 MiB | `pixel`, `rpg` |
| `builtin:fonts/LXGWWenKai-Regular.ttf` | LXGW WenKai Regular (subset of 3,755 common characters) | 1.522 | 2.04 MiB | `ink`, `crayon` |

`echo_*` ship no font files; the last entry of their `families` is NanaUI's bundled `"Noto Sans SC"`.

## Validation rules

On import, the whole skin is rejected, with the specific field shown, if any of the following fails:

- `schema` is newer than the current program, or `min_app` is higher than the current version;
- `id` is invalid or clashes with a built-in skin;
- a path escapes the package (`..`, an absolute path, a drive letter) or a file is missing;
- a single file is over 64 MiB, or the whole skin over 256 MiB;
- an image isn't PNG / JPEG / WebP / GIF, a side is over 8192, or nine-slice slices exceed the image;
- a font can't be parsed; a sound isn't WAV / OGG / FLAC / MP3;
- a color or number is invalid;
- on a design system surface, gradient stops aren't 2–8 or positions decrease, corner radii are outside 0–2000, borders outside 0–64, or there are more than 4 shadow layers;
- `skin.ntcss` doesn't compile, or one of its nine-slice, material or shader references is invalid;
- an `icon` of `[history.event]` or one of its kinds over 8 characters, `opacity` outside 0–1 or `text_scale` outside 0.3–3;
- more than 16 decorations, a polygon that isn't 3–8 points, text over 8 characters; tail or `continue` frame counts and speeds out of range;
- a parameter declaration, preset or `{ param = … }` placeholder is invalid, or some value the parameter can take (either end of the range, each option, the longest text, each preset) would push the field it fills out of range (see [Skin parameters](#skin-parameters)).

Invalid `tags` only produce a notice.

Unknown fields in the manifest produce a notice and are ignored; clean them up when making a skin.

## Skin parameters

A skin can declare a set of parameters that users adjust in **Settings › Look & Playback › Skins & components › Whole skin › Colours & font**. Values are saved in that skin's personal configuration without modifying the skin's files; **Reset to skin defaults** clears them too, and the **Default** preset also returns to default values. A parameter can fill a field drawn by the host, be bound to a shader, or both.

```toml
[param_groups.ears]
name = { zh-CN = "耳朵", en-US = "Ears" }
order = 1                                   # groups and parameters sort by order, then by id

[params.fur]
type = "color"                              # number | color | bool | enum | text
group = "ears"
name = { zh-CN = "毛色", en-US = "Fur" }
default = "#fff7ec"
# alpha = true                              # allow translucency; otherwise it must be opaque

[params.ear_height]
type = "number"
default = 36
min = 16
max = 80
step = 1
unit = "px"                                 # display unit; "%" shows a 0–1 value as a percentage

[params.motion]
type = "enum"
default = "cat"
options = [{ id = "cat", name = { zh-CN = "猫" } }, { id = "fox", name = { zh-CN = "狐" } }]

[params.sign]
type = "text"
default = "喵"
max_len = 4                                 # 1–64 grapheme clusters; allow_empty = true allows an empty value

[presets.red_fox]
name = { zh-CN = "赤狐" }
values = { fur = "#fff3e6", motion = "fox" } # unlisted parameters take their defaults

[[param_checks]]                            # notice only, never rejects
foreground = "text"                         # a color parameter, or a color role box, border, accent, text, name, name_text
background = "fur"
min = 4.5

[mention]
fill = { param = "fur" }                    # manifest fields can be written as placeholders
```

The stylesheet reads the same params as `var(--param-<id>)`; numbers carry no unit:

```css
nana-dialogue[part="box"] {
  background-color: var(--param-fur);
  border-radius: calc(var(--param-ear_height) * 1px);
}
```

**Placeholders**: `{ param = "<id>" }` must be the entire value, with no other keys.

On load, defaults are substituted first and the result is validated like an ordinary manifest; the user's values are later written into the same spots.

Placeholders can't appear under `fonts`, `sounds`, `pipelines` or `materials`, anywhere in `shaders` other than `params` and `intensity`, under `dialogue.responsive.rules`, or in the `image`, `file`, `source`, `textures`, `families` and `font_family` fields — so parameters never change which files a skin reads.

Placeholders in `[dialogue]` expand along with the responsive layouts.

Integer fields can only be filled by number parameters whose range and step are both integers.

**Validation**:
- parameter, group, preset and option ids are 1–32 characters of a-z, 0-9 and `_`;
- limits: at most 64 parameters, 16 groups, 32 presets and 16 checks;
- number needs finite `min` < `max`, a `step` greater than 0 and no larger than the range, and a default on the step grid;
- enum has 1–16 distinct options, and the default is one of them;
- text allows no newlines or control characters;
- every value in a preset must satisfy its parameter's rules;
- on load, both ends of each parameter, every option, the longest text and every preset are each substituted into the manifest and validated again: for example, when a text parameter is bound to a decoration's `text` (up to 8 characters), `max_len` can't exceed 8.

Parameters that are declared but never used produce a notice.

**Storage and fallback**:
- Personal configuration stores only values that differ from the default, and reading is lenient: anything that isn't a boolean, finite number or string is dropped rather than invalidating the settings file.
- When the skin is applied, values that no longer satisfy the parameter's rules return to their defaults with a one-time notice; the saved value is kept, since it may become valid again after a hot reload.
- When a set of values makes the skin fail validation, all parameters are ignored, with a notice.
- The old global color overrides still take priority over parameters.

**Interface**: the settings page builds controls by parameter type:

| Type | Control |
|---|---|
| number | slider with a readout |
| color | color picker plus a hex input |
| bool | toggle |
| enum | a segmented control for up to four short options, otherwise a dropdown |
| text | text box |

When input can't be parsed, the field shows why, the preview keeps the last valid value, and saving writes only valid values. Presets appear as a row of tags, and the one exactly matching the current values is highlighted. Color pairs that fail `param_checks` are listed as notices.

**Inheritance and export**: `[params.<id>]`, `[param_groups.<id>]` and `[presets.<id>]` deep-merge by id, so a child skin can change defaults, ranges and names; `param_checks` and `bindings` are arrays and are replaced whole. Exports and standalone manifests keep placeholders. **Duplicate to edit** writes the current parameter values as the defaults of the parameters in the copy.

**Static frames**:

| Context | Shows |
|---|---|
| Thumbnails, input window, editor | `still.png`, i.e. the defaults |
| Display box and settings preview, with `static_fallback = true` | runs the same program with the current parameters; frozen in the resting pose when motion is off |

Kemomimi (animal ears) from [NanaTypeSkins](https://github.com/sena-nana/NanaTypeSkins) is the first parameterized skin: 46 parameters and 10 presets, with the ears, tail and box all generated from parameters by a single SDF program, split into two artworks — a back layer (shadow, the tail sharing one outline with the box, the box face and markings) and a front layer (the ears and where they join the head).

The ears carry the expression: they perk up when a line starts, twitch upright when the speaker changes, go alert while typing and relax while waiting; between lines a 16-second script flicks them, turns one ear sideways to listen and tilts them with a head tilt, and the ear tips lag behind the motion.

## Hot reload

While making a skin, turn on **Reload when files change** in **Settings › Look & Playback › Skins & components › Whole skin › Effects**; the display box updates as soon as you change a file in the folder.

The skin catalog is only used by the static picker.

Built-in WGSL is validated and its textures decoded only when the skin is applied or its preview played, and the result is reused afterwards; refreshing the picker or rescanning the directory doesn't prepare built-in programs again.

You can still play the motion of a skin you haven't applied, without changing the current skin.

User folders and imported packages are still fully validated, and after a hot reload the picker and the display use the same scan result; manually switching to a user skin or playing its preview re-reads the files, which covers edits made without file watching.

If validation fails, the last valid version keeps showing.

Calling the theme library's `load` directly re-reads user files, while `load_scanned` returns the snapshot from the last scan.

Exported packages containing WGSL still expand inheritance and carry resources, but the standalone manifest omits fields equal to the contextual defaults.

The original inheriting manifest is kept as is, and explicit clears such as `decor = []` are never trimmed.

Authoring tools can use `standalone_manifest` to produce the same standalone manifest from a resolved skin; don't use it to trim a child skin that hasn't been merged yet.

Full artwork supplies its own transparent outline, so its coverage mask reuses a single white pixel and isn't rebuilt for size or DPI. Backgrounds, borders and decorations still use their real masks. Previews only load the images that static drawing needs; the active skin can still use the package's other images through `skin:`.

Measurements on a development build on the same machine after the built-in scan was changed to produce only a static catalog, with WGSL prepared on demand and reused (24 skins at the time, median of 5 samples):

| Operation | Before (ms) | After (ms) |
| --- | ---: | ---: |
| Cold catalog scan | 1151.23 | 24.53 |
| Reloading every skin | 1301.739 | 0.004 |
| Refreshing a materialized picker | 1121.494 | 0.063 |
| Rescanning the built-in directory | 1157.951 | 0.029 |

Steady frames do no text shaping or layout updates; compared with the static baseline, a single-output WGSL adds only a 176-byte parameter upload per frame. With defaults omitted from standalone manifests, the 24 skins shrank from 113,900 bytes to 62,439 bytes in total, and each round-trips to an identical Skin. Re-measure with `cargo run -p nanatype --example skin_load_perf -- <output.json>` and `gpu_perf`.

## Combined text effects and dialogue sweep

`[wave][rainbow]text[/rainbow][/wave]` combines per-character effects: offsets add, and scale and opacity multiply. The newer `[pulse]` (pulsing scale) and `[flicker]` also support `amp` / `speed`. Skin defaults: `effects.pulse_amount` (default 0.12, 0–2), `effects.pulse_period_s` (default 1 second, 0.05–3600), `effects.flicker_amount` (default 1, 0–1) and `effects.flicker_hz` (default 8, 0–60). Reduced motion turns off continuous effects; text with only rhythm or entrance settings stops refreshing once revealed.

`dialogue.sweep` draws a local light sweep on the box surface, beneath the body text; it's off by default. `dialogue.sweep.enabled` turns it on; `dialogue.sweep.color` is the light's color; `dialogue.sweep.intensity` is 0–1; `dialogue.sweep.period_s` is 0.1–3600 seconds. Example:

```toml
[dialogue.sweep]
enabled = true
color = "#ffffff"
intensity = 0.18
period_s = 4.0
```

The editing box, skin preview and reduced-motion mode show the light at a fixed position. The display box and OBS output share the same effect and opacity. The sweep is clipped to the box contour, corner radii, gradient opacity and nine-slice image opacity; the static mask updates when the size or skin changes, and animation frames only update the time parameter.

## Text transition masks

`dialogue.reveal.entrance.material` references `materials`, and `dialogue.reveal.entrance.scope` is `glyph` (default) or `text`; `kind` is the native fallback and `ms` the duration per character.
`dialogue.reveal.exit` is an optional exit table: `material`, `scope` (default `text`), `ms`. It makes clears, line changes and page turns exit first before the next segment starts.

Machine Learning uses an optional character-scramble effect that only changes how the display is drawn; the editor, history and transmitted content keep the original text. The noise changes within each character's original slot, without altering wrapping. Live-mirror editing keeps the timing of unchanged characters; with advanced effects off or reduced motion on, the effect is skipped.

```toml
[dialogue.reveal]
entrance = { kind = "fade", ms = 185 } # 140ms scramble + 45ms lock-in brighten
exit = { ms = 400, scope = "text" }

[dialogue.reveal.scramble]
alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-=<>[]{}()/" # 1–128 visible ASCII characters
interval_ms = 25
entrance_ms = 140
exit_hold_ms = 80       # the whole line scrambles at once first
exit_ms = 400           # then the text disappears at random over the remaining 320ms
```

The three non-zero durations accept 1–2000ms, and `exit_hold_ms` must be shorter than `exit_ms`; when scrambling is on, `scramble.exit_ms` is the total exit duration.

Whitespace stays in place, emoji are handled as whole grapheme clusters, and images and inline avatars fade out as the original image during the exit.

The motion preview plays once and stops; static thumbnails show the settled original text.

The mask reuses NanaUI's content-agnostic `PresentationMask`; the alpha returned by the WGSL `material` is coverage, and RGB plays no part in the mask. `MaterialInput.progress` is 0–1, and `position`/`uv`/`size` refer to a single character or the body viewport depending on scope; `target_position` and `target_size` always refer to the visible body viewport. `glyph_uv` is the glyph-local coordinate provided by the text adapter.

Crayon wipes each character in diagonally over 180ms and wipes the whole body out over 320ms; both dividing lines lean 45° along bottom-left to top-right and advance from top-left to bottom-right.

Names, quotes and the box stay stable, and the input editor doesn't play the mask.

With advanced effects off, the native fallback is used; reduced motion keeps the per-character rhythm but plays no wipe and doesn't wait for the exit.

The continue key finishes the exit immediately and starts the next segment; consecutive replacements follow the queue policy.

Existing history entries aren't wiped along with the body text.

[Real GPU animation](../crayon-typewriter.webp) · [300px narrow window](../crayon-typewriter-narrow.webp).

Acceptance covers Chinese and English, ruby, outlines, color emoji and inline images: a neutral mask matches the original output, nothing remains after wiping; mask updates don't reshape, rasterize glyphs or upload atlases, and continuous frames stop after a bounded deadline.

Run `snapshots` with `NANATYPE_TRANSITION_AUDIT=1` to capture keyframes of the display box and history (`NANATYPE_TRANSITION_WIDTH=300` and `NANATYPE_SNAPSHOT_SCALE=2` check narrow windows and high DPI); `NANATYPE_SNAPSHOT_STATIC=1` checks reduced motion, and `NANATYPE_SNAPSHOT_MATERIALS_OFF=1` checks advanced effects off.


## Responsive display-box layout and vertical text

`dialogue.responsive` is an optional declaration; older skins without it stay as they were. Once declared, when the client area's logical height exceeds its width the body text is set vertically in the Chinese style (columns right to left), otherwise horizontally; a square is horizontal. History and the input editor stay horizontal. The settings preview lays out at the logical size first, then scales the whole thing down proportionally.

Inheriting skins also need an explicit declaration to enable this: `dialogue.responsive = {}` inherits both of the base skin's layouts and resources directly, while older child skins that omit it keep using their own original layout.

`landscape`, `portrait`, and `single_line` are layout overrides for the layout fields of `nameplate`, `continue` and `portrait` (avatar) that stay in the manifest. Colors, sizes, spacing, decorations and shaders that change with the window size belong in `@media` and `[data-single-line]` rules of `skin.ntcss`. `dialogue.responsive.single_line` applies exclusively in single-line ticker mode (`overflow = "ticker"`; a window whose template has `<DisplayTrack single-line>`, such as the built-in Subtitle bar template `nanatype.subtitle_line`, draws with ticker overflow), replacing `landscape`/`portrait`/`rules`, and always hides the nameplate, portrait, reply quote, and `when = "speaker"` decorations to present a compact subtitle pill whose width adapts to the line. All three are partial overrides: write only the fields that differ from the base display box, and on load they deep-merge into the same-named part of `[dialogue]` (nested tables merge field by field). Arrays aren't merged item by item but replaced whole, such as `offset` and `glyph_scales`. To remove optional fields present in the base, list them in `unset` as dotted paths, for example `unset = ["continue.image", "nameplate.typography"]`; it runs after merging, applies only to the parts that layout writes (which may be empty tables), and a path that doesn't exist produces a warning.

As soon as a layout includes a part (even an empty table like `continue = {}`), a match replaces that part wholesale with "base display box + this layout's differences", also overriding what the orientation layout or earlier rules set for it; parts that don't appear keep the previous layer's result.

Body typography still comes from the user's personalization.

Fully written-out parts in older manifests are still valid overrides, except that optional fields they omit (such as `image`) now carry over from the base — move them into `unset` if you need them gone.

Decorations should be layered with the native border, nine-slice and separate images; don't stretch one landscape image to stand in for a portrait composition.

The built-in skins' `skin.toml` files are all generated by `cargo run -p nanatype-skin --example regenerate_builtin_skins`: defaults are omitted, layouts keep only their differences from the base, and short arrays go on one line; exported skins use the same format.

Afterwards, the `builtin_responsive_layouts_resolve_to_the_recorded_dialogues` test confirms each skin resolves the same at every breakpoint; after an intentional design change, re-record with `NANATYPE_BLESS=1`.

The default landscape of full procedural prints keeps the original drawing and subject-specific motion; portrait and narrow windows use a separate composition, rearranging the subject's ornaments with aspect-locked `decor` or primitives drawn in logical pixels. Each layout keeps only one source for the subject, avoiding duplicate decorations.

`shaders.<id>.static_fallback = true` means that with motion off, skin motion off or reduced motion, the same print is still drawn but with time, reveal and event inputs frozen and no continuous frames requested; the frozen frame is drawn once and cached for reuse, and preparing the pipeline the first time only does a bounded number of refreshes. `animated = false` declares a fully static drawing (such as Crayon's paper), which is always frozen. Third-party programs that declare neither field keep their original behavior.

Dynamic programs can declare when the image changes, so the display box no longer idles at the skin frame rate:

```toml
[shaders.artwork]
active = ["line:0.6", "waiting"]  # omit for always
cadence = 2                       # changes per second; omit or 0 for continuous
```

`active` lists the conditions that need frames: `always`, `typing` (body text still revealing), `waiting` (waiting to continue), `line:<seconds>` / `speaker:<seconds>` (a number of seconds after a new line or speaker change, 0–60). When none holds, the host requests no frames, and the program must make sure the image doesn't change with time then; the event itself triggers one redraw. `cadence` (0.1–60) is for stepped animation: `phase` is rounded down to 1/cadence seconds and the host only wakes at the start of the next step — for example three cells lighting in turn at 12 steps every 16 seconds is `cadence = 0.75`. Event inputs aren't rounded. The validator reads which input fields the WGSL uses: a dynamic program that never reads `phase` but declares no `active` gets a hint to add one, and one that reads neither `phase` nor events gets a hint to switch to `animated = false`.

The built-in neon (Night) only flickers for 0.6 seconds after a new line, RPG only bounces its arrow while waiting for a page turn (`cadence = 0.5`), and the terminal spinner and pixel LCD cells use `cadence = 2` and `0.75` respectively. None of these four redraws the whole window at 30 / 60 fps on a steady image anymore.

`rules` override the orientation layouts in declaration order; `max_width` and `max_height` default to 8192, and a rule matches only when all its conditions hold. A rule's `portrait` can restrict it to portrait or landscape, and omitting it matches both; `layout` is the same kind of layout override. At most 16 rules, and thresholds must be finite and within 1–8192.

```toml
[dialogue.responsive.portrait]
unset = ["continue.image"]         # portrait doesn't use the image
continue = {}
nameplate = { anchor = "top_right" }

[[dialogue.responsive.rules]]
max_width = 240
portrait = true
layout = { nameplate = { visible = false } }
```

The portrait padding is written in the stylesheet:

```css
@media (orientation: portrait) {
  nana-dialogue[data-single-line="false"][part="content"] { padding: 20px 24px 56px 80px; }
}
```

`-nt-decor: decor(...)` can declare `aspect-ratio(...)` (0.01–100, physical width-to-height ratio), `max-fraction(...)` (maximum share of the window width and height, 0.001–4 each) and `min-window(...)` (hidden when either window dimension falls short, 0–8192 each).

These constraints only shrink decorations, never enlarge them, and resolve to logical pixels before positioning.

Images use contain, and shapes and nine-slice corners keep their proportions.

At very small sizes body text comes first, and secondary decorations can be hidden by rules.

A nine-slice's `fill` defaults to `true` for compatibility with existing skins; `fill = false` draws only the edges, keeping the separate native background or procedural material underneath. That's how Crayon's edges and its body paper can each fit the size without stretching the flowers across the whole sheet.

Inline name tags in vertical text are still a single playback unit, with glyphs using the same font engine's registered fonts and fallbacks. Static tags, images and animated stickers keep their physical aspect ratio; the input editor and history keep the original tag layout.

In vertical text the name plate stands on the right, ahead of the first column, by default; Settings › Look & Playback › Skins & components › Display › Window › "Name plate side" moves it to the left, after the last column. A plate the skin pins to the right edge (such as the `anchor = "top_right"` portrait layouts often use) is pinned to the left edge instead: the anchor flips sides, `offset` is negated horizontally and the text's left and right `padding` swap. Any other plate already stands in the columns and only moves to the other end.

Portrait and narrow windows use each skin's original materials, contours and decoration assets: Parchment keeps its pulp fibers and corner acanthus, Ink Wash keeps its xuan paper, bamboo and seal, Sakura keeps its original branch, and Terminal, Night and Pocket Pixel keep their own state primitives.

Generic patterns, sidebars and orbits the skins never had aren't used as substitutes; Citrus's portrait keeps only the slant-cut packaging at the bottom and no longer repeats the landscape's left color band.

Very small windows pick the declared minimal variant, removing only standalone small objects while always keeping textures and borders.

Selecting a skin prepares the current static preview, and motion starts only on explicit play.

`[fonts.latin]` can give Latin text its own `file`, `families` and `weight`; without it, the body font and fallbacks are used.

### Sonnet text light

The body text of `nanatype.sonnet` condenses into light character by character (360ms), and on a line change, page turn or clear, the visible text brightens together and turns to light dust (700ms). History stays static. "Play effects" on the settings page plays the entrance, hold and exit once; after it stops you can play it again. Reduced motion or advanced effects off cancels the dynamic light and the exit wait.

```toml
[fonts.latin]
file = "builtin:fonts/Tangerine-Bold.ttf"
families = ["Tangerine", "Segoe Script", "Noto Sans SC"]
weight = 700

[dialogue.reveal.light]
color = "#FFD593"
intensity = 1.0 # 0–2
radius = 12.0   # 1–32 logical pixels
```

`light` is an optional, bounded glyph-light layer used together with the existing per-character entrance / whole-line exit materials. The mask only changes coverage; the glow, short filaments and light dust are drawn by a separate GPU layer. Glyph geometry and blur masks are cached per text layout, and animation frames only update time; skins without this configuration keep the existing rendering path.

Widget text can use the same light: give a template’s `<Text>` the `light` attribute, and when its content changes only the changed characters scatter into dust and the new ones gather; when `v-if` brings the node in or takes it away, all of it does. It takes the color and radius set here and needs no other configuration.

## Schema 6: Universal Design System, surface inheritance & Skin Kit v1

Under Schema 6 (`schema = 6`; manifests with `schema != 6` are rejected), skins provide semantic visual tokens in `[design_system]` shared by all built-in scene templates (`nanatype.dialogue`, `nanatype.subtitle_line`, `nanatype.history`, `nanatype.danmaku`, `nanatype.lyrics`, `nanatype.now_playing`, `nanatype.superchat_board`, `nanatype.gift_alert`, `nanatype.goal_bar`, `nanatype.vote`, `nanatype.song_queue`, `nanatype.supporters`, `nanatype.counter`, `nanatype.countdown`, `nanatype.clock`, `nanatype.todo`, `nanatype.captions`) and third-party templates. `[design_system.surfaces.*]` supports `inherits` to reuse a parent surface role (expanded acyclically on load; cycles produce an error). Tokens left out are derived from how the stylesheet dresses the box, the panel and the bubbles.

```toml
[design_system.palette]
appearance = "light"            # light | dark
accent = "#0876d0"
surface = "#fffffff2"
surface_alt = "#eef6fdf2"
surface_subtle = "#e3f0fbcc"
border = "#d7efff"
text = "#1b2f4b"
text_muted = "#5e7594"
text_on_accent = "#ffffff"
# Optional status colors: success, warning, danger

[design_system.surfaces.primary]
color = "surface"
border_color = "border"
border_width = 1.0
radius = 20.0
padding = [12.0, 16.0, 12.0, 16.0]
# Supports primary, card, pill, panel, track, fill, transparent, custom:<id>, plus inherits, gradient, shadows, frame, material

[design_system.surfaces.panel]
inherits = "primary"
radius = 14.0

[design_system.surfaces.card]
inherits = "primary"
radii = [4, 18, 18, 18]         # per-corner radii: top-left top-right bottom-right bottom-left (replaces radius)
border_widths = [0, 0, 0, 4]    # per-side widths: top right bottom left (replaces border_width)
border_style = "dashed"         # solid | dashed | dotted
shadows = [                     # at most 4 layers; spread widens a layer, inset = true draws an inner shadow or border
    { color = "#00000030", dy = 3, blur = 8 },
    { color = "accent", spread = 2, inset = true },
]

[[design_system.surfaces.panel.decor]]   # ornaments of Skin Kit component surfaces, at most 16 each; dialogue and history ornaments go in -nt-decor in skin.ntcss
anchor = "top_right"            # this point of the ornament lands on the same point of the surface, plus offset
offset = [-3, 3]
size = [8, 8]                   # pixels, or a percentage of the surface such as "56%"
text = "✦"                      # glyphs drawn centred; or use image, motif, shader, color or polygon
text_color = "accent"
text_size = 8
font = "accent"
rotate = 0
opacity = 0.85
layer = "above"                 # above | below
# Also: inset, radius, border_color, border_width, shadows, aspect_ratio, max_fraction, min_window, motion

[design_system.typography.heading]
font = "name"                   # body | heading | caption | meta
color = "text"
size = 18.0
line_height = 1.3
stroke = { color = "#000000", width = 1.5 }   # text outline

[design_system.typography.custom.script]   # a role of your own: role="custom:script" in a template
font = "accent"
color = "accent"
```

### Unified style layer (`skin.ntcss`)

`skin.ntcss` is the only visual source. NanaUI's `nana-ui-css` owns CSS syntax, selectors, variables, cascade, at-rules and standard properties. `nanatype-style` adds only semantic part contracts, `-nt-*` host properties, resource closure and budgets. NanaType does not maintain a second CSS parser, and there is no legacy `skin.css` path.

```css
:root {
  --surface-card: #2a1420;
}

nana-card[data-variant="accent"][part="surface"] {
  background: linear-gradient(180deg, var(--surface-card), #17111a);
  border: 1px solid #a8a9b4;
  border-radius: 3px;
}

nana-dialogue[data-source="display"][part="box"] {
  -nt-frame: nine-slice("images/frame.png", 12px);
  -nt-shader: effect("hologram") overlay;
}
```

Colors, sizes and other values the user changes in settings always win over the skin: the host compiles them into the first anonymous `@layer`, with `!important` rules. Skin parameters reach CSS as `var(--param-<id>)`; numbers are unitless (use `calc(var(--param-<id>) * 1px)`) and switches are `1` / `0`.

The public `part` attribute addresses the twelve Skin Kit components, `nana-dialogue`, `nana-history`, and static template exports. See [Unified style architecture](../skin-style.md) and [Part contracts](../skin-parts.md) for WGSL local layers, variables, safety gates, resource closure and budgets.

## Scene templates: host primitives and Skin Kit

Every broadcast window (display, lyrics, history, danmaku, custom overlays) renders one Vue SFC template (`templates/*.vue`). A window that chooses none uses its standard template: `nanatype.dialogue` for display and lyrics, `nanatype.history`, `nanatype.danmaku`. The lyrics window can switch to `nanatype.now_playing` or `nanatype.lyrics` in settings (`overlays.lyrics.template`).

The host provides three declarative primitives:

| Tag | Purpose |
| --- | --- |
| `<DisplayTrack>` | Draws the standard dialogue box; `single-line` lays the window out as a subtitle bar. |
| `<RichTextReveal>` | Gives a document binding such as `dialogue.document` to the host's glyph reveal; `follow-overflow` follows host pagination or scrolling. |
| `<LogFeed>` | Draws the standard history or danmaku log; `feed` is `history` (default) or `danmaku`, and `searchable` keeps the search entry. |

The built-in `nanatype.dialogue` and `nanatype.subtitle_line` templates use:

```vue
<template>
  <DisplayTrack>
    <RichTextReveal :bind="dialogue.document" follow-overflow />
  </DisplayTrack>
</template>
```

`nanatype.subtitle_line` adds `single-line` to `<DisplayTrack>`. The standard history template is `<LogFeed feed="history" searchable />`; the danmaku template uses `feed="danmaku"`.

Use the 12 `Nana*` Skin Kit components and the layout/content primitives documented under [Plugins](plugins.md) for custom composition. Templates can bind `dialogue.*`, `media.*`, `lyrics.*`, `history.*`, `chat.*`, `clock.*`, `stream.*`, `param.*`, `overlay.*`, `state.*`, and read-only cross-package bindings `plugin.<pkg>.<key>` (supporting dotted package IDs such as `plugin.example.counter.count` and `v-for="item in plugin.<pkg>.<list>"`).
