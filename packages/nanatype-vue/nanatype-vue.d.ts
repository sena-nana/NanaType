// TypeScript declarations for NanaType Vue 3 SFCs (`<script setup lang="ts">`)
// Skin Kit v1 · Typed Host Bindings · Scripted Plugin Runtime API

// ---------------------------------------------------------------------------
// Localized Metadata & Static SFC Macros
// ---------------------------------------------------------------------------

export type LocaleCode = "zh-CN" | "zh-TW" | "en-US" | "ja-JP" | (string & {});

export type LocalizedText = string | Partial<Record<LocaleCode, string>>;

export interface NanaMeta {
  name?: LocalizedText;
  description?: LocalizedText;
  /** Built-in or external template ID overridden by this SFC (e.g. `"nanatype.now_playing"`). */
  overrides?: string;
  /** Default logical overlay dimensions `[width, height]`. */
  default_size?: [number, number];
  defaultSize?: [number, number];
  /** Extra outer padding margin in logical pixels for shadows/glows. */
  overscan?: number;
  supports_vertical?: boolean;
  supportsVertical?: boolean;
  /** Window resize behavior: `"reflow"` (default) or `"scale"` for fixed compositions. */
  fit?: "reflow" | "scale";
}

export interface NanaEnumOption {
  id: string;
  name?: LocalizedText;
}

export interface NanaBoolParamSpec {
  type: "bool";
  default: boolean;
  name?: LocalizedText;
  description?: LocalizedText;
  group?: string;
  order?: number;
}

export interface NanaNumberParamSpec {
  type: "number";
  default: number;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  name?: LocalizedText;
  description?: LocalizedText;
  group?: string;
  order?: number;
}

export interface NanaColorParamSpec {
  type: "color";
  default: string;
  alpha?: boolean;
  name?: LocalizedText;
  description?: LocalizedText;
  group?: string;
  order?: number;
}

export interface NanaEnumParamSpec {
  type: "enum";
  default: string;
  options: NanaEnumOption[];
  name?: LocalizedText;
  description?: LocalizedText;
  group?: string;
  order?: number;
}

export interface NanaTextParamSpec {
  type: "text";
  default: string;
  max_len?: number;
  allow_empty?: boolean;
  name?: LocalizedText;
  description?: LocalizedText;
  group?: string;
  order?: number;
}

export type NanaParamSpec =
  | NanaBoolParamSpec
  | NanaNumberParamSpec
  | NanaColorParamSpec
  | NanaEnumParamSpec
  | NanaTextParamSpec;

export type NanaParamValue = boolean | number | string;

export interface NanaPresetSpec {
  name: LocalizedText;
  order?: number;
  values: Record<string, NanaParamValue>;
}

export interface NanaParamGroupSpec {
  name: LocalizedText;
  order?: number;
}

export declare function defineMeta(meta: NanaMeta): void;
export declare function defineParams<T extends Record<string, NanaParamSpec>>(params: T): T;
export declare function definePresets(presets: Record<string, NanaPresetSpec>): void;
export declare function defineParamGroups(groups: Record<string, NanaParamGroupSpec>): void;

// ---------------------------------------------------------------------------
// Scripted Plugin Runtime API (`capabilities = ["template", "script"]`)
// ---------------------------------------------------------------------------

export interface ComputedRef<T = unknown> {
  readonly value: T;
}

export type NanaScalar = boolean | number | string;
export type NanaBindingValue =
  | NanaScalar
  | null
  | Array<Record<string, NanaScalar>>;

/**
 * Declare reactive plugin state. Mutating top-level properties triggers
 * fine-grained per-key updates for `state.<key>` template bindings.
 */
export declare function reactive<
  T extends Record<string, NanaBindingValue | ComputedRef<NanaBindingValue>>,
>(initial: T): T;

/**
 * Declare a derived reactive binding read from `state` or host snapshots.
 */
export declare function computed<T>(getter: () => T): ComputedRef<T>;

export type NanaEventType =
  | "init"
  | "line_start"
  | "line_end"
  | "speaking"
  | "expression"
  | "portrait"
  | "shake"
  | "vts"
  | "chat_message"
  | "danmaku"
  | "superchat"
  | "gift"
  | "media_update"
  | "lyric_line"
  | "param_change"
  | "command"
  | "tick";

export interface NanaInitEvent {
  type: "init";
}

export interface NanaTickEvent {
  type: "tick";
  now_ms: number;
}

export interface NanaLineStartEvent {
  type: "line_start";
  id: number;
  text: string;
  markup: string;
  speaker: string;
}

export interface NanaLineEndEvent {
  type: "line_end";
  id: number;
}

export interface NanaSpeakingEvent {
  type: "speaking";
  speaking: boolean;
}

export interface NanaExpressionEvent {
  type: "expression";
  name: string;
  intensity?: number | null;
}

export interface NanaPortraitEvent {
  type: "portrait";
  variant: string;
}

export interface NanaShakeEvent {
  type: "shake";
  amp: number;
  ms: number;
}

export interface NanaVtsEvent {
  type: "vts";
  action: unknown;
}

export interface NanaChatMessageEvent {
  type: "chat_message";
  platform: "blivechat" | "laplace" | "comet" | "twitch" | (string & {});
  author: string;
  text: string;
}

export interface NanaDanmakuEvent {
  type: "danmaku";
  platform: "blivechat" | "laplace" | "comet" | "twitch" | (string & {});
  author: string;
  text: string;
  guard: number;
}

export interface NanaSuperchatEvent {
  type: "superchat";
  platform: "blivechat" | "laplace" | "comet" | "twitch" | (string & {});
  author: string;
  text: string;
  price: number;
}

export interface NanaGiftEvent {
  type: "gift";
  platform: "blivechat" | "laplace" | "comet" | "twitch" | (string & {});
  author: string;
  text: string;
  gift: string;
  num: number;
  coin: number;
  price: number;
}

export interface NanaMediaUpdateEvent {
  type: "media_update";
  has_track: boolean;
  title: string;
  artist: string;
  album: string;
  app_name: string;
  status: string;
  playing: boolean;
  duration_ms: number;
  has_cover: boolean;
}

export interface NanaLyricLineEvent {
  type: "lyric_line";
  text: string;
  secondary: string;
  is_interlude: boolean;
}

export interface NanaParamChangeEvent {
  type: "param_change";
  skin: string;
}

export interface NanaCommandEvent {
  type: "command";
  id: string;
  payload?: unknown;
}

export interface NanaGenericEvent {
  type: string;
  [key: string]: unknown;
}

export type NanaHostEvent =
  | NanaInitEvent
  | NanaTickEvent
  | NanaCommandEvent
  | NanaLineStartEvent
  | NanaLineEndEvent
  | NanaSpeakingEvent
  | NanaExpressionEvent
  | NanaPortraitEvent
  | NanaShakeEvent
  | NanaVtsEvent
  | NanaChatMessageEvent
  | NanaDanmakuEvent
  | NanaSuperchatEvent
  | NanaGiftEvent
  | NanaMediaUpdateEvent
  | NanaLyricLineEvent
  | NanaParamChangeEvent
  | NanaGenericEvent;

/**
 * Subscribe to a host event. Only subscribed event types are dispatched into the
 * Wasm runtime (unsubscribed events are dropped by the host bitmask filter).
 */
export declare function onEvent(
  eventType: NanaEventType | (string & {}),
  handler: (event: NanaHostEvent) => void,
): void;
export declare function onEvent(handler: (event: NanaHostEvent) => void): void;

export interface NanaTickInfo {
  nowMs: number;
  dtMs: number;
}

/**
 * Register a 1 Hz host tick callback (clamped by the host; no `requestAnimationFrame`).
 */
export declare function onTick(
  handler: (tick: NanaTickInfo) => void,
  intervalMs?: number,
): void;

export interface NanaCommandOptions {
  label?: LocalizedText;
}

/**
 * Declare a local command triggered by `@click="<id>"` or the plugin panel.
 */
export declare function defineCommand(
  id: string,
  handler: (event: NanaCommandEvent) => void,
  label?: LocalizedText | NanaCommandOptions,
): void;

export type NanaDataQuery =
  | { kind: "info" }
  | { kind: "whole" }
  | { kind: "lines"; start: number; count: number }
  | { kind: "pointer"; pointer: string }
  | { kind: "slice"; pointer: string; start: number; count: number }
  | { kind: "glyph"; char: string };

/**
 * Query declared read-only data from `package.toml` (`[data.<id>]`).
 */
export declare function useData<T = unknown>(id: string, query?: NanaDataQuery): T;

/** `[r, g, b, a]` in `0..=255` or CSS hex (`"#rrggbb"` / `"#rrggbbaa"`). */
export type NanaCanvasColor = [number, number, number, number] | string;

export interface NanaCanvasContext {
  clear(color?: NanaCanvasColor): void;
  rect(
    x: number,
    y: number,
    width: number,
    height: number,
    color: NanaCanvasColor,
    radius?: number,
  ): void;
  roundRect(
    x: number,
    y: number,
    width: number,
    height: number,
    radius: number,
    color: NanaCanvasColor,
  ): void;
  circle(cx: number, cy: number, radius: number, color: NanaCanvasColor): void;
  line(
    x1: number,
    y1: number,
    x2: number,
    y2: number,
    color: NanaCanvasColor,
    width?: number,
  ): void;
  polyline(
    points: ReadonlyArray<readonly [number, number]>,
    color: NanaCanvasColor,
    width?: number,
    closed?: boolean,
  ): void;
  text(
    x: number,
    y: number,
    text: string,
    color: NanaCanvasColor,
    size?: number,
  ): void;
}

/**
 * Bind a `<NanaCanvas id="<canvasId>">` draw callback or return a direct canvas context
 * backed by the host's packed binary `DrawCommand` buffer (`NCAN`).
 */
export declare function drawCanvas(
  painter: (ctx: NanaCanvasContext) => void,
): { id: string; commandCount: number };
export declare function drawCanvas(canvasId: string): NanaCanvasContext;
export declare function drawCanvas(
  canvasId: string,
  width: number,
  height: number,
): NanaCanvasContext;
export declare function drawCanvas(
  canvasId: string,
  painter: (ctx: NanaCanvasContext) => void,
): { id: string; commandCount: number };
export declare function drawCanvas(
  canvasId: string,
  width: number,
  height: number,
  painter: (ctx: NanaCanvasContext) => void,
): { id: string; commandCount: number };

/**
 * Explicitly export a computed, getter, or scalar/list value binding as `state.<key>`
 * (and read-only `plugin.<pkg>.<key>` across other packages).
 */
export declare function exportBinding<T extends NanaBindingValue>(
  key: string,
  getter: () => T,
): void;
export declare function exportBinding<T extends NanaBindingValue>(
  key: string,
  computedRef: ComputedRef<T>,
): void;
export declare function exportBinding<T extends NanaBindingValue>(
  key: string,
  value: T,
): void;

// ---------------------------------------------------------------------------
// Typed Host Data Bindings
// ---------------------------------------------------------------------------

export interface NanaChatItem {
  user: string;
  name: string;
  avatar: string;
  has_avatar: boolean;
  text: string;
  has_text: boolean;
  kind: string;
  platform: string;
  amount: string;
  gift: string;
  num: number;
  price: number;
  tier: number;
  guard: number;
  at_ms: number;
  remaining_ms: number;
  remaining: number;
  fresh: boolean;
}

export interface NanaVoteOptionItem {
  index: number;
  label: string;
  count: number;
  share: number;
  leading: boolean;
}

export interface NanaVoteBinding {
  active: boolean;
  open: boolean;
  closed: boolean;
  has_timer: boolean;
  has_leader: boolean;
  title: string;
  leader: string;
  total: number;
  option_count: number;
  remaining_ms: number;
  options: NanaVoteOptionItem[];
}

export interface NanaSongItem {
  index: number;
  song: string;
  text: string;
  user: string;
  name: string;
  avatar: string;
  has_avatar: boolean;
  at_ms: number;
}

export interface NanaKeywordItem {
  index: number;
  word: string;
  label: string;
  count: number;
  share: number;
  leading: boolean;
}

export interface NanaChatBinding {
  superchats: NanaChatItem[];
  supporters: NanaChatItem[];
  messages: NanaChatItem[];
  has_superchats: boolean;
  has_supporters: boolean;
  has_messages: boolean;
  has_gift: boolean;
  has_member: boolean;
  has_superchat: boolean;
  has_latest: boolean;
  superchat_count: number;
  superchat_total: number;
  gift_count: number;
  gift_total: number;
  member_count: number;
  member_total: number;
  revenue_total: number;
  message_count: number;
  gift: NanaChatItem;
  member: NanaChatItem;
  superchat: NanaChatItem;
  latest: NanaChatItem;
  vote: NanaVoteBinding;
  songs: NanaSongItem[];
  has_songs: boolean;
  song_count: number;
  has_now_song: boolean;
  now_song: NanaSongItem;
  keywords: NanaKeywordItem[];
  has_keywords: boolean;
  keyword_total: number;
}

export interface NanaMediaBinding {
  title: string;
  artist: string;
  album: string;
  status: "playing" | "paused" | "stopped";
  app_name: string;
  cover: string;
  cover_accent: string;
  has_cover: boolean;
  playing: boolean;
  paused: boolean;
  has_track: boolean;
  position_ms: number;
  duration_ms: number;
  progress: number;
}

export interface NanaLyricLineItem {
  text: string;
  secondary: string;
  active: boolean;
  past: boolean;
  index: number;
}

export interface NanaLyricsBinding {
  current: string;
  current_doc: unknown;
  secondary: string;
  next: string;
  lines: NanaLyricLineItem[];
  has_lyrics: boolean;
  has_synced: boolean;
  has_secondary: boolean;
  is_interlude: boolean;
}

export interface NanaDialogueBinding {
  document: unknown;
  text: string;
  speaker: {
    name: string;
    color: string;
  };
  reply: {
    text: string;
    author: string;
    avatar: string;
  };
  has_speaker: boolean;
  has_portrait: boolean;
  has_reply: boolean;
  waiting: boolean;
  visible: boolean;
  empty: boolean;
  portrait: string;
}

export interface NanaHistoryItem {
  speaker: string;
  text: string;
  document: unknown;
}

export interface NanaHistoryBinding {
  items: NanaHistoryItem[];
  title: string;
  has_items: boolean;
}

export interface NanaPartnerBinding {
  document: unknown;
  doc: unknown;
  text: string;
  name: string;
  speaker: {
    name: string;
    color: string;
  };
  accent: string;
  has_speaker: boolean;
  waiting: boolean;
  visible: boolean;
  connected: boolean;
  speaking: boolean;
  typing: boolean;
  portrait: string;
  avatar: string;
  seat: number;
}

export interface NanaClockBinding {
  time: string;
  time_seconds: string;
  date: string;
  hour: number;
  minute: number;
  second: number;
  weekday: number;
  unix_ms: number;
  session_ms: number;
}

export interface NanaTodoItem {
  index: number;
  text: string;
  done: boolean;
}

export interface NanaStreamBinding {
  todos: NanaTodoItem[];
  has_todos: boolean;
  todo_count: number;
  todo_done: number;
  todo_progress: number;
  counter: {
    label: string;
    has_label: boolean;
    value: number;
  };
  countdown: {
    label: string;
    has_label: boolean;
    remaining_ms: number;
    total_ms: number;
    progress: number;
    active: boolean;
    running: boolean;
    paused: boolean;
    done: boolean;
  };
  caption: {
    text: string;
    active: boolean;
    partial: boolean;
  };
  obs: {
    connected: boolean;
    scene: string;
  };
}

export interface NanaOverlayBinding {
  width: number;
  height: number;
  is_portrait: boolean;
  is_single_line: boolean;
  is_vertical: boolean;
}

export type NanaParamBindings = Record<string, NanaParamValue>;
export type NanaStateBindings = Record<string, unknown>;

/**
 * Read-only reactive bindings exported by an active script package,
 * accessed in templates as `plugin.<pkg>.<key>` (including dotted package IDs
 * such as `plugin.example.counter.count` in template expressions, or
 * `plugin["example.counter"].count` in TypeScript).
 */
export type NanaPluginPackageBindings = Readonly<
  Record<string, NanaBindingValue | undefined>
>;

/**
 * Read-only cross-package binding namespace (`plugin.<pkg>.<key>`).
 */
export type NanaPluginBindings = Readonly<
  Record<string, NanaPluginPackageBindings | undefined>
>;

export interface NanaHostBindings {
  chat: NanaChatBinding;
  media: NanaMediaBinding;
  lyrics: NanaLyricsBinding;
  dialogue: NanaDialogueBinding;
  history: NanaHistoryBinding;
  partner: NanaPartnerBinding;
  clock: NanaClockBinding;
  stream: NanaStreamBinding;
  param: NanaParamBindings;
  overlay: NanaOverlayBinding;
  state: NanaStateBindings;
  readonly plugin: NanaPluginBindings;
}

// ---------------------------------------------------------------------------
// Skin Kit v1 Components (14 locked components) & Layout Primitives
// ---------------------------------------------------------------------------

export type KitVariant =
  | "default"
  | "muted"
  | "accent"
  | "warning"
  | "danger"
  | "subtle"
  | (string & {});

export type KitDensity = "compact" | "normal" | "roomy";

export type NanaSizeSpec = number | "auto" | "fill" | `${number}px` | `${number}%` | (string & {});

export type NanaAxisAlign = "start" | "center" | "end" | "stretch" | "flex-start" | "flex-end";
export type NanaJustifyContent =
  | "start"
  | "center"
  | "end"
  | "space-between"
  | "space_between"
  | "space-around"
  | "space_around"
  | "flex-start"
  | "flex-end";
export type NanaTextAlign = "start" | "left" | "center" | "end" | "right";

export type NanaSurfaceRole =
  | "primary"
  | "card"
  | "pill"
  | "panel"
  | "track"
  | "fill"
  | "transparent"
  | `custom:${string}`
  | (string & {});

export type NanaTextRole =
  | "body"
  | "heading"
  | "caption"
  | "meta"
  | `custom:${string}`
  | (string & {});

export interface NanaLayoutProps {
  id?: string;
  class?: string;
  width?: NanaSizeSpec;
  height?: NanaSizeSpec;
  minWidth?: number | string;
  "min-width"?: number | string;
  maxWidth?: number | string;
  "max-width"?: number | string;
  minHeight?: number | string;
  "min-height"?: number | string;
  maxHeight?: number | string;
  "max-height"?: number | string;
  flexGrow?: number | string;
  "flex-grow"?: number | string;
  flexShrink?: number | string;
  "flex-shrink"?: number | string;
  opacity?: number | string;
  rotate?: number | string;
  clip?: boolean;
}

export interface NanaKitBaseProps extends NanaLayoutProps {
  variant?: KitVariant;
  density?: KitDensity;
  onClick?: (...args: unknown[]) => void;
}

export type NanaVNodeChild = unknown;
export type NanaSlot = () => NanaVNodeChild;

export interface NanaComponent<P = object, S = Record<string, NanaSlot | undefined>> {
  new (): {
    $props: P;
    $slots: S;
  };
}

// 1. NanaFrame
export type NanaFrameProps = NanaKitBaseProps;
export interface NanaFrameSlots {
  default?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaFrame: NanaComponent<NanaFrameProps, NanaFrameSlots>;

// 2. NanaPanel
export interface NanaPanelProps extends NanaKitBaseProps {
  title?: string;
}
export interface NanaPanelSlots {
  default?: NanaSlot;
  title?: NanaSlot;
  footer?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaPanel: NanaComponent<NanaPanelProps, NanaPanelSlots>;

// 3. NanaCard
export interface NanaCardProps extends NanaKitBaseProps {
  title?: string;
}
export interface NanaCardSlots {
  default?: NanaSlot;
  leading?: NanaSlot;
  title?: NanaSlot;
  trailing?: NanaSlot;
  footer?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaCard: NanaComponent<NanaCardProps, NanaCardSlots>;

// 4. NanaBadge
export interface NanaBadgeProps extends NanaKitBaseProps {
  label?: string;
  text?: string;
  title?: string;
}
export interface NanaBadgeSlots {
  default?: NanaSlot;
  leading?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaBadge: NanaComponent<NanaBadgeProps, NanaBadgeSlots>;

// 5. NanaProgress
export interface NanaProgressProps extends NanaKitBaseProps {
  value?: number;
  progress?: number;
  max?: number;
  maxBind?: number;
  "max-bind"?: number;
  max_bind?: number;
  progressVariant?: "bar" | "ring";
  "progress-variant"?: "bar" | "ring";
  progress_variant?: "bar" | "ring";
  thickness?: number;
}
export interface NanaProgressSlots {
  decor?: NanaSlot;
}
export declare const NanaProgress: NanaComponent<NanaProgressProps, NanaProgressSlots>;

// 6. NanaDivider
export interface NanaDividerProps extends NanaKitBaseProps {
  thickness?: number;
  vertical?: boolean;
}
export interface NanaDividerSlots {
  decor?: NanaSlot;
}
export declare const NanaDivider: NanaComponent<NanaDividerProps, NanaDividerSlots>;

// 7. NanaAvatar
export interface NanaAvatarProps extends NanaKitBaseProps {
  src?: string;
  avatarUrl?: string;
  "avatar-url"?: string;
  avatar_url?: string;
  avatar?: string;
  avatarName?: string;
  "avatar-name"?: string;
  avatar_name?: string;
  name?: string;
  title?: string;
  label?: string;
  size?: number;
}
export interface NanaAvatarSlots {
  decor?: NanaSlot;
}
export declare const NanaAvatar: NanaComponent<NanaAvatarProps, NanaAvatarSlots>;

// 8. NanaHeader
export interface NanaHeaderProps extends NanaKitBaseProps {
  title?: string;
  subtitle?: string;
}
export interface NanaHeaderSlots {
  default?: NanaSlot;
  leading?: NanaSlot;
  title?: NanaSlot;
  subtitle?: NanaSlot;
  trailing?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaHeader: NanaComponent<NanaHeaderProps, NanaHeaderSlots>;

// 9. NanaListItem
export interface NanaListItemProps extends NanaKitBaseProps {
  title?: string;
  subtitle?: string;
  active?: boolean;
}
export interface NanaListItemSlots {
  default?: NanaSlot;
  leading?: NanaSlot;
  title?: NanaSlot;
  subtitle?: NanaSlot;
  trailing?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaListItem: NanaComponent<NanaListItemProps, NanaListItemSlots>;

// 10. NanaAlert
export interface NanaAlertProps extends NanaKitBaseProps {
  title?: string;
  text?: string;
}
export interface NanaAlertSlots {
  default?: NanaSlot;
  leading?: NanaSlot;
  title?: NanaSlot;
  trailing?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaAlert: NanaComponent<NanaAlertProps, NanaAlertSlots>;

// 11. NanaStat
export interface NanaStatProps extends NanaKitBaseProps {
  label?: string;
  title?: string;
  value?: string | number;
  delta?: string | number;
}
export interface NanaStatSlots {
  default?: NanaSlot;
  title?: NanaSlot;
  trailing?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaStat: NanaComponent<NanaStatProps, NanaStatSlots>;

// 12. NanaDialogue
export interface NanaDialogueProps extends NanaKitBaseProps {
  title?: string;
  text?: string;
}
export interface NanaDialogueSlots {
  default?: NanaSlot;
  title?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaDialogue: NanaComponent<NanaDialogueProps, NanaDialogueSlots>;

// 13. NanaLog
export interface NanaLogProps extends NanaKitBaseProps {
  feed?: "history" | "danmaku";
}
export interface NanaLogSlots {
  default?: NanaSlot;
  title?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaLog: NanaComponent<NanaLogProps, NanaLogSlots>;

// 14. NanaCanvas
export interface NanaCanvasProps extends NanaKitBaseProps {
  id: string;
}
export interface NanaCanvasSlots {
  default?: NanaSlot;
  decor?: NanaSlot;
}
export declare const NanaCanvas: NanaComponent<NanaCanvasProps, NanaCanvasSlots>;

// Layout & Primitive Elements
export interface NanaStackProps extends NanaLayoutProps {
  gap?: number | string;
  align?: NanaAxisAlign;
  justify?: NanaJustifyContent;
  wrap?: boolean;
  direction?: "row" | "column" | "col";
  reverse?: boolean;
  maxItems?: number;
  "max-items"?: number;
}
export declare const Row: NanaComponent<NanaStackProps, { default?: NanaSlot }>;
export declare const Col: NanaComponent<NanaStackProps, { default?: NanaSlot }>;
export declare const Column: NanaComponent<NanaStackProps, { default?: NanaSlot }>;

export interface NanaBoxProps extends NanaLayoutProps {
  surface?: NanaSurfaceRole;
}
export declare const Box: NanaComponent<NanaBoxProps, { default?: NanaSlot }>;
export declare const Overlay: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const Spacer: NanaComponent<NanaLayoutProps, Record<string, never>>;

export interface NanaMarqueeProps extends NanaLayoutProps {
  speed?: number;
  gap?: number;
  reverse?: boolean;
}
export declare const Marquee: NanaComponent<NanaMarqueeProps, { default?: NanaSlot }>;

export interface NanaTextProps extends NanaLayoutProps {
  text?: string | number | boolean;
  role?: NanaTextRole;
  color?: string;
  size?: number;
  align?: NanaTextAlign;
  maxLines?: number;
  "max-lines"?: number;
  max_lines?: number;
  ellipsis?: boolean;
}
export declare const Text: NanaComponent<NanaTextProps, { default?: NanaSlot }>;

export interface NanaRichTextProps extends NanaLayoutProps {
  bind: unknown;
  role?: NanaTextRole;
  revealMode?: "dialogue" | "lyrics_word_sync" | "lyrics-word-sync" | "lyrics_line" | "lyrics-line" | "instant";
  "reveal-mode"?: "dialogue" | "lyrics_word_sync" | "lyrics-word-sync" | "lyrics_line" | "lyrics-line" | "instant";
  maxLines?: number;
  "max-lines"?: number;
}
export declare const RichText: NanaComponent<NanaRichTextProps, Record<string, never>>;

export interface NanaImageProps extends NanaLayoutProps {
  src?: string;
  source?: string;
  fit?: "cover" | "contain" | "fill";
  radius?: number;
  fallback?: string;
  blur?: number;
  tint?: string;
}
export declare const Image: NanaComponent<NanaImageProps, Record<string, never>>;

export interface NanaPrimitiveProgressProps extends NanaLayoutProps {
  value: number;
  max?: number;
  maxBind?: number;
  "max-bind"?: number;
  variant?: "bar" | "ring";
  thickness?: number;
}
export declare const Progress: NanaComponent<NanaPrimitiveProgressProps, Record<string, never>>;

export interface NanaPrimitiveBadgeProps extends NanaLayoutProps {
  text?: string | number;
  surface?: NanaSurfaceRole;
  textRole?: NanaTextRole;
  "text-role"?: NanaTextRole;
  role?: NanaTextRole;
}
export declare const Badge: NanaComponent<NanaPrimitiveBadgeProps, { default?: NanaSlot }>;

export interface NanaPrimitiveDividerProps extends NanaLayoutProps {
  color?: string;
  thickness?: number;
  vertical?: boolean;
}
export declare const Divider: NanaComponent<NanaPrimitiveDividerProps, Record<string, never>>;

// Dialogue & Log Template Parts, Decor, Shader & External Component
export interface NanaLayerPartProps extends NanaLayoutProps {
  layer?: "below" | "above";
}
export interface NanaDialogueNameplateProps extends NanaLayoutProps {
  placement?: "anchored" | "column_start" | "column_end";
}
export interface NanaLogFrameProps extends NanaLayoutProps {
  feed?: "history" | "danmaku";
}
export interface NanaLogRowProps extends NanaLayoutProps {
  kind?: "stacked" | "inline" | "card" | "notice";
}
export interface NanaLogRowFieldProps extends NanaLayoutProps {
  field: "avatar" | "name" | "role" | "time" | "reply" | "text" | "icon" | "badge";
}
export interface NanaLogRowSectionProps extends NanaLayoutProps {
  section: "bubble" | "entry" | "header" | "quoted" | "marks";
}
export interface NanaDecorProps extends NanaLayoutProps {
  layer?: "below" | "above";
  [key: string]: unknown;
}
export interface NanaShaderProps extends NanaLayoutProps {
  shader: string;
  target?: string;
  active?: string;
  texture0?: unknown;
  texture1?: unknown;
  [key: string]: unknown;
}
export interface NanaExternalComponentProps extends NanaLayoutProps {
  plugin: string;
  name: string;
  [key: string]: unknown;
}

export declare const DialogueFrame: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const DialogueSurface: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const DialogueContent: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const DialogueText: NanaComponent<NanaLayoutProps, Record<string, never>>;
export declare const DialogueReply: NanaComponent<NanaLayoutProps, Record<string, never>>;
export declare const DialogueNameplate: NanaComponent<NanaDialogueNameplateProps, Record<string, never>>;
export declare const DialoguePortrait: NanaComponent<NanaLayoutProps, Record<string, never>>;
export declare const DialogueDecor: NanaComponent<NanaLayerPartProps, Record<string, never>>;
export declare const DialogueShaders: NanaComponent<NanaLayerPartProps, Record<string, never>>;
export declare const DialogueTail: NanaComponent<NanaLayerPartProps, Record<string, never>>;
export declare const DialogueContinue: NanaComponent<NanaLayoutProps, Record<string, never>>;
export declare const DialogueSweep: NanaComponent<NanaLayoutProps, Record<string, never>>;

export declare const LogFrame: NanaComponent<NanaLogFrameProps, { default?: NanaSlot }>;
export declare const LogPanel: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const LogDecor: NanaComponent<NanaLayerPartProps, Record<string, never>>;
export declare const LogTitle: NanaComponent<NanaLayoutProps, Record<string, never>>;
export declare const LogList: NanaComponent<NanaLayoutProps, { default?: NanaSlot }>;
export declare const LogRow: NanaComponent<NanaLogRowProps, { default?: NanaSlot }>;
export declare const LogRowField: NanaComponent<NanaLogRowFieldProps, Record<string, never>>;
export declare const LogRowSection: NanaComponent<NanaLogRowSectionProps, { default?: NanaSlot }>;
export declare const LogSearch: NanaComponent<NanaLayoutProps, Record<string, never>>;

export declare const Decor: NanaComponent<NanaDecorProps, Record<string, never>>;
export declare const Shader: NanaComponent<NanaShaderProps, Record<string, never>>;
export declare const Component: NanaComponent<NanaExternalComponentProps, Record<string, never>>;

// ---------------------------------------------------------------------------
// Global Ambient Declarations for Vue SFCs & Volar (`vue-tsc`)
// ---------------------------------------------------------------------------

declare global {
  const defineMeta: typeof import("@nanatype/vue").defineMeta;
  const defineParams: typeof import("@nanatype/vue").defineParams;
  const definePresets: typeof import("@nanatype/vue").definePresets;
  const defineParamGroups: typeof import("@nanatype/vue").defineParamGroups;

  const reactive: typeof import("@nanatype/vue").reactive;
  const computed: typeof import("@nanatype/vue").computed;
  const onEvent: typeof import("@nanatype/vue").onEvent;
  const onTick: typeof import("@nanatype/vue").onTick;
  const defineCommand: typeof import("@nanatype/vue").defineCommand;
  const useData: typeof import("@nanatype/vue").useData;
  const drawCanvas: typeof import("@nanatype/vue").drawCanvas;
  const exportBinding: typeof import("@nanatype/vue").exportBinding;

  const chat: NanaChatBinding;
  const media: NanaMediaBinding;
  const lyrics: NanaLyricsBinding;
  const dialogue: NanaDialogueBinding;
  const history: NanaHistoryBinding;
  const partner: NanaPartnerBinding;
  const clock: NanaClockBinding;
  const stream: NanaStreamBinding;
  const param: NanaParamBindings;
  const overlay: NanaOverlayBinding;
  const state: NanaStateBindings;
  /** Read-only cross-package bindings (`plugin.<pkg>.<key>`). */
  const plugin: NanaPluginBindings;

  const NanaFrame: typeof import("@nanatype/vue").NanaFrame;
  const NanaPanel: typeof import("@nanatype/vue").NanaPanel;
  const NanaCard: typeof import("@nanatype/vue").NanaCard;
  const NanaBadge: typeof import("@nanatype/vue").NanaBadge;
  const NanaProgress: typeof import("@nanatype/vue").NanaProgress;
  const NanaDivider: typeof import("@nanatype/vue").NanaDivider;
  const NanaAvatar: typeof import("@nanatype/vue").NanaAvatar;
  const NanaHeader: typeof import("@nanatype/vue").NanaHeader;
  const NanaListItem: typeof import("@nanatype/vue").NanaListItem;
  const NanaAlert: typeof import("@nanatype/vue").NanaAlert;
  const NanaStat: typeof import("@nanatype/vue").NanaStat;
  const NanaDialogue: typeof import("@nanatype/vue").NanaDialogue;
  const NanaLog: typeof import("@nanatype/vue").NanaLog;
  const NanaCanvas: typeof import("@nanatype/vue").NanaCanvas;

  const Row: typeof import("@nanatype/vue").Row;
  const Col: typeof import("@nanatype/vue").Col;
  const Column: typeof import("@nanatype/vue").Column;
  const Box: typeof import("@nanatype/vue").Box;
  const Overlay: typeof import("@nanatype/vue").Overlay;
  const Spacer: typeof import("@nanatype/vue").Spacer;
  const Marquee: typeof import("@nanatype/vue").Marquee;
  const Text: typeof import("@nanatype/vue").Text;
  const RichText: typeof import("@nanatype/vue").RichText;
  const Image: typeof import("@nanatype/vue").Image;
  const Progress: typeof import("@nanatype/vue").Progress;
  const Badge: typeof import("@nanatype/vue").Badge;
  const Divider: typeof import("@nanatype/vue").Divider;

  const DialogueFrame: typeof import("@nanatype/vue").DialogueFrame;
  const DialogueSurface: typeof import("@nanatype/vue").DialogueSurface;
  const DialogueContent: typeof import("@nanatype/vue").DialogueContent;
  const DialogueText: typeof import("@nanatype/vue").DialogueText;
  const DialogueReply: typeof import("@nanatype/vue").DialogueReply;
  const DialogueNameplate: typeof import("@nanatype/vue").DialogueNameplate;
  const DialoguePortrait: typeof import("@nanatype/vue").DialoguePortrait;
  const DialogueDecor: typeof import("@nanatype/vue").DialogueDecor;
  const DialogueShaders: typeof import("@nanatype/vue").DialogueShaders;
  const DialogueTail: typeof import("@nanatype/vue").DialogueTail;
  const DialogueContinue: typeof import("@nanatype/vue").DialogueContinue;
  const DialogueSweep: typeof import("@nanatype/vue").DialogueSweep;
  const LogFrame: typeof import("@nanatype/vue").LogFrame;
  const LogPanel: typeof import("@nanatype/vue").LogPanel;
  const LogDecor: typeof import("@nanatype/vue").LogDecor;
  const LogTitle: typeof import("@nanatype/vue").LogTitle;
  const LogList: typeof import("@nanatype/vue").LogList;
  const LogRow: typeof import("@nanatype/vue").LogRow;
  const LogRowField: typeof import("@nanatype/vue").LogRowField;
  const LogRowSection: typeof import("@nanatype/vue").LogRowSection;
  const LogSearch: typeof import("@nanatype/vue").LogSearch;
  const Decor: typeof import("@nanatype/vue").Decor;
  const Shader: typeof import("@nanatype/vue").Shader;
  const Component: typeof import("@nanatype/vue").Component;
}

export interface NanaGlobalComponents {
  NanaFrame: typeof NanaFrame;
  NanaPanel: typeof NanaPanel;
  NanaCard: typeof NanaCard;
  NanaBadge: typeof NanaBadge;
  NanaProgress: typeof NanaProgress;
  NanaDivider: typeof NanaDivider;
  NanaAvatar: typeof NanaAvatar;
  NanaHeader: typeof NanaHeader;
  NanaListItem: typeof NanaListItem;
  NanaAlert: typeof NanaAlert;
  NanaStat: typeof NanaStat;
  NanaDialogue: typeof NanaDialogue;
  NanaLog: typeof NanaLog;
  NanaCanvas: typeof NanaCanvas;
  Row: typeof Row;
  Col: typeof Col;
  Column: typeof Column;
  Box: typeof Box;
  Overlay: typeof Overlay;
  Spacer: typeof Spacer;
  Marquee: typeof Marquee;
  Text: typeof Text;
  RichText: typeof RichText;
  Image: typeof Image;
  Progress: typeof Progress;
  Badge: typeof Badge;
  Divider: typeof Divider;
  DialogueFrame: typeof DialogueFrame;
  DialogueSurface: typeof DialogueSurface;
  DialogueContent: typeof DialogueContent;
  DialogueText: typeof DialogueText;
  DialogueReply: typeof DialogueReply;
  DialogueNameplate: typeof DialogueNameplate;
  DialoguePortrait: typeof DialoguePortrait;
  DialogueDecor: typeof DialogueDecor;
  DialogueShaders: typeof DialogueShaders;
  DialogueTail: typeof DialogueTail;
  DialogueContinue: typeof DialogueContinue;
  DialogueSweep: typeof DialogueSweep;
  LogFrame: typeof LogFrame;
  LogPanel: typeof LogPanel;
  LogDecor: typeof LogDecor;
  LogTitle: typeof LogTitle;
  LogList: typeof LogList;
  LogRow: typeof LogRow;
  LogRowField: typeof LogRowField;
  LogRowSection: typeof LogRowSection;
  LogSearch: typeof LogSearch;
  Decor: typeof Decor;
  Shader: typeof Shader;
  Component: typeof Component;
}

declare module "vue" {
  export interface GlobalComponents extends NanaGlobalComponents {}
}

declare module "@vue/runtime-core" {
  export interface GlobalComponents extends NanaGlobalComponents {}
}
