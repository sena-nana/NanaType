# Strings only NanaType Editor shows (feature `editor`).

## Editor window
editor-app-title = NanaType Editor
editor-app-subtitle = Create, edit, sign and debug NanaType packages. An exported .ntpkg takes effect once it is imported into NanaType.
editor-data-dir = Data folder: { $path }
editor-data-dir-open = Open

# Package provenance and explicit script consent
pkgedit-title = Package editor
pkgedit-intro = Changes stay in a draft until you export a .ntpkg and import it.
pkgedit-kind-skin = Skin only
pkgedit-kind-resources = Resources only
pkgedit-kind-lua = Lua only
pkgedit-kind-sounds = Sound pack only
pkgedit-kind-mixed = Mixed
pkgedit-id-placeholder = Package ID, e.g. my.package
pkgedit-new = New
pkgedit-open-file = Open .ntpkg…
pkgedit-drafts = Drafts
pkgedit-drafts-none = No saved drafts yet.
pkgedit-open = Open
pkgedit-discard = Discard draft
pkgedit-discard-question = Delete this draft permanently? Installed packages are not affected.
pkgedit-edit = Edit
pkgedit-copy = Copy as new package
pkgedit-origin-new = New project
pkgedit-origin-installed = Opened from installed package
pkgedit-origin-archive = Opened from file
pkgedit-origin-copy = Derived copy of
pkgedit-derived-from = Derived from
pkgedit-derived-unsigned = the original signature was removed; this copy does not speak for the original author
pkgedit-unsaved = Unsaved changes
pkgedit-saved-state = Draft saved
pkgedit-not-stored = Unchanged
pkgedit-validating = Checking in the background…
pkgedit-valid = No errors
pkgedit-errors = { $count ->
    [one] 1 error
   *[other] { $count } errors
}
pkgedit-save = Save draft
pkgedit-revert = Revert to last save
pkgedit-export = Export .ntpkg…
pkgedit-close = Close
pkgedit-close-unsaved = There are unsaved changes. Save them as a draft before closing?
pkgedit-close-save = Save and close
pkgedit-close-discard = Close without saving
pkgedit-tab-files = Files
pkgedit-tab-package = Package
pkgedit-tab-signing = Publish
pkgedit-tab-preview = Preview
pkgedit-import = Import asset…
pkgedit-remove = Remove file
pkgedit-remove-question = Remove this file from the draft?
pkgedit-read-only = Read-only
pkgedit-format = Format
pkgedit-search = Search in file
pkgedit-search-next = Next
pkgedit-search-none = No matches
pkgedit-no-file = Choose a file on the left.
pkgedit-binary = File details
pkgedit-file-format = Format
pkgedit-file-size = Size
pkgedit-file-dependency = From dependency (read-only)
pkgedit-data-declared = Declared as data
pkgedit-problems = Problems
pkgedit-no-problems = No problems found.
pkgedit-manifest-invalid = package.toml cannot be parsed; fix it under Files first.
pkgedit-manifest-protected = package.toml is protected by the signature and is read-only. Create a derived copy to change it.
pkgedit-version = Version
pkgedit-capabilities = Capabilities (enabling skin or Lua adds starter files)
pkgedit-dependencies-hint = Dependencies are recorded as "package-id@exact-version" and bundled from the installed packages when added.
pkgedit-group-basic = Basics
pkgedit-group-listing = Compatibility and listing
pkgedit-capabilities-title = Capabilities
pkgedit-dependencies-title = Dependencies
pkgedit-dependency-add = Add an installed package
pkgedit-data = Declared data
pkgedit-data-none = No data declared.
pkgedit-pipelines = Pipelines
pkgedit-pipelines-none = No pipelines declared.
pkgedit-data-missing = file missing
pkgedit-data-add = Add data
pkgedit-data-id = Data ID
pkgedit-data-path = File path
pkgedit-data-format = Format
pkgedit-data-version = Format version
pkgedit-data-constraints = JSON constraints
pkgedit-data-constraints-hint = JSON constraints are optional and apply to JSON data only, for example {"{"}"type": "object", "required": ["items"]{"}"}. Leave empty for no limits.
pkgedit-entry-remove = Remove
pkgedit-entry-remove-question = Remove this declaration?
pkgedit-pipeline-add = Add pipeline
pkgedit-pipeline-name = Pipeline name
pkgedit-pipeline-processor = Processor
pkgedit-pipeline-inputs = Inputs: a data ID (pkg:package-id/data-id for a dependency), or pipeline.output to feed from another pipeline.
pkgedit-pipeline-params = Parameters, one name = number per line
pkgedit-pipeline-outputs = Outputs
pkgedit-pipeline-unknown = This processor is not registered; edit it in the source.
pkgedit-pipeline-broken = This declaration does not parse; edit it in skin.toml.
pkgedit-pipelines-no-skin = Pipelines live in skin.toml; enable the skin capability to declare them.
pkgedit-skin-protected = skin.toml is protected by the signature and is read-only. Create a derived copy to change it.
pkgedit-seal-note = A signature only shows that protected files match what was signed; it does not prove who the author is. Editable files may change without invalidating it.
pkgedit-key-load = Use this computer's signing key
pkgedit-key-none = This computer has no signing key yet
pkgedit-key-create = Create signing key
pkgedit-key-fingerprint = Signing key fingerprint
pkgedit-key-note = The private key stays in the system's protected storage (macOS Keychain, Windows DPAPI). It never goes into a package, a log, the resource interface or a plugin process.
pkgedit-protect = Choose the files to protect. package.toml is always protected; once signed, protected files are read-only and the file list is fixed.
pkgedit-sign = Sign
pkgedit-signed-own = Signed with this computer's key. Remove the signature to edit, then sign again.
pkgedit-signed-other = Signed with another key; protected files are read-only. To change them, create a derived copy without the original signature.
pkgedit-unseal = Remove signature to edit
pkgedit-derive = Create derived copy
pkgedit-derive-hint = A derived copy gets a new package ID, records its source and drops the signature.
pkgedit-signing-title = Signature
pkgedit-key-title = Signing key on this computer
pkgedit-protect-title = Protected files
pkgedit-derive-title = Copy as a new package…
pkgedit-derive-id = New package ID
pkgedit-preview-none = This project has no skin, or the skin has not passed its checks yet.
pkgedit-debug-no-lua = This project does not declare the Lua capability.
pkgedit-debug-risk = Debugging runs the draft's script in a separate sandboxed worker process. It only receives the test events you send, and its results only appear here, but a script can still show misleading content or use resources. Only run source you have reviewed. Editing any file stops the script and needs a new confirmation.
pkgedit-debug-trust = I reviewed the current source and trust it to run in the debug process
pkgedit-debug-start = Start
pkgedit-debug-stop = Stop
pkgedit-debug-clear = Clear results
pkgedit-debug-events = Test events
pkgedit-debug-send = Send
pkgedit-debug-invalid-json = An event must be a JSON object with a string "type" field.
pkgedit-debug-error = Script error
pkgedit-debug-output = Returned views
pkgedit-debug-waiting = Waiting for the script's view…
pkgedit-debug-idle = The script is not running.
pkgedit-debug-log = Log
pkgedit-saved = Draft saved
pkgedit-open-failed = Could not open the project
pkgedit-exported = Exported
pkgedit-export-failed = Export failed
pkgedit-debug-locate = Go to

pkgedit-undo = Undo

pkgedit-redo = Redo


pkgedit-recovery = Recovery available

pkgedit-recover = Recover

pkgedit-width = Width

pkgedit-height = Height

pkgedit-simulate = Simulate NanaType personalization

pkgedit-landscape = Landscape

pkgedit-portrait = Portrait

pkgedit-narrow = Narrow

pkgedit-default-size = Default size

pkgedit-static = Still

pkgedit-play = Play

pkgedit-reduced = Reduced motion

pkgedit-effects-off = Advanced effects off

pkgedit-replay = Replay

pkgedit-fit = Fit

pkgedit-checker = Transparency grid

pkgedit-white = White background

pkgedit-dark = Dark background

pkgedit-speaker = Sample speaker

pkgedit-preview-stale = Current content has not passed validation. Showing the last valid preview.

pkgedit-preview-size-error = Enter logical dimensions: width 160–8192, height 96–8192


pkgedit-property-select = Select a declaration group

pkgedit-up = Up

pkgedit-add-property-hint = Add a field by name and TOML value; use inline tables for groups and arrays for lists.

pkgedit-property-name = Field name

pkgedit-add = Add



pkgedit-inherit = Restore inheritance

pkgedit-unbind = Explicitly unlink parameter

pkgedit-bound-warning = This value is parameter-bound. Explicitly unlink it before replacing it.

pkgedit-accept-disk = Accept disk version

pkgedit-add-decor = Add decoration

pkgedit-base = Base skin



pkgedit-cover = Cover

pkgedit-description = Description

pkgedit-disk-conflict = Disk conflict

pkgedit-duplicate = Duplicate element

pkgedit-event-sequence = Event sequence (JSON array, up to 32)

pkgedit-file-target = Package path to create or move to

pkgedit-keep-local = Keep local changes

pkgedit-layer-down = Move down a layer

pkgedit-layer-up = Move up a layer

pkgedit-layout-base = Base layout

pkgedit-layout-rule = Breakpoint rule

pkgedit-log-filter = Filter logs

pkgedit-min-app = Minimum app version

pkgedit-name = Name

pkgedit-new-file = New text file

pkgedit-open-directory = Open project directory…

pkgedit-origin-directory = Directory project

pkgedit-reference-auto = Manifest reference; updated automatically

pkgedit-reference-manual = Program reference; check manually

pkgedit-rename = Rename / move


pkgedit-replace = Replace file…

pkgedit-replace-all = Replace all

pkgedit-replace-one = Replace current match

pkgedit-replacement = Replace with

pkgedit-save-copy = Save local copy…

pkgedit-search-previous = Previous

pkgedit-tags = Tags (comma-separated)

pkgedit-unused-asset = No recognized references

pkgedit-tab-sounds = Sounds

pkgedit-add-responsive = Create responsive layouts

pkgedit-template = Use template

pkgedit-property-exists = Enter a field name that is not already declared

pkgedit-reload-directory = Reload directory project

pkgedit-source-too-large = Source exceeds the editing limit (1 MiB).

pkgedit-layout-matched = Matching layers; later layers override earlier ones

pkgedit-bind = Bind parameter

pkgedit-pending-forms = Apply or discard the pending form changes first.

pkgedit-mode-design = Design
pkgedit-mode-data = Data and pipelines
pkgedit-mode-lua = Lua
pkgedit-project-menu = Project menu
pkgedit-toolbar = Editor toolbar
pkgedit-status = Project status
pkgedit-split-source = Show source beside the canvas
pkgedit-files-preview = Show live preview
pkgedit-drawer-close = Close panel
pkgedit-custom-size = Custom size
pkgedit-stage-settings = Canvas settings
pkgedit-stage-size = Preview size in logical pixels (width × height)
pkgedit-params-none = This skin declares no parameters.
pkgedit-preview-params = Preview parameters
pkgedit-layers = Layers
pkgedit-canvas = Canvas
pkgedit-inspector = Inspector
pkgedit-add-field = Add field
pkgedit-section-reveal = Show in source
pkgedit-files-none = No files of this kind.
pkgedit-lua-sources = Lua sources
pkgedit-sound-files = Audio files
pkgedit-layer-dialogue = Dialogue
pkgedit-layer-nameplate = Name tag
pkgedit-layer-portrait = Portrait
pkgedit-layer-continue = Continue mark
pkgedit-layer-text = Text
pkgedit-layer-decor = Decorations
pkgedit-layer-history = History
pkgedit-layer-chrome = Chrome
pkgedit-layer-effects = Effects
pkgedit-layer-fonts = Fonts
pkgedit-layer-materials = Materials
pkgedit-layer-mention = Mentions
pkgedit-layer-params = Parameters
pkgedit-layer-param_groups = Parameter groups
pkgedit-layer-presets = Presets
pkgedit-layer-shaders = Shaders
pkgedit-layer-sounds = Sounds
pkgedit-layer-responsive = Responsive
pkgedit-layer-pipelines = Pipelines
pkgedit-layer-frame = Frame
pkgedit-cover-none = No cover
pkgedit-data-select = Choose a data entry or a pipeline on the left, or add one with +.
pkgedit-debug-running = Script running
pkgedit-debug-stopped = Script not running
pkgedit-debug-title = Debug
pkgedit-layout-target = Edits
pkgedit-pipeline-inputs-title = Inputs
pkgedit-pipeline-params-title = Parameters
pkgedit-problem-error = Error
pkgedit-problem-warning = Warning
pkgedit-problems-more = { $count } more not shown
pkgedit-protect-all = Protect all
pkgedit-protect-none = Protect package.toml only
pkgedit-publish-check = Check
pkgedit-seal-status = Seal
pkgedit-side-toggle = Show or hide the side panel
pkgedit-sound-add-variant = Add a variant
pkgedit-sound-advance = Continue
pkgedit-sound-audition = Audition
pkgedit-sound-effects = Named effects
pkgedit-sound-effects-hint = [se=name] in a line plays the effect declared here.
pkgedit-sound-lines = Line events
pkgedit-sound-none = None
pkgedit-sound-open = Line starts
pkgedit-sound-se-add = Add an effect
pkgedit-sound-se-file = Choose a sound to add it
pkgedit-sound-se-invalid = An effect name uses letters, digits, _ and - only, and must not repeat an existing one.
pkgedit-sound-se-name = Name
pkgedit-sound-select = Choose an audio file on the left to audition it.
pkgedit-sound-typing = Typing sound
pkgedit-sound-typing-hint = Each character plays one of the variants; the values below set volume, pitch jitter and how often it plays.
pkgedit-sound-typing-none = No typing sound variants yet.
pkgedit-sound-used = Used by
pkgedit-stage-background = Background
pkgedit-stage-sample = Sample speaker and text
pkgedit-stop = Stop
pkgedit-tab-close = Close tab
pkgedit-volume = Audition volume
pkgedit-id = Package ID
pkgedit-sound-volume = Volume
pkgedit-sound-pitch-jitter = Pitch jitter
pkgedit-sound-every-n = Play every N characters
pkgedit-sound-min-interval = Minimum interval (ms)
pkgedit-sound-skip-punct = Skip punctuation

## Artist UX, Inspector Schema, Launcher Wizard, Assets & Publish
# View mode & chrome
pkgedit-mode-artist = Artist
pkgedit-mode-developer = Developer
pkgedit-tab-assets = Assets
pkgedit-inherited-parent = Inherited from parent
pkgedit-restore-default = Restore inherited
pkgedit-raw-fields = Raw fields
pkgedit-unknown-fields = Other fields
pkgedit-opt-enable = Enable
pkgedit-opt-remove = Remove
pkgedit-opt-edit = Edit
pkgedit-keep-pos = Keep visual position
pkgedit-link-edges = Lock all edges
pkgedit-unit-px = px
pkgedit-unit-pct = %
pkgedit-add-item = Add
pkgedit-remove-item = Remove
pkgedit-edit-nine-slice = Edit 9-slice
pkgedit-import-asset = Import
pkgedit-create-param = Create parameter
pkgedit-create-param-id = Parameter ID
pkgedit-unbind-now = Unbind to literal
pkgedit-param-bound-chip = Bound
pkgedit-builtin-fonts = System fonts
pkgedit-package-assets = Package assets

# 9-slice editor
pkgedit-9s-title = Nine-Slice Editor
pkgedit-9s-auto20 = Auto 20%
pkgedit-9s-zoom-fit = Fit
pkgedit-9s-preview-wide = Wide preview (320×90)
pkgedit-9s-preview-narrow = Narrow preview (140×120)
pkgedit-9s-no-image = Select an image to edit 9-slice guides
pkgedit-9s-close = Close

# Group titles
pkgedit-grp-basic = Basics
pkgedit-grp-layout = Layout & Spacing
pkgedit-grp-surface = Surface & Fill
pkgedit-grp-border = Border
pkgedit-grp-typography = Typography
pkgedit-grp-motion = Motion & Reveal
pkgedit-grp-effects = Effects & Shadows
pkgedit-grp-advanced = Advanced

# Edges & corners
pkgedit-edge-top = Top
pkgedit-edge-right = Right
pkgedit-edge-bottom = Bottom
pkgedit-edge-left = Left
pkgedit-corner-tl = Top-left
pkgedit-corner-tr = Top-right
pkgedit-corner-br = Bottom-right
pkgedit-corner-bl = Bottom-left

# Color roles
pkgedit-role-box = Box
pkgedit-role-border = Border
pkgedit-role-accent = Accent
pkgedit-role-text = Text
pkgedit-role-name = Name
pkgedit-role-name-text = Name text

# Sections & optional tables
pkgedit-sec-box = Box
pkgedit-sec-reveal = Reveal
pkgedit-sec-punct = Punctuation pauses
pkgedit-sec-entrance = Entrance
pkgedit-sec-reply = Reply quote
pkgedit-sec-sweep = Surface sweep
pkgedit-sec-avatar = Avatar
pkgedit-sec-chat = Live chat
pkgedit-opt-frame = 9-slice frame
pkgedit-opt-gradient = Gradient
pkgedit-opt-shadow = Shadow
pkgedit-opt-text-shadow = Text shadow
pkgedit-opt-stroke = Text outline
pkgedit-opt-tail = Speech tail
pkgedit-opt-responsive = Responsive layouts
pkgedit-opt-fonts-latin = Latin fallback font
pkgedit-opt-exit = Exit transition
pkgedit-opt-light = Glyph light
pkgedit-opt-scramble = Text scramble
pkgedit-opt-decor-motion = Idle motion
pkgedit-opt-typography = Per-glyph typography
pkgedit-opt-name-plate = Name pill
pkgedit-opt-panel = History panel
pkgedit-opt-title = Panel title
pkgedit-opt-event = Event rows
pkgedit-opt-badge = Amount badge
pkgedit-opt-separator = Speaker separator
pkgedit-opt-recede = Older row fade

# Field labels
pkgedit-field-appearance = Appearance
pkgedit-field-accent = Accent
pkgedit-field-surface = Surface
pkgedit-field-text-color = Text color
pkgedit-field-fill-color = Fill color
pkgedit-field-border-color = Border color
pkgedit-field-inner-border-color = Inner border color
pkgedit-field-glow = Glow color
pkgedit-field-ring-color = Ring color
pkgedit-field-name-color = Name color
pkgedit-field-time-color = Time color
pkgedit-field-bubble-color = Bubble fill
pkgedit-field-icon-color = Icon color
pkgedit-field-initial-color = Initial color
pkgedit-field-font-file = Font file
pkgedit-field-font-families = Font families
pkgedit-field-font-family = Font family
pkgedit-field-font-weight = Weight
pkgedit-field-font-size = Font size
pkgedit-field-font-role = Font role
pkgedit-field-region = Region size
pkgedit-field-overscan = Overscan
pkgedit-field-padding = Padding
pkgedit-field-padding-xy = Padding (X / Y)
pkgedit-field-margin = Margin
pkgedit-field-inset = Inset
pkgedit-field-overflow = Overflow
pkgedit-field-overflow-auto-ms = Auto page delay
pkgedit-field-background = Background
pkgedit-field-width-fraction = Width fraction
pkgedit-field-radius = Corner radius
pkgedit-field-radii = Corner radii
pkgedit-field-contour = Contour
pkgedit-field-border-width = Border width
pkgedit-field-border-widths = Border widths
pkgedit-field-border-style = Border style
pkgedit-field-inner-border-width = Inner border width
pkgedit-field-ring-width = Ring width
pkgedit-field-glow-blur = Glow blur
pkgedit-field-shadows = Shadows
pkgedit-field-material = Material
pkgedit-field-border-material = Border material
pkgedit-field-shader = Shader
pkgedit-field-side = Side
pkgedit-field-tail-at = Position
pkgedit-field-tail-length = Tail length
pkgedit-field-tail-lean = Tip lean
pkgedit-field-tail-shadow = Mirror shadow
pkgedit-field-width = Width
pkgedit-field-height = Height
pkgedit-field-line-height = Line height
pkgedit-field-letter-spacing = Letter spacing
pkgedit-field-align = Alignment
pkgedit-field-visible = Visible
pkgedit-field-enabled = Enabled
pkgedit-field-anchor = Anchor
pkgedit-field-offset = Offset
pkgedit-field-rotate = Rotation
pkgedit-field-opacity = Opacity
pkgedit-field-size = Size
pkgedit-field-image = Image
pkgedit-field-image-size = Image size
pkgedit-field-variants = Variants
pkgedit-field-glyph = Glyph
pkgedit-field-motion = Motion
pkgedit-field-bob-px = Bob distance
pkgedit-field-period-s = Cycle period
pkgedit-field-frames = Frames
pkgedit-field-fps = FPS
pkgedit-field-base-ms = Base delay
pkgedit-field-cjk-factor = CJK factor
pkgedit-field-space-ms = Space delay
pkgedit-field-comma-ms = Comma pause
pkgedit-field-stop-ms = Period pause
pkgedit-field-ellipsis-ms = Ellipsis pause
pkgedit-field-entrance = Entrance
pkgedit-field-scope = Scope
pkgedit-field-duration-ms = Duration
pkgedit-field-ease = Easing
pkgedit-field-intensity = Intensity
pkgedit-field-alphabet = Alphabet
pkgedit-field-interval-ms = Swap interval
pkgedit-field-entrance-ms = Entrance ms
pkgedit-field-exit-hold-ms = Exit hold ms
pkgedit-field-exit-ms = Exit ms
pkgedit-field-layer = Layer
pkgedit-field-when = Show when
pkgedit-field-motif = Motif
pkgedit-field-amplitude = Amplitude
pkgedit-field-phase = Phase
pkgedit-field-aspect-ratio = Aspect ratio
pkgedit-field-max-fraction = Max fraction
pkgedit-field-min-window = Min window
pkgedit-field-polygon = Polygon
pkgedit-field-responsive-rules = Breakpoint rules
pkgedit-field-slice = Slice insets
pkgedit-field-scale = Scale
pkgedit-field-slice-fill = Fill center
pkgedit-field-slice-repeat = Repeat edges
pkgedit-field-layout-inset = Reserve padding
pkgedit-field-gradient-kind = Gradient type
pkgedit-field-angle = Angle
pkgedit-field-center = Center
pkgedit-field-circle = Circular
pkgedit-field-gradient-stops = Color stops
pkgedit-field-dx = Offset X
pkgedit-field-dy = Offset Y
pkgedit-field-blur = Blur
pkgedit-field-history-layout = Row layout
pkgedit-field-group-speakers = Group speakers
pkgedit-field-hide-latest = Hide live line
pkgedit-field-gap = Row gap
pkgedit-field-row-padding = Row padding
pkgedit-field-column-inset = Column inset
pkgedit-field-name-weight = Name weight
pkgedit-field-name-width = Name column width
pkgedit-field-name-format = Name format
pkgedit-field-time-size = Time size
pkgedit-field-time-seconds = Show seconds
pkgedit-field-avatar-shape = Avatar shape
pkgedit-field-title-text = Title text
pkgedit-field-text-scale = Text scale
pkgedit-field-event-layout = Event layout
pkgedit-field-price-color = Price color target
pkgedit-field-fade = Fade ends
pkgedit-field-recede-step = Fade step
pkgedit-field-recede-floor = Min opacity
pkgedit-field-show-avatar = Show avatar
pkgedit-field-initial-scale = Initial scale
pkgedit-field-speaker-initial = Tint initial only
pkgedit-field-glyph-scales = Glyph scales
pkgedit-field-shake-px = Shake amplitude
pkgedit-field-shake-hz = Shake frequency
pkgedit-field-wave-px = Wave amplitude
pkgedit-field-wave-period = Wave period
pkgedit-field-jump-px = Jump height
pkgedit-field-jump-period = Jump period
pkgedit-field-pulse-amount = Pulse amount
pkgedit-field-pulse-period = Pulse period
pkgedit-field-flicker-amount = Flicker amount
pkgedit-field-flicker-hz = Flicker frequency
pkgedit-field-rainbow-period = Rainbow period
pkgedit-field-screen-shake-px = Screen shake
pkgedit-field-contrast-guard = Contrast guard

# Enum labels
pkgedit-enum-light = Light
pkgedit-enum-dark = Dark
pkgedit-enum-scroll = Scroll
pkgedit-enum-clip = Clip
pkgedit-enum-page = Page
pkgedit-enum-ticker = Ticker
pkgedit-enum-solid = Solid
pkgedit-enum-dashed = Dashed
pkgedit-enum-dotted = Dotted
pkgedit-enum-start = Start
pkgedit-enum-center = Center
pkgedit-enum-end = End
pkgedit-enum-none = None
pkgedit-enum-bob = Bob
pkgedit-enum-blink = Blink
pkgedit-enum-pulse = Pulse
pkgedit-enum-fade = Fade
pkgedit-enum-pop = Pop
pkgedit-enum-slide-up = Slide up
pkgedit-enum-slide-left = Slide left
pkgedit-enum-slide-right = Slide right
pkgedit-enum-drop = Drop
pkgedit-enum-stamp = Stamp
pkgedit-enum-unfold = Unfold
pkgedit-enum-tilt = Tilt
pkgedit-enum-glyph = Per glyph
pkgedit-enum-text = Whole line
pkgedit-enum-below = Below box
pkgedit-enum-above = Above box
pkgedit-enum-always = Always
pkgedit-enum-speaker = With speaker
pkgedit-enum-display = Display only
pkgedit-enum-body = Body
pkgedit-enum-name = Name
pkgedit-enum-accent = Accent
pkgedit-enum-float = Float
pkgedit-enum-breathe = Breathe
pkgedit-enum-linear = Linear
pkgedit-enum-radial = Radial
pkgedit-enum-circle = Circle
pkgedit-enum-square = Square
pkgedit-enum-stack = Stack
pkgedit-enum-inline = Inline
pkgedit-enum-smooth = Smooth
pkgedit-enum-gentle = Gentle
pkgedit-enum-overshoot = Overshoot
pkgedit-enum-bubble = Bubble
pkgedit-enum-card = Card
pkgedit-enum-notice = Notice
pkgedit-enum-fill = Fill
pkgedit-enum-border = Border
pkgedit-enum-badge = Badge

# Contours
pkgedit-contour-rounded = Rounded
pkgedit-contour-orbit = Orbit
pkgedit-contour-hud = HUD
pkgedit-contour-parchment = Parchment
pkgedit-contour-cinema = Cinema
pkgedit-contour-rpg = RPG
pkgedit-contour-slant = Slant
pkgedit-contour-cloud = Cloud
pkgedit-contour-chat = Chat
pkgedit-contour-comic = Comic
pkgedit-contour-terminal = Terminal
pkgedit-contour-pixel = Pixel
pkgedit-contour-sakura = Sakura
pkgedit-contour-ink = Ink
pkgedit-contour-ribbon = Ribbon
pkgedit-contour-seal = Seal

# Motifs
pkgedit-motif-rose = Rose
pkgedit-motif-moon = Moon
pkgedit-motif-leaf = Leaf
pkgedit-motif-jellyfish = Jellyfish
pkgedit-motif-lantern = Lantern
pkgedit-motif-citrus-slice = Citrus slice
pkgedit-motif-orbit = Orbit
pkgedit-motif-sparkle = Sparkle
pkgedit-motif-blossom = Blossom
pkgedit-motif-petal = Petal
pkgedit-motif-flourish = Flourish
pkgedit-motif-rays = Rays
pkgedit-motif-halftone = Halftone
pkgedit-motif-fold = Fold
pkgedit-motif-circuit = Circuit
pkgedit-motif-paper = Paper

# Artist diagnostics
pkgedit-diag-missing-asset = Referenced image or font file is missing; please re-select or import it
pkgedit-diag-invalid-color = Invalid color value; please use the color picker or hex format like #RRGGBB
pkgedit-diag-font-error = Font setting or font file could not be loaded; choose a valid font
pkgedit-diag-nine-slice = 9-slice insets exceed the image size or are invalid; adjust in the 9-slice editor
pkgedit-diag-shader = Shader or material preset has an error; check its target or source
pkgedit-diag-dependency = Base skin or dependency version could not be resolved; re-select the base skin in Package Info
pkgedit-diag-out-of-range = Value is out of the allowed range; adjust within bounds
pkgedit-diag-syntax = Configuration syntax error; check the highlighted section

# Design tree, decor presets, extended effects/materials/params & canvas
pkgedit-tree-dialogue = Dialogue
pkgedit-tree-history = History
pkgedit-tree-global = Global visual
pkgedit-tree-extended = Extended config
pkgedit-tree-modified = Modified locally
pkgedit-layer-box = Box & background
pkgedit-layer-tail = Speech tail
pkgedit-layer-reveal = Reveal & entrance
pkgedit-layer-reply = Reply quote
pkgedit-layer-sweep = Surface sweep
pkgedit-layer-param_checks = Contrast checks
pkgedit-decor-add-image = Image decor
pkgedit-decor-add-motif = Built-in motif
pkgedit-decor-add-text = Text / symbol
pkgedit-decor-add-shape = Shape
pkgedit-decor-layer-above = Above box
pkgedit-decor-layer-below = Below box
pkgedit-decor-toggle-layer = Toggle above/below
pkgedit-decor-pick-image = Choose package image
pkgedit-decor-text-prompt = Symbol or short label (≤8 chars)
pkgedit-ext-shaders = Preset Shader Effects
pkgedit-ext-materials = Preset Material Filters
pkgedit-ext-params = User Parameters & Presets
pkgedit-ext-apply = Apply
pkgedit-ext-shader-target = Effect target
pkgedit-ext-material-target = Material target
pkgedit-ext-save-preset = Save current params as preset
pkgedit-ext-preset-id = Preset ID
pkgedit-ext-preset-name = Preset display name
pkgedit-ext-add-param = New parameter
pkgedit-ext-param-id = Parameter ID
pkgedit-ext-param-type = Type
pkgedit-ext-param-default = Default value
pkgedit-ext-static-fallback = Static fallback
pkgedit-fx-sparkle-particles = Sparkle Particles
pkgedit-fx-breathing-glow = Breathing Glow
pkgedit-fx-scanline-crt = CRT Scanlines
pkgedit-fx-hologram-shimmer = Hologram Shimmer
pkgedit-fx-sakura-drift = Sakura Drift
pkgedit-fx-soft-vignette = Soft Vignette
pkgedit-fx-neon-pulse = Neon Pulse
pkgedit-mat-paper-grain = Paper Grain
pkgedit-mat-frosted-grain = Frosted Glass
pkgedit-mat-foil-sheen = Foil Sheen
pkgedit-mat-pencil-tooth = Pencil Tooth
pkgedit-mat-metallic-ink = Metallic Ink
pkgedit-mat-ink-dissolve = Ink Dissolve
pkgedit-mat-scan-reveal = Scan Reveal
pkgedit-stage-scenario = Test scenario
pkgedit-scenario-standard = Standard dialogue
pkgedit-scenario-long = Long name & multiline stress
pkgedit-scenario-no-speaker = No speaker
pkgedit-scenario-reply = Reply quote & @ mention
pkgedit-scenario-portrait = Portrait expression
pkgedit-scenario-history = History events panorama
pkgedit-scenario-custom = Custom text
pkgedit-greenscreen = OBS green screen
pkgedit-layout-auto = Auto-match layer
pkgedit-layout-overridden = Overridden by { $layer } at this size
pkgedit-layout-switch-to = Switch to { $layer }

# Launcher & 2-step Wizard
pkgedit-launcher-new-btn = New Package…
pkgedit-launcher-my-packages = My Packages
pkgedit-launcher-builtin-skins = Built-in Skins
pkgedit-launcher-search = Search installed packages…
pkgedit-launcher-filter-all = All
pkgedit-launcher-create-from = Create from this…
pkgedit-launcher-no-matches = No installed packages match your filter.
pkgedit-wizard-title = New Package Wizard
pkgedit-wizard-step1 = Step 1: Choose what to make
pkgedit-wizard-step2 = Step 2: Template & details
pkgedit-wizard-goal-skin = Make a Skin
pkgedit-wizard-goal-skin-desc = Visual appearance, box, fonts, portrait & effects (Artist Mode)
pkgedit-wizard-goal-sounds = Make a Sound Pack
pkgedit-wizard-goal-sounds-desc = Typing sounds, open/advance cues & named sound effects
pkgedit-wizard-goal-resources = Make an Asset / Font Pack
pkgedit-wizard-goal-resources-desc = Shareable fonts, images, or structured data files
pkgedit-wizard-goal-plugin = Developer Plugin
pkgedit-wizard-goal-plugin-desc = Lua scripting with custom UI & data pipelines (Developer Mode)
pkgedit-wizard-dev-variant = Plugin structure
pkgedit-wizard-next = Next
pkgedit-wizard-back = Back
pkgedit-wizard-create = Create & Start
pkgedit-wizard-template = Starter template
pkgedit-wizard-blank = Blank Canvas
pkgedit-wizard-blank-desc = Visible starter box with clean defaults
pkgedit-wizard-derive-mode = Start mode
pkgedit-wizard-inherit = Inherit (Recommended)
pkgedit-wizard-inherit-desc = Links base skin & dependencies; only saves your overrides
pkgedit-wizard-copy = Standalone Copy
pkgedit-wizard-copy-desc = Copies all assets & styles into a self-contained package
pkgedit-wizard-display-name = Display name
pkgedit-wizard-display-name-ph = My Skin
pkgedit-wizard-author = Author
pkgedit-wizard-author-ph = Your name
pkgedit-wizard-license = License
pkgedit-wizard-license-custom = Custom…
pkgedit-wizard-license-ph = e.g. CC-BY-4.0 or All Rights Reserved
pkgedit-wizard-advanced-id = Advanced: Custom Package ID
pkgedit-wizard-id-auto = Auto-generated ID

# Assets Library
pkgedit-assets-title = Assets Library
pkgedit-files-view-assets = Assets
pkgedit-files-view-code = Files & Code
pkgedit-assets-filter-all = All
pkgedit-assets-filter-images = Images
pkgedit-assets-filter-fonts = Fonts
pkgedit-assets-filter-audio = Audio
pkgedit-assets-filter-other = Other
pkgedit-assets-unused-only = Unused only
pkgedit-assets-search = Filter assets…
pkgedit-assets-none = No assets match the current filter.
pkgedit-assets-refs-count = { $count } refs
pkgedit-assets-unused-badge = Unused
pkgedit-assets-apply-9slice = Use as Dialogue 9-slice Frame
pkgedit-assets-apply-decor = Add as Decor
pkgedit-assets-apply-portrait = Set as Portrait
pkgedit-assets-apply-cover = Set as Cover
pkgedit-assets-apply-font-body = Set as Body Font
pkgedit-assets-apply-font-name = Set as Name Font
pkgedit-assets-apply-font-accent = Set as Accent Font
pkgedit-assets-font-specimen = Aa 永 123
pkgedit-assets-rename-label = New path
pkgedit-assets-select-hint = Select an asset card to inspect details and quick actions.

# Package Info & Publish Tiers
pkgedit-pkg-capture-cover = Capture Canvas as Cover
pkgedit-pkg-import-cover = Import Cover…
pkgedit-pkg-other-locales = Other languages
pkgedit-pkg-base-none = None (Standalone)
pkgedit-pkg-tags-official = Categories
pkgedit-pkg-tags-custom = Custom tags (comma-separated)
pkgedit-pkg-created-today = Today
pkgedit-pkg-advanced-section = Advanced: Capabilities & Dependencies
pkgedit-tag-classic = Classic
pkgedit-tag-streaming = Streaming
pkgedit-tag-game = Game
pkgedit-tag-retro = Retro
pkgedit-tag-cute = Cute
pkgedit-tag-elegant = Elegant
pkgedit-tag-minimal = Minimal
pkgedit-publish-stage1 = 1. Pre-publish Checklist
pkgedit-publish-stage2 = 2. Distribution & Protection
pkgedit-publish-stage3 = 3. Export Package
pkgedit-publish-locate-fix = Locate & Fix
pkgedit-publish-warn-cover = No cover image set
pkgedit-publish-warn-author = Author name is empty
pkgedit-publish-warn-license = License is empty
pkgedit-publish-warn-unused = { $count } unused asset(s) in package
pkgedit-publish-jump-assets = Review in Assets
pkgedit-publish-jump-package = Edit in Package Info
pkgedit-publish-summary = Ready · { $files } files · { $size }
pkgedit-tier-open-title = Open Share
pkgedit-tier-open-desc = Unsigned; anyone can open and edit everything
pkgedit-tier-standard-title = Standard Publish
pkgedit-tier-standard-desc = Signed; protects package.toml while keeping styles remixable
pkgedit-tier-locked-title = Locked Release
pkgedit-tier-locked-desc = Signed; locks manifest, styles & all assets read-only
pkgedit-tier-apply-open = Use Open Share
pkgedit-tier-apply-standard = Sign Standard
pkgedit-tier-apply-locked = Sign Locked
pkgedit-tier-active = Current
pkgedit-publish-advanced = Advanced Signing Options
pkgedit-dependencies-none = No dependencies declared.
