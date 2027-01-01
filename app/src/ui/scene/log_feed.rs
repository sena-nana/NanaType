//! Declarative `<LogFeed>` host renderer: scrollable history & danmaku feed
//! with search, speaker grouping, fade-out, glide animations, and unified
//! surface rendering via [`render_surface_with_layers`].

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, Computed, Implicit, IntoView, Signal, Transition, computed, dynamic, each, signal,
    watch_effect, widget,
};
use nana_ui::runtime::{
    Activate, AnimatableProperty, FocusWithinChanged, IconButton, NodeStyle, PaintTransform,
    PointerHoverChanged, ScrollAxes, ScrollView, SizeChanged, Stack, Text, TextChanged, TextInput,
    TextInputState,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, ControlSize, CssGradient, Easing, FlexWrap, GradientStop,
    LayoutStyle, LengthSpec, LinearGradient, OverflowSpec, PointerEventsSpec, PositionSpec,
    TransformOrigin,
};
use nanatype_core::HistoryRow;
use nanatype_model::{Document, Entrance, Inline, Rgba8, SourceKind, Stroke};
use nanatype_skin::{
    AvatarShape, EventPriceColor, HistoryAlign, HistoryEase, HistoryEntrance, HistoryEventLayout,
    HistoryLayout, HistoryTitle, PreparedSkin, Skin,
};
use nanatype_style::{PartNode, PartTree};
use nanatype_template::{DecorLayer, Edges, LogFeedKind};

use super::super::dialogue::{self, Base, Timing, document};
use super::super::history::event_look::EventLook;
use super::super::history::selection::{
    follow_ups, log_presence, query, row_opacity, search_allowed_for, visible_rows,
};
use super::super::shader_effects::{
    RuntimeShaderAdmission, enter_scene_shader_admission, log_surface_layers,
};
use super::super::surface::{
    self, Surface, SurfaceLayers, affine, render_surface_with_layers, render_surface_with_layers_by,
};
use super::super::{ChromeStage, DisplayStage, LogStage, Stage, c};
use super::display_track::decor_states;
use super::style_runtime::{
    StylePatch, apply_node_text_style, apply_surface_style,
    css_decor_specs as project_css_decor_specs, host_motion_suppressed, host_part_env,
    host_part_states, host_style_revision, resolve_host_part_style,
};

pub fn local_hm(unix_ms: u64) -> String {
    local_time(unix_ms, false)
}

pub fn local_time(unix_ms: u64, seconds: bool) -> String {
    let offset = crate::localtime::offset_seconds();
    let secs = (unix_ms / 1000) as i64 + offset;
    let day = secs.rem_euclid(86_400);
    let hm = format!("{:02}:{:02}", day / 3600, (day % 3600) / 60);
    if seconds {
        format!("{hm}:{:02}", day % 60)
    } else {
        hm
    }
}

/// The curve a row settles on unless the skin picks another.
const ROW_EASE: Easing = Easing::CubicBezier([0.2, 0.8, 0.2, 1.0]);
/// Slow at both ends: paper, ink, water.
const ROW_GENTLE: Easing = Easing::CubicBezier([0.45, 0.05, 0.25, 1.0]);
/// Past its place by about a tenth, then back.
const ROW_OVERSHOOT: Easing = Easing::CubicBezier([0.3, 1.45, 0.5, 1.0]);
/// How long an older row takes to step back when a new one arrives.
const RECEDE_MS: u64 = 320;
/// A badge the stylesheet gives no corners is a pill.
const BADGE_RADIUS: f32 = 999.0;
pub(crate) const ROW_FADE_MS: u64 = 600;
pub(crate) const FADE_FRAME_SLACK_MS: u64 = 100;
/// Space between the rows of a group.
const GROUP_GAP: f32 = 8.0;
/// Space between avatar / name / time in an inline or stacked row.
const AVATAR_GAP: f32 = 10.0;
/// Space between header parts, inline icon/badge, and stacked header/bubble.
const ITEM_GAP: f32 = 6.0;
/// Vertical gap inside a boxed card between header and body.
const CARD_BODY_GAP: f32 = 4.0;
/// Tight gap between a quote line and its message bubble.
const QUOTE_GAP: f32 = 2.0;

fn history_direction(settings: &nanatype_settings::Settings) -> &'static str {
    match settings.history.direction {
        nanatype_settings::HistoryDirection::TopToBottom => "top_to_bottom",
        nanatype_settings::HistoryDirection::BottomToTop => "bottom_to_top",
    }
}

fn history_base_states(
    log: LogStage,
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    size: [f32; 2],
    reduced: bool,
) -> BTreeMap<String, String> {
    let filtering = query(log, chrome).is_some();
    let searchable = log.search_field.get().is_some();
    let open = log.search.get().is_some();
    host_part_states(
        size,
        reduced,
        [
            ("direction", history_direction(settings)),
            ("filtering", if filtering { "true" } else { "false" }),
            ("searchable", if searchable { "true" } else { "false" }),
            ("open", if open { "true" } else { "false" }),
        ],
    )
}

fn resolve_history_part(
    skin: &PreparedSkin,
    part: &str,
    states: &BTreeMap<String, String>,
    size: [f32; 2],
    reduced: bool,
) -> StylePatch {
    resolve_host_part_style(skin, "nana-history", part, states.clone(), size, reduced)
}

/// Whether the skin sizes something rows are measured by against the window:
/// those lengths become pixels as a row is built, so any resize rebuilds it.
fn rows_measure_the_window(skin: &PreparedSkin) -> bool {
    use nana_ui_core::StyleOp;
    let relative = |length: &Option<LengthSpec>| {
        matches!(
            length,
            Some(
                LengthSpec::Percent(_)
                    | LengthSpec::Viewport { .. }
                    | LengthSpec::PercentOffset { .. }
                    | LengthSpec::Calc(_)
            )
        )
    };
    let Some(contract) = skin.part_registry.contract_id_by_tag("nana-history") else {
        return false;
    };
    skin.compiled_style()
        .standard_declarations()
        .filter(|(part, _)| &part.contract == contract)
        .any(|(part, op)| match (part.name.as_ref(), op) {
            ("list" | "row", StyleOp::Gap(length) | StyleOp::RowGap(length)) => relative(length),
            ("avatar", StyleOp::Width(length) | StyleOp::Height(length)) => relative(length),
            (
                "bubble" | "name-surface",
                StyleOp::Padding(length)
                | StyleOp::PaddingTop(length)
                | StyleOp::PaddingRight(length)
                | StyleOp::PaddingBottom(length)
                | StyleOp::PaddingLeft(length),
            ) => relative(length),
            _ => false,
        })
}

fn resolved_length_px(
    value: Option<LengthSpec>,
    percent_base: f32,
    viewport: [f32; 2],
) -> Option<f32> {
    value
        .and_then(|value| {
            value.resolve_with(
                Some(percent_base.max(0.0)),
                Some((viewport[0].max(0.0), viewport[1].max(0.0))),
            )
        })
        .filter(|value| value.is_finite())
}

fn horizontal_padding_px(
    layout: &LayoutStyle,
    percent_base: f32,
    viewport: [f32; 2],
) -> [Option<f32>; 2] {
    let uniform = resolved_length_px(layout.padding, percent_base, viewport);
    [
        resolved_length_px(layout.padding_left, percent_base, viewport).or(uniform),
        resolved_length_px(layout.padding_right, percent_base, viewport).or(uniform),
    ]
}

fn horizontal_margin_px(
    layout: &LayoutStyle,
    percent_base: f32,
    viewport: [f32; 2],
) -> [Option<f32>; 2] {
    let uniform = resolved_length_px(layout.margin, percent_base, viewport);
    [
        resolved_length_px(layout.margin_left, percent_base, viewport).or(uniform),
        resolved_length_px(layout.margin_right, percent_base, viewport).or(uniform),
    ]
}

fn horizontal_fallback(pair: [Option<f32>; 2], fallback_left: f32, fallback_right: f32) -> f32 {
    pair[0].unwrap_or(fallback_left).max(0.0) + pair[1].unwrap_or(fallback_right).max(0.0)
}

fn resolved_gap_px(layout: &LayoutStyle, percent_base: f32, viewport: [f32; 2]) -> Option<f32> {
    resolved_length_px(layout.row_gap.or(layout.gap), percent_base, viewport)
        .filter(|value| *value >= 0.0)
}

fn resolved_border_horizontal(patch: &StylePatch) -> Option<f32> {
    let widths = patch.border_widths([0.0; 4])?;
    Some(widths[1].max(0.0) + widths[3].max(0.0))
}

fn resolved_width_px(layout: &LayoutStyle, percent_base: f32, viewport: [f32; 2]) -> Option<f32> {
    resolved_length_px(layout.width, percent_base, viewport)
        .or_else(|| resolved_length_px(layout.height, percent_base, viewport))
        .filter(|value| *value > 0.0)
}

fn resolved_padding_edges(patch: &StylePatch, fallback: Edges, viewport: [f32; 2]) -> Edges {
    if patch.is_empty() {
        return fallback;
    }
    let layout = &patch.layout;
    let base = viewport[0];
    let uniform = resolved_length_px(layout.padding, base, viewport);
    Edges {
        top: resolved_length_px(layout.padding_top, base, viewport)
            .or(uniform)
            .unwrap_or(fallback.top),
        right: resolved_length_px(layout.padding_right, base, viewport)
            .or(uniform)
            .unwrap_or(fallback.right),
        bottom: resolved_length_px(layout.padding_bottom, base, viewport)
            .or(uniform)
            .unwrap_or(fallback.bottom),
        left: resolved_length_px(layout.padding_left, base, viewport)
            .or(uniform)
            .unwrap_or(fallback.left),
    }
}

fn row_horizontal_inset(patch: &StylePatch, fallback_padding: f32, viewport: [f32; 2]) -> f32 {
    let layout = &patch.layout;
    horizontal_fallback(
        horizontal_margin_px(layout, viewport[0], viewport),
        0.0,
        0.0,
    ) + horizontal_fallback(
        horizontal_padding_px(layout, viewport[0], viewport),
        fallback_padding,
        fallback_padding,
    ) + resolved_border_horizontal(patch).unwrap_or(0.0)
}

fn history_source_state(row: &HistoryRow) -> &'static str {
    match row.item.kind {
        SourceKind::Typewriter => "typewriter",
        SourceKind::Chat => "chat",
        SourceKind::Event => "event",
    }
}

fn history_event_state(row: &HistoryRow) -> &'static str {
    match row.item.event.as_ref().map(|event| event.kind) {
        Some(nanatype_model::EventKind::Gift) => "gift",
        Some(nanatype_model::EventKind::SuperChat) => "super_chat",
        Some(nanatype_model::EventKind::Member) => "member",
        Some(nanatype_model::EventKind::Notice) => "notice",
        None => "none",
    }
}

fn clear_bubble_content_paint(layout: &mut LayoutStyle) {
    let clip_path = layout.paint.clip_path.clone();
    layout.paint = Default::default();
    layout.paint.clip_path = clip_path;
    layout.paint_colors.background = None;
    layout.paint_colors.border = None;
    layout.paint_colors.border_top = None;
    layout.paint_colors.border_right = None;
    layout.paint_colors.border_bottom = None;
    layout.paint_colors.border_left = None;
    layout.border_sides = Default::default();
    layout.border_style = None;
    layout.border_width = None;
    layout.border_radius = None;
    layout.opacity = None;
}

/// Render a declarative `<LogFeed>` node for `feed` (`History` or `Danmaku`),
/// with optional search bar and optional custom overlay children.
pub(crate) fn render_log_feed(
    ui: Stage,
    feed: LogFeedKind,
    searchable: bool,
    extra_overlays: impl Fn() -> Vec<AnyView> + Send + Sync + 'static,
) -> AnyView {
    let log_stage = match feed {
        LogFeedKind::Danmaku => ui.danmaku_log(),
        LogFeedKind::History => ui,
    };
    log_frame(log_stage, searchable, move |scope| {
        vec![
            log_panel(scope, extra_overlays()),
            searchable.then(|| log_search(scope)).into_any(),
        ]
    })
}

pub fn history_window(ui: Stage) -> impl IntoView {
    history_window_with(ui, false, || widget(Stack::column(0.)).into_any())
}

/// [`history_window`] with an extra `overlay` layer above the log and an
/// optional search button: the standard log parts composed directly.
pub fn history_window_with(
    ui: Stage,
    search: bool,
    overlay: impl Fn() -> AnyView + Send + Sync + 'static,
) -> impl IntoView {
    log_frame(ui, search, move |scope| {
        vec![
            log_panel(scope, vec![overlay()]),
            search.then(|| log_search(scope)).into_any(),
        ]
    })
}

/// Put the caret in the search field as it unfolds; `open` is whether the
/// last look saw it open. Folding needs nothing: the field hides and clears.
pub fn focus_search(ui: Stage, doc: &mut nana_ui::runtime::RuntimeDocument, open: &mut bool) {
    let log = ui.history;
    if !log.search.with_untracked(Option::is_some) {
        *open = false;
        return;
    }
    if *open {
        return;
    }
    let document = doc.document();
    let cx = doc.context_mut();
    let _ = cx.flush_reactive();
    // Not mounted yet: try again on the next look.
    let Some(field) = log.search_field.get_untracked() else {
        return;
    };
    let _ = cx.focus_node(document, field);
    *open = cx.world().focused(document) == Some(field);
}

#[allow(clippy::too_many_arguments)]
fn entry_view(
    ui: Stage,
    log: LogStage,
    chrome: ChromeStage,
    row_sig: Signal<Arc<HistoryRow>>,
    key: u64,
    first: bool,
    follows: bool,
    slide: Option<Slide>,
    items: Computed<Vec<u64>>,
    skin: Arc<PreparedSkin>,
    settings: Arc<nanatype_settings::Settings>,
    col_w: Computed<f32>,
    list_gap: Option<f32>,
    shader_admission: Arc<RuntimeShaderAdmission>,
) -> AnyView {
    let gap = if first {
        0.0
    } else {
        list_gap.unwrap_or_else(|| row_gap(&skin, follows))
    };
    let origin = entrance(&skin.history, false).map(|(_, origin)| origin);
    let rule = (!first && !follows)
        .then(|| separator_view(ui, &skin, gap, row_sig, &settings, col_w))
        .flatten();
    let message = message_view(
        ui,
        row_sig,
        follows,
        skin.clone(),
        settings.clone(),
        col_w,
        shader_admission,
    );
    // Older rows step back as new ones arrive; a search shows what it found
    // at full strength.
    let direction = settings.history.direction;
    let message = match skin.history.recede {
        Some(recede) => widget(Stack::column(0.0).width(LengthSpec::Fill))
            .bind(move |s: &mut Stack| {
                let rank = items.with(|shown| match direction {
                    nanatype_settings::HistoryDirection::TopToBottom => {
                        shown.iter().position(|k| *k == key).unwrap_or_default()
                    }
                    nanatype_settings::HistoryDirection::BottomToTop => shown
                        .iter()
                        .rev()
                        .position(|k| *k == key)
                        .unwrap_or_default(),
                });
                let opacity = if query(log, chrome).is_some() {
                    1.0
                } else {
                    recede.opacity(rank)
                };
                s.layout_mut().opacity = Some(opacity);
            })
            .animate([Implicit::new(
                AnimatableProperty::Opacity,
                std::time::Duration::from_millis(RECEDE_MS),
            )
            .ease(ROW_GENTLE)])
            .children(message)
            .into_any(),
        None => message,
    };
    // The gap is padding, so the row's measured height includes it.
    let row = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .with_layout(move |l| {
                l.position = PositionSpec::Relative;
                l.padding_top = Some(LengthSpec::Px(gap));
                l.transforms.origin = origin;
            }),
    )
    .children((rule, message));
    match slide {
        Some(slide) => {
            slide.built(key, gap);
            row.on(move |e: &SizeChanged| slide.row_laid_out(key, e.height))
                .into_any()
        }
        None => row.into_any(),
    }
}

/// What the log showed after its last layout, to tell how far the rows
/// already on screen moved.
#[derive(Default)]
struct SlideState {
    direction: nanatype_settings::HistoryDirection,
    /// Each row's laid-out height, its gap included.
    heights: HashMap<u64, f32>,
    /// Each row's height as of the previous settled pass.
    laid_heights: HashMap<u64, f32>,
    /// The gap each row was last built with.
    gaps: HashMap<u64, f32>,
    /// The rows, and their gaps, as last laid out.
    order: Vec<u64>,
    laid_gaps: HashMap<u64, f32>,
    /// The list's height and the viewport's.
    content: f32,
    viewport: f32,
    ready: bool,
}

/// Rows already on screen glide to their new place instead of jumping there.
#[derive(Clone)]
struct Slide {
    state: Arc<Mutex<SlideState>>,
    /// The sum of all moves so far: the outer layer sits this far away, the
    /// inner layer eases to as far back.
    travel: Signal<f32>,
    items: Computed<Vec<u64>>,
}

impl Slide {
    fn new(items: Computed<Vec<u64>>, direction: nanatype_settings::HistoryDirection) -> Self {
        Self {
            state: Arc::new(Mutex::new(SlideState {
                direction,
                ..SlideState::default()
            })),
            travel: signal(0.0),
            items,
        }
    }

    fn built(&self, key: u64, gap: f32) {
        self.state.lock().unwrap().gaps.insert(key, gap);
    }

    fn row_laid_out(&self, key: u64, height: f32) {
        self.state.lock().unwrap().heights.insert(key, height);
        self.settle();
    }

    fn content_laid_out(&self, height: f32) {
        self.state.lock().unwrap().content = height;
        self.settle();
    }

    fn viewport_laid_out(&self, height: f32) {
        // Resizing the window should snap immediately without animating existing rows.
        let mut state = self.state.lock().unwrap();
        if (state.viewport - height).abs() <= 0.01 {
            return;
        }
        state.viewport = height;
        let should_init = !state.ready;
        drop(state);
        if should_init {
            self.settle();
        }
    }

    fn settle(&self) {
        let order = nana_ui::runtime::view::untrack(|| self.items.with(Vec::clone));
        let moved = self.state.lock().unwrap().moved(order);
        if moved.abs() > 0.01 {
            self.travel.update(|t| *t += moved);
        }
    }
}

impl SlideState {
    /// How far the rows still shown moved up on screen since the last
    /// call, which now lays out `order` (negative means down).
    fn moved(&mut self, order: Vec<u64>) -> f32 {
        if self.content <= 0.0 || self.viewport <= 0.0 {
            return 0.0;
        }
        if !self.ready {
            if !order.iter().all(|k| self.heights.contains_key(k)) {
                return 0.0;
            }
            self.remember(order);
            self.ready = true;
            return 0.0;
        }
        // Pick the first row already laid out before and still shown now.
        let first = order.iter().enumerate().find_map(|(new_at, key)| {
            if !self.laid_heights.contains_key(key) {
                return None;
            }
            let old_at = self.order.iter().position(|k| k == key)?;
            Some((*key, old_at, new_at))
        });
        let moved = first.map(|(key, old_at, new_at)| {
            let sum = |slice: &[u64], heights: &HashMap<u64, f32>| -> f32 {
                slice
                    .iter()
                    .map(|k| heights.get(k).copied().unwrap_or(0.0))
                    .sum()
            };
            let gap = |gaps: &HashMap<u64, f32>| gaps.get(&key).copied().unwrap_or(0.0);
            match self.direction {
                nanatype_settings::HistoryDirection::TopToBottom => {
                    let old_y =
                        sum(&self.order[..old_at], &self.laid_heights) + gap(&self.laid_gaps);
                    let new_y = sum(&order[..new_at], &self.heights) + gap(&self.gaps);
                    old_y - new_y
                }
                nanatype_settings::HistoryDirection::BottomToTop => {
                    let old_from_bottom =
                        sum(&self.order[old_at..], &self.laid_heights) - gap(&self.laid_gaps);
                    let new_from_bottom = sum(&order[new_at..], &self.heights) - gap(&self.gaps);
                    new_from_bottom - old_from_bottom
                }
            }
        });
        self.remember(order);
        moved.unwrap_or(0.0)
    }

    fn remember(&mut self, order: Vec<u64>) {
        self.heights.retain(|k, _| order.contains(k));
        self.laid_heights.clone_from(&self.heights);
        self.gaps.retain(|k, _| order.contains(k));
        self.laid_gaps.clone_from(&self.gaps);
        self.order = order;
    }
}

/// Keep one `Signal<Arc<HistoryRow>>` per visible key so individual row reveal ticks
/// update only that row without forcing all other rows to inspect `ui.history`.
fn sync_row_signals(map: &Mutex<HashMap<u64, Signal<Arc<HistoryRow>>>>, rows: &[Arc<HistoryRow>]) {
    let mut map = map.lock().unwrap();
    for row in rows {
        if let Some(sig) = map.get(&row.key).copied() {
            let same_ptr = sig.with_untracked(|cur| Arc::ptr_eq(cur, row));
            if !same_ptr {
                sig.try_set_if_changed(Arc::clone(row));
            }
        }
    }
    map.retain(|k, sig| sig.defined_at().is_some() && rows.iter().any(|r| r.key == *k));
}

fn row_signal_for(
    map: &Mutex<HashMap<u64, Signal<Arc<HistoryRow>>>>,
    visible: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    key: u64,
) -> Option<Signal<Arc<HistoryRow>>> {
    if let Some(sig) = map
        .lock()
        .unwrap()
        .get(&key)
        .copied()
        .filter(|sig| sig.defined_at().is_some())
    {
        return Some(sig);
    }
    let found = nana_ui::runtime::view::untrack(|| {
        visible.with(|rows| rows.iter().find(|r| r.key == key).cloned())
    })?;
    let mut guard = map.lock().unwrap();
    let entry = guard.entry(key);
    let sig = match entry {
        std::collections::hash_map::Entry::Occupied(mut o) => {
            if o.get().defined_at().is_none() {
                *o.get_mut() = signal(found);
            }
            *o.get()
        }
        std::collections::hash_map::Entry::Vacant(v) => *v.insert(signal(found)),
    };
    Some(sig)
}

/// The settings the history window reads while it builds its rows.
#[derive(Clone, PartialEq)]
struct LogSettings {
    history: nanatype_settings::HistorySettings,
    lock: nanatype_settings::Lock,
    entrance: Option<nanatype_model::EntranceKind>,
    typing: bool,
    advanced_effects: bool,
    motion: bool,
    sticker_scale: f32,
    skin: String,
    personalization: Option<nanatype_settings::SkinPersonalization>,
}

impl LogSettings {
    fn of(overlay: &crate::windows::OverlayId, s: &Arc<nanatype_settings::Settings>) -> Self {
        let lock = overlay
            .overlay_settings(s)
            .map_or(nanatype_settings::Lock::Interactive, |o| o.lock);
        Self {
            history: s.history.clone(),
            lock,
            entrance: s.playback.entrance,
            typing: s.playback.typing,
            advanced_effects: s.skin.advanced_effects,
            motion: s.skin.motion,
            sticker_scale: s.assets.sticker_scale,
            skin: s.skin.id.clone(),
            personalization: s.skin.personalizations.get(&s.skin.id).cloned(),
        }
    }
}

/// What every part of one message log draws from: the log's stage, the
/// skin and settings it was built for, and the rows it shows.
#[derive(Clone)]
struct LogScope {
    ui: Stage,
    log: LogStage,
    chrome: ChromeStage,
    display: DisplayStage,
    skin: Arc<PreparedSkin>,
    settings: Arc<nanatype_settings::Settings>,
    shown_rows: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    items: Computed<Vec<u64>>,
    follows: Computed<Vec<u64>>,
    /// Moves the list as rows arrive, when the skin animates entrances.
    slide: Option<Slide>,
    col_w: Computed<f32>,
    vp_h: Computed<f32>,
    is_compact: Computed<bool>,
    shader_admission: Arc<RuntimeShaderAdmission>,
    materials_on: bool,
}

#[allow(clippy::too_many_arguments)]
fn history_budget_tree(
    contract: nanatype_style::ContractId,
    skin: &PreparedSkin,
    log: LogStage,
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    rows: &[Arc<HistoryRow>],
    follows: &[u64],
    viewport: [f32; 2],
    reduced: bool,
    searchable: bool,
) -> PartTree {
    let base = history_base_states(log, chrome, settings, viewport, reduced);
    let overlay = log.overlay.with_untracked(Clone::clone);
    let search_visible = searchable && chrome.settings.with(|s| search_allowed_for(&overlay, s));
    let cw = column_width(log, skin, chrome, settings);
    let node = |name: &str, states: &BTreeMap<String, String>| {
        PartNode::new(contract.part(name)).with_states(states.clone())
    };
    let mut panel = node("panel", &base);
    if skin.history.title.is_some() && viewport[1] >= 180.0 {
        panel.push_child(node("title", &base).with_children([node("title-text", &base)]));
    }
    panel.push_child(
        node("list", &base).with_children(rows.iter().enumerate().map(|(index, row)| {
            let facts = RowFacts::of(
                skin,
                settings,
                &overlay,
                row,
                follows.contains(&row.key),
                cw,
            );
            let states = facts.states(&skin.history, row, base.clone());
            facts.node(&|name| node(name, &states), index > 0)
        })),
    );
    for layer in [DecorLayer::Below, DecorLayer::Above] {
        let states = decor_states(base.clone(), layer);
        let visible = css_decor_specs_for_history(skin, "decor", states.clone(), viewport, reduced)
            .into_iter()
            .any(|decor| decor.layer == layer && super::display_track::decor_shown(skin, &decor));
        if visible {
            panel.push_child(node("decor", &states));
        }
    }
    let mut root = node("root", &base);
    if search_visible {
        let open = log.search.get().is_some();
        root.push_child(
            node("search", &base).with_children(
                open.then(|| node("search-field", &base))
                    .into_iter()
                    .chain([node("search-toggle", &base)]),
            ),
        );
    }
    root.push_child(panel);
    PartTree::new(root)
}

/// What a row shows, decided once for its view, its states and its parts.
struct RowFacts {
    look: Option<EventLook>,
    mode: RowMode,
    follows: bool,
    centered: bool,
    show_avatar: bool,
    show_name: bool,
    show_time: bool,
    shows_role: bool,
    has_reply: bool,
    has_text: bool,
}

impl RowFacts {
    /// `follows` is whether the row before is by the same speaker, `cw` the
    /// width of the log's column.
    fn of(
        skin: &PreparedSkin,
        settings: &nanatype_settings::Settings,
        overlay: &crate::windows::OverlayId,
        row: &HistoryRow,
        follows: bool,
        cw: f32,
    ) -> Self {
        let h = &skin.history;
        let shown = &settings.history;
        let look = EventLook::of(skin, &row.item);
        let wide_inline = h.layout == HistoryLayout::Inline && cw >= 160.0;
        let boxed = look
            .as_ref()
            .map(|look| look.layout)
            .filter(|layout| *layout != HistoryEventLayout::Bubble);
        let mode = match boxed {
            Some(HistoryEventLayout::Notice) => RowMode::Notice,
            Some(_) => RowMode::Card,
            None if wide_inline => RowMode::Inline,
            None => RowMode::Stacked,
        };
        let follows = follows && !wide_inline && boxed.is_none();
        let show_name = shown.show_name && !row.item.author.is_empty() && !follows;
        Self {
            mode,
            follows,
            centered: h.align == HistoryAlign::Center && !wide_inline,
            show_avatar: shown.show_avatar && h.avatar.shape != AvatarShape::None,
            show_name,
            show_time: shown.show_time && !follows && (!wide_inline || inline_time_fits(h, cw)),
            shows_role: show_name
                && !wide_inline
                && *overlay == crate::windows::OverlayId::History
                && (row.item.kind != SourceKind::Typewriter || !shown.chat.separate),
            has_reply: row.item.reply.is_some() && shown.show_quote && h.reply.visible,
            has_text: look
                .as_ref()
                .map(|look| look.dress(row.doc()))
                .is_none_or(|doc| !doc.is_blank()),
            look,
        }
    }

    fn boxed(&self) -> bool {
        matches!(self.mode, RowMode::Card | RowMode::Notice)
    }

    fn has_header(&self) -> bool {
        self.show_name || self.show_time || self.shows_role
    }

    fn has_icon(&self) -> bool {
        self.look.as_ref().is_some_and(|look| {
            look.style
                .icon
                .as_deref()
                .is_some_and(|glyph| !glyph.is_empty())
        })
    }

    fn has_badge(&self) -> bool {
        self.look.as_ref().is_some_and(|look| look.badge.is_some())
    }

    fn has_marks(&self) -> bool {
        self.has_icon() || self.has_badge()
    }

    /// The states of `row` and its parts, over those of the log.
    fn states(
        &self,
        h: &nanatype_skin::History,
        row: &HistoryRow,
        mut states: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let flag = |on: bool| if on { "true" } else { "false" };
        let entrance = match h.entrance {
            HistoryEntrance::None => "none",
            HistoryEntrance::SlideUp => "slide_up",
            HistoryEntrance::Fade => "fade",
            HistoryEntrance::SlideLeft => "slide_left",
            HistoryEntrance::SlideRight => "slide_right",
            HistoryEntrance::Drop => "drop",
            HistoryEntrance::Pop => "pop",
            HistoryEntrance::Stamp => "stamp",
            HistoryEntrance::Unfold => "unfold",
            HistoryEntrance::Tilt => "tilt",
        };
        let shape = match h.avatar.shape {
            AvatarShape::Circle => "circle",
            AvatarShape::Square => "square",
            AvatarShape::None => "none",
        };
        let has_image = row.item.avatar.as_ref().is_some_and(|url| !url.is_empty());
        states.extend(
            [
                ("entrance", entrance),
                ("source", history_source_state(row)),
                ("event", history_event_state(row)),
                ("follows", flag(self.follows)),
                ("centered", flag(self.centered)),
                ("has-avatar", flag(self.show_avatar)),
                ("has-image", flag(has_image)),
                ("shape", shape),
                ("has-name", flag(self.show_name)),
                ("has-reply", flag(self.has_reply)),
                ("has-body", flag(self.has_text)),
                ("has-time", flag(self.show_time)),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
        );
        states
    }

    /// The parts this row draws; `node` makes one in the row's states.
    fn node(&self, node: &dyn Fn(&str) -> PartNode, after_another: bool) -> PartNode {
        let mut row = node("row");
        if self.show_avatar {
            row.push_child(node("avatar"));
        }
        if self.has_header() {
            let mut header = node("header");
            if self.show_name {
                header.push_child(
                    node("name").with_children(["name-surface", "name-text"].map(node)),
                );
            }
            if self.shows_role && !self.boxed() {
                header.push_child(node("role"));
            }
            if self.show_time && self.mode != RowMode::Notice {
                header.push_child(node("time"));
            }
            row.push_child(header);
        }
        if self.has_reply && !self.boxed() {
            row.push_child(node("reply").with_children(
                ["reply-rule", "reply-avatar", "reply-name", "reply-text"].map(node),
            ));
        }
        let mut bubble = node("bubble");
        if self.has_icon() {
            bubble.push_child(node("event-icon"));
        }
        if self.has_badge() {
            bubble.push_child(node("event-badge"));
        }
        // A bubble without marks keeps its body, blank or not.
        if self.has_text || !(self.boxed() || self.has_marks()) {
            bubble.push_child(node("body"));
        }
        row.push_child(bubble);
        if after_another && !self.follows {
            row.push_child(node("separator"));
        }
        row
    }
}

fn css_decor_specs_for_history(
    skin: &PreparedSkin,
    part: &str,
    states: BTreeMap<String, String>,
    viewport: [f32; 2],
    reduced: bool,
) -> Vec<nanatype_template::DecorSpec> {
    let patch = resolve_host_part_style(skin, "nana-history", part, states, viewport, reduced);
    let mut specs = project_css_decor_specs(&patch, DecorLayer::Below);
    specs.extend(project_css_decor_specs(&patch, DecorLayer::Above));
    nanatype_skin::resolve_decor_list(
        &mut specs,
        (viewport[0], viewport[1]),
        skin.decor_scale,
        false,
    );
    specs
}

struct HistoryAdmissionInput<'a> {
    skin: &'a PreparedSkin,
    log: LogStage,
    chrome: ChromeStage,
    settings: &'a nanatype_settings::Settings,
    rows: &'a [Arc<HistoryRow>],
    viewport: [f32; 2],
    reduced: bool,
    searchable: bool,
}

fn history_shader_admission(input: HistoryAdmissionInput<'_>) -> RuntimeShaderAdmission {
    let HistoryAdmissionInput {
        skin,
        log,
        chrome,
        settings,
        rows,
        viewport,
        reduced,
        searchable,
    } = input;
    let Some(contract) = skin.part_registry.contract_id_by_tag("nana-history") else {
        return RuntimeShaderAdmission::Unmanaged;
    };
    let Some(plan) = &skin.shader_plan else {
        return RuntimeShaderAdmission::Unmanaged;
    };
    if !plan.binds_contract(contract) {
        return RuntimeShaderAdmission::Unmanaged;
    }
    let follows = if skin.history.group_speakers {
        follow_ups(rows, settings.history.direction)
    } else {
        Vec::new()
    };
    let tree = history_budget_tree(
        contract.clone(),
        skin,
        log,
        chrome,
        settings,
        rows,
        &follows,
        viewport,
        reduced,
        searchable,
    );
    let (env, _) = host_part_env(skin.compiled_style(), &tree, viewport, reduced);
    RuntimeShaderAdmission::from_part_tree(skin, &tree, &env)
}

/// The message log's frame: the skin's margin, the window's size report
/// and the unlocked overlay's placeholder.
fn log_frame(
    ui: Stage,
    searchable: bool,
    parts: impl Fn(&LogScope) -> Vec<AnyView> + Send + Sync + 'static,
) -> AnyView {
    let log = ui.history;
    let chrome = ui.chrome;
    let display = ui.display;
    let shown_rows = computed(move || visible_rows(log, chrome, display));
    let items =
        computed(move || shown_rows.with(|rows| rows.iter().map(|r| r.key).collect::<Vec<_>>()));
    let follows = computed(move || {
        if display.skin.with(|s| !s.history.group_speakers) {
            return Vec::new();
        }
        let dir = chrome.settings.with(|s| s.history.direction);
        shown_rows.with(|rows| follow_ups(rows, dir))
    });
    let shader_admission = computed(move || {
        let skin = display.skin.get();
        let settings = chrome.settings.get();
        let rows = shown_rows.get();
        let reduced = chrome.reduced_motion.get();
        let viewport = [
            viewport_width(log, &skin, &settings),
            viewport_height(log, &skin, &settings),
        ];
        Arc::new(history_shader_admission(HistoryAdmissionInput {
            skin: &skin,
            log,
            chrome,
            settings: &settings,
            rows: &rows,
            viewport,
            reduced,
            searchable,
        }))
    });
    let style_revision = computed(move || {
        let skin = display.skin.get();
        let settings = chrome.settings.get();
        let reduced = chrome.reduced_motion.get();
        let size = [
            viewport_width(log, &skin, &settings),
            viewport_height(log, &skin, &settings),
        ];
        let states = history_base_states(log, chrome, &settings, size, reduced);
        (
            host_style_revision(&skin, "nana-history", &states, size, reduced),
            rows_measure_the_window(&skin).then_some(size),
        )
    });
    let key = move || {
        let skin = display.skin.get();
        (
            Arc::as_ptr(&skin) as usize,
            chrome
                .settings
                .with(|s| log.overlay.with_untracked(|id| LogSettings::of(id, s))),
            chrome.locale.get(),
            chrome.reduced_motion.get(),
            style_revision.get(),
            shader_admission.get(),
        )
    };
    dynamic(key, move |_| {
        let skin = display.skin.get_untracked();
        let settings = chrome.settings.get_untracked();
        let reduced = chrome.reduced_motion.get_untracked();
        let slide = entrance(&skin.history, reduced)
            .is_some()
            .then(|| Slide::new(items, settings.history.direction));
        let col_w = computed({
            let skin = skin.clone();
            let settings = settings.clone();
            move || column_width(log, &skin, chrome, &settings)
        });
        let vp_h = computed({
            let skin = skin.clone();
            let settings = settings.clone();
            move || viewport_height(log, &skin, &settings)
        });
        let is_compact = computed(move || vp_h.get() < 180.0);
        let shader_admission = shader_admission.get();
        let _admission_guard = enter_scene_shader_admission((*shader_admission).clone());
        let scope = LogScope {
            ui,
            log,
            chrome,
            display,
            materials_on: super::super::materials::enabled(ui),
            skin,
            settings,
            shown_rows,
            items,
            follows,
            slide,
            col_w,
            vp_h,
            is_compact,
            shader_admission,
        };
        let root_patch = {
            let size = [
                scope.log.width.get_untracked(),
                scope.log.height.get_untracked(),
            ];
            let reduced = scope.chrome.reduced_motion.get_untracked();
            let states =
                history_base_states(scope.log, scope.chrome, &scope.settings, size, reduced);
            resolve_host_part_style(&scope.skin, "nana-history", "root", states, size, reduced)
        };
        let root_urls = scope.display.asset_urls.get_untracked();
        let unlocked = chrome.settings.with_untracked(|x| {
            log.overlay.with_untracked(|id| {
                id.window_config(x)
                    .is_some_and(|o| o.lock != nanatype_settings::Lock::Locked)
            })
        });
        widget(Stack::fill_column(0.0))
            .bind(move |s: &mut Stack| {
                let l = s.layout_mut();
                if !root_patch.is_empty() {
                    super::style_runtime::apply_style_ops_to_layout(&root_patch, l);
                    super::style_runtime::rewrite_layout_asset_urls(l, &root_urls);
                }
            })
            .on(move |e: &SizeChanged| {
                log.width.set_if_changed(e.width);
                log.height.set_if_changed(e.height);
            })
            .children((
                // An empty log is invisible without a panel: outline the window
                // while it can be dragged, as the display window does.
                unlocked.then(|| {
                    let (id, key) = if log
                        .overlay
                        .with_untracked(|id| *id == crate::windows::OverlayId::Danmaku)
                    {
                        ("danmaku-empty-placeholder", "danmaku-placeholder")
                    } else {
                        ("history-empty-placeholder", "history-placeholder")
                    };
                    dialogue::empty_placeholder(ui, id, key, move || {
                        log_presence(log, chrome, display)
                    })
                }),
                parts(&scope),
            ))
            .into_any()
    })
    .into_any()
}

/// The log's panel (`[history.panel]`), assembled via [`render_surface_with_layers`].
fn log_panel(scope: &LogScope, extra_overlays: Vec<AnyView>) -> AnyView {
    let panel_urls = scope.display.asset_urls.get_untracked();
    let patch = {
        let size = [
            scope.log.width.get_untracked(),
            scope.log.height.get_untracked(),
        ];
        let reduced = scope.chrome.reduced_motion.get_untracked();
        let states = history_base_states(scope.log, scope.chrome, &scope.settings, size, reduced);
        resolve_host_part_style(&scope.skin, "nana-history", "panel", states, size, reduced)
    };
    let panel_surface = if !patch.is_empty() {
        let mut surface = Surface::default();
        apply_surface_style(
            &scope.skin,
            &patch,
            &mut surface,
            &panel_urls,
            host_motion_suppressed(scope.ui),
        );
        Some(surface)
    } else {
        None
    };
    let panel_shaders = panel_surface
        .as_ref()
        .map(|surface| {
            log_surface_layers(
                scope.ui,
                super::super::dialogue::Source::Display,
                &scope.skin,
                surface,
                Some(scope.shader_admission.as_ref()),
            )
        })
        .unwrap_or_default();
    let layers = SurfaceLayers {
        below_shaders: panel_shaders,
        below_decor: vec![log_decor(scope, DecorLayer::Below)],
        content: vec![log_title(scope), log_list(scope)],
        above_decor: vec![log_decor(scope, DecorLayer::Above)],
        extra_overlays,
        ..SurfaceLayers::default()
    };
    let panel_layout_patch = patch.clone();
    let panel_urls = panel_urls.clone();
    let h = &scope.skin.history;
    let [mt, mr, mb, ml] = h.margin.to_trbl();
    let compact = nana_ui::runtime::view::untrack(|| scope.is_compact.get());
    let [mt, mr, mb, ml] = [
        if compact { mt.min(4.0) } else { mt },
        mr,
        if compact { mb.min(4.0) } else { mb },
        ml,
    ];
    render_surface_with_layers(
        panel_surface.as_ref(),
        Stack::fill_column(0.0),
        move |l| {
            l.position = PositionSpec::Relative;
            l.margin_top = Some(LengthSpec::Px(mt));
            l.margin_right = Some(LengthSpec::Px(mr));
            l.margin_bottom = Some(LengthSpec::Px(mb));
            l.margin_left = Some(LengthSpec::Px(ml));
            super::style_runtime::apply_style_ops_to_layout(&panel_layout_patch, l);
            super::style_runtime::rewrite_layout_asset_urls(l, &panel_urls);
        },
        None,
        layers,
    )
}

/// The log's still ornaments on `layer` (`[[history.decor]]`), shrunk with
/// a compact window.
fn log_decor(scope: &LogScope, layer: DecorLayer) -> AnyView {
    let display = scope.display;
    let chrome = scope.chrome;
    let ui = scope.ui;
    let skin = scope.skin.clone();
    let materials_on = scope.materials_on;
    let vp_h = scope.vp_h;
    let compact_height = computed(move || {
        let height = vp_h.get();
        (height < 180.0).then_some(height)
    });
    let admission = Arc::clone(&scope.shader_admission);
    let scope_log = scope.log;
    let settings = scope.settings.clone();
    dynamic(
        move || compact_height.get().map(|h| h.to_bits()),
        move |compact_bits| {
            let _admission_guard = enter_scene_shader_admission((*admission).clone());
            let compact_h = compact_bits.map(f32::from_bits);
            let mut children: Vec<AnyView> = Vec::new();
            let size = ui.display.canvas_size(ui.scene, ui.chrome, &skin);
            let reduced = chrome.reduced_motion.get_untracked();
            let states = decor_states(
                history_base_states(scope_log, chrome, &settings, size, reduced),
                layer,
            );
            let patch =
                resolve_host_part_style(&skin, "nana-history", "decor", states, size, reduced);
            let urls = display.asset_urls.get_untracked();
            let mut specs = project_css_decor_specs(&patch, layer);
            nanatype_skin::resolve_decor_list(
                &mut specs,
                (size[0], size[1]),
                skin.decor_scale,
                false,
            );
            for mut decor in specs {
                if decor.layer != layer || !super::display_track::decor_shown(&skin, &decor) {
                    continue;
                }
                if let Some(height) = compact_h {
                    let extent = decor
                        .size
                        .iter()
                        .filter_map(|value| match value {
                            nanatype_template::Len::Px(value) => Some(*value),
                            _ => None,
                        })
                        .fold(1.0_f32, f32::max);
                    let scale = (height * 0.25 / extent).min(1.0);
                    for value in &mut decor.size {
                        if let nanatype_template::Len::Px(value) = value {
                            *value *= scale;
                        }
                    }
                    decor.offset = decor.offset.map(|value| value * scale);
                    decor.text_size *= scale;
                }
                let image = decor
                    .image
                    .as_ref()
                    .and_then(|path| urls.get(&format!("skin:{path}")).cloned());
                children.push(dialogue::decor(
                    &skin,
                    &decor,
                    None::<fn() -> bool>,
                    image,
                    materials_on,
                ));
            }
            widget(Stack::row(0.0)).children(children).into_any()
        },
    )
    .into_any()
}

/// The log's title bar (`[history.title]`), hidden in a compact window.
fn log_title(scope: &LogScope) -> AnyView {
    let is_compact = scope.is_compact;
    let Some(title) = scope.skin.history.title.as_ref() else {
        return widget(Stack::row(0.0)).into_any();
    };
    let style_urls = scope.display.asset_urls.get_untracked();
    let (surface, text_patch, title_patch) = {
        let size = [
            scope.log.width.get_untracked(),
            scope.log.height.get_untracked(),
        ];
        let reduced = scope.chrome.reduced_motion.get_untracked();
        let states = history_base_states(scope.log, scope.chrome, &scope.settings, size, reduced);
        let patch = resolve_host_part_style(
            &scope.skin,
            "nana-history",
            "title",
            states.clone(),
            size,
            reduced,
        );
        let text_patch = resolve_host_part_style(
            &scope.skin,
            "nana-history",
            "title-text",
            states,
            size,
            reduced,
        );
        let mut surface = Surface::default();
        apply_surface_style(
            &scope.skin,
            &patch,
            &mut surface,
            &style_urls,
            host_motion_suppressed(scope.ui),
        );
        (surface, text_patch, patch)
    };
    widget(Stack::row(0.0).width(LengthSpec::Fill))
        .visible(move || !is_compact.get())
        .children(title_view(
            &scope.skin,
            title,
            surface,
            text_patch,
            title_patch,
            style_urls,
        ))
        .into_any()
}

/// The search button that unfolds into a field.
fn log_search(scope: &LogScope) -> AnyView {
    search_bar(scope.ui, scope.log, scope.chrome, scope.skin.clone())
}

/// The rows, scrolling in what height the panel leaves them.
fn log_list(scope: &LogScope) -> AnyView {
    let ui = scope.ui;
    let log = scope.log;
    let chrome = scope.chrome;
    let skin = scope.skin.clone();
    let settings = scope.settings.clone();
    let shown_rows = scope.shown_rows;
    let items = scope.items;
    let follows = scope.follows;
    let col_w = scope.col_w;
    let is_compact = scope.is_compact;
    let slide = scope.slide.clone();
    let reduced = chrome.reduced_motion.get_untracked();
    let ms = std::time::Duration::from_millis(u64::from(skin.history.entrance_ms.min(2000)));
    let glide = glide_ease(&skin.history);
    let transition = entrance(&skin.history, reduced).map(|(transition, _)| transition);
    let bottom_to_top =
        settings.history.direction == nanatype_settings::HistoryDirection::BottomToTop;
    let h = &skin.history;
    let [pl, pt, pr, pb] = h.padding.to_ltrb();
    let list_patch = {
        let size = [
            viewport_width(log, &skin, &settings),
            viewport_height(log, &skin, &settings),
        ];
        let states = history_base_states(log, chrome, &settings, size, reduced);
        resolve_host_part_style(&skin, "nana-history", "list", states, size, reduced)
    };
    let list_gap = if list_patch.is_empty() {
        None
    } else {
        let size = [
            viewport_width(log, &skin, &settings),
            viewport_height(log, &skin, &settings),
        ];
        resolved_gap_px(&list_patch.layout, size[0], size)
    };

    let row_signals: Arc<Mutex<HashMap<u64, Signal<Arc<HistoryRow>>>>> = Arc::default();
    let row_signals_effect = row_signals.clone();
    watch_effect(move || {
        shown_rows.with(|rows| sync_row_signals(&row_signals_effect, rows));
    });

    let row_slide = slide.clone();
    let row_skin = skin.clone();
    let row_settings = settings.clone();
    let row_shader_admission = Arc::clone(&scope.shader_admission);
    let is_inline_skin = skin.history.layout == HistoryLayout::Inline;
    let list = each(
        items,
        |k: &u64| *k,
        move |k: u64| {
            let Some(row_sig) = row_signal_for(&row_signals, shown_rows, k) else {
                return widget(Stack::row(0.0)).into_any();
            };
            let slide = row_slide.clone();
            let skin = row_skin.clone();
            let settings = row_settings.clone();
            let shader_admission = Arc::clone(&row_shader_admission);
            let h_for_key = skin.history.clone();
            dynamic(
                move || {
                    let inline_mode = is_inline_skin.then(|| {
                        let cw = col_w.get();
                        (cw >= 160.0, inline_time_fits(&h_for_key, cw))
                    });
                    (
                        items.with(|i| i.first() == Some(&k)),
                        follows.with(|f| f.contains(&k)),
                        inline_mode,
                    )
                },
                move |(first, f, _)| {
                    let _admission_guard =
                        enter_scene_shader_admission((*shader_admission).clone());
                    let shader_admission = Arc::clone(&shader_admission);
                    entry_view(
                        ui,
                        log,
                        chrome,
                        row_sig,
                        k,
                        *first,
                        *f,
                        slide.clone(),
                        items,
                        skin.clone(),
                        settings.clone(),
                        col_w,
                        list_gap,
                        shader_admission,
                    )
                },
            )
            .into_any()
        },
    );
    let list = match transition {
        Some(t) => list.transition(t),
        None => list,
    };
    let list = match &slide {
        Some(slide) => {
            let travel = slide.travel;
            widget(Stack::column(0.0).width(LengthSpec::Fill))
                .bind(move |s: &mut Stack| {
                    s.layout_mut().transforms.transform =
                        Some(affine(0.0, -travel.get(), 0.0, 1.0));
                })
                .animate([Implicit::new(AnimatableProperty::Transform, ms).ease(glide)])
                .children(list)
                .into_any()
        }
        None => list.into_any(),
    };
    let list_urls = ui.display.asset_urls.get_untracked();
    let scroll = widget(
        ScrollView::new(ScrollAxes::Vertical)
            .follow_end(bottom_to_top)
            .with_layout(|l| {
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    );
    let travel_sig = slide.as_ref().map(|s| s.travel);
    let justify = if bottom_to_top {
        nana_ui_core::JustifySpec::End
    } else {
        nana_ui_core::JustifySpec::Start
    };
    let content = widget(Stack::column(0.0).with_layout(move |l| {
        l.min_height = Some(LengthSpec::Percent(100.0));
        l.justify_content = justify;
    }))
    .bind(move |s: &mut Stack| {
        let compact = is_compact.get();
        let l = s.layout_mut();
        l.padding_left = Some(LengthSpec::Px(pl));
        l.padding_top = Some(LengthSpec::Px(if compact { pt.min(4.0) } else { pt }));
        l.padding_right = Some(LengthSpec::Px(pr));
        l.padding_bottom = Some(LengthSpec::Px(if compact { pb.min(4.0) } else { pb }));
        if !list_patch.is_empty() {
            super::style_runtime::apply_style_ops_to_layout(&list_patch, l);
            super::style_runtime::rewrite_layout_asset_urls(l, &list_urls);
            // Row gaps are carried by each entry's measured top padding so
            // scroll/slide bookkeeping includes them in the row height.
            l.gap = None;
            l.row_gap = None;
            l.column_gap = None;
        }
        if let Some(travel) = travel_sig {
            l.transforms.transform = Some(affine(0.0, travel.get(), 0.0, 1.0));
        }
    });
    match slide {
        Some(slide) => {
            let viewport = slide.clone();
            scroll
                .on(move |e: &SizeChanged| {
                    viewport.viewport_laid_out(e.height);
                })
                .children(
                    content
                        .on(move |e: &SizeChanged| {
                            slide.content_laid_out(e.height);
                        })
                        .children(list),
                )
                .into_any()
        }
        None => scroll.children(content.children(list)).into_any(),
    }
}

/// A quiet search button in the window's top corner that unfolds into a
/// field. The button again (or Esc, through the host) folds it and clears it.
fn search_bar(ui: Stage, log: LogStage, chrome: ChromeStage, skin: Arc<PreparedSkin>) -> AnyView {
    let open = move || log.search.with(Option::is_some);
    let label = chrome.now_t("history-search");
    let close = chrome.now_t("history-search-close");
    let (search_closed, search_open) = {
        let size = [log.width.get_untracked(), log.height.get_untracked()];
        let reduced = chrome.reduced_motion.get_untracked();
        let resolve_state = |is_open: bool| {
            let states = host_part_states(
                size,
                reduced,
                [("open", if is_open { "true" } else { "false" })],
            );
            resolve_history_part(&skin, "search", &states, size, reduced)
        };
        let urls = ui.display.asset_urls.get_untracked();
        let styled = |patch: StylePatch| {
            if patch.is_empty() {
                return (patch, None);
            }
            let mut surface = Surface::default();
            apply_surface_style(
                &skin,
                &patch,
                &mut surface,
                &urls,
                host_motion_suppressed(ui),
            );
            (patch, Some(surface))
        };
        (styled(resolve_state(false)), styled(resolve_state(true)))
    };
    let field_hovered = signal(false);
    let field_focused = signal(false);
    let toggle_hovered = signal(false);
    let toggle_focused = signal(false);
    let cluster = widget(Stack::row(0.0).gap(4.0).align(AlignSpec::Center));
    let layer = widget(
        Stack::column(0.0)
            .padding(6.0)
            .align(AlignSpec::End)
            .with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_left = Some(LengthSpec::Px(0.0));
                l.offset_top = Some(LengthSpec::Px(0.0));
                l.offset_right = Some(LengthSpec::Px(0.0));
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .bind(move |s: &mut Stack| {
        let (patch, surface) = if open() {
            (&search_open.0, search_open.1.as_ref())
        } else {
            (&search_closed.0, search_closed.1.as_ref())
        };
        if let Some(surface) = surface {
            surface.apply(s.layout_mut());
        }
        super::style_runtime::apply_style_ops_to_layout(patch, s.layout_mut());
        let urls = ui.display.asset_urls.get_untracked();
        super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
    });
    let field_skin = skin.clone();
    let field = widget(Stack::row(0.0).width(LengthSpec::Px(160.0)))
        .visible(open)
        .on(move |event: &PointerHoverChanged| {
            field_hovered.set_if_changed(event.hovered);
        })
        .on(move |event: &FocusWithinChanged| {
            field_focused.set_if_changed(event.focused);
        })
        .bind(move |s: &mut Stack| {
            let size = [log.width.get_untracked(), log.height.get_untracked()];
            let reduced = chrome.reduced_motion.get_untracked();
            let focused = field_focused.get();
            let states = host_part_states(
                size,
                reduced,
                [
                    ("open", if open() { "true" } else { "false" }),
                    ("hover", if field_hovered.get() { "true" } else { "false" }),
                    ("focus", if focused { "true" } else { "false" }),
                    ("focus-visible", if focused { "true" } else { "false" }),
                    ("active", "false"),
                    ("selected", "false"),
                ],
            );
            let patch = resolve_host_part_style(
                &field_skin,
                "nana-history",
                "search-field",
                states,
                size,
                reduced,
            );
            let urls = ui.display.asset_urls.get_untracked();
            if !patch.is_empty() {
                let mut surface = Surface::default();
                apply_surface_style(
                    &field_skin,
                    &patch,
                    &mut surface,
                    &urls,
                    host_motion_suppressed(ui),
                );
                surface.apply(s.layout_mut());
            }
            super::style_runtime::apply_style_ops_to_layout(&patch, s.layout_mut());
            super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
        })
        .children(
            widget(
                super::super::kit::text_input("")
                    .placeholder(chrome.now_t("history-search-placeholder"))
                    .label(label.clone())
                    .size(ControlSize::Small),
            )
            .node_ref(log.search_field)
            .bind(move |t: &mut TextInput| {
                if !open() && !t.state.value.is_empty() {
                    t.state = TextInputState::new(String::new());
                }
            })
            .on(move |e: &TextChanged| {
                log.search.set(Some(e.value.to_string()));
            }),
        );
    let toggle = widget(
        IconButton::new(nana_ui::icons_tabler::SEARCH, label.clone())
            .size(ControlSize::Small)
            .kind(ButtonKind::Ghost)
            .with_tooltip(label.clone()),
    )
    .bind(move |b: &mut IconButton| {
        let shown = open();
        b.icon = if shown {
            nana_ui::icons_tabler::X
        } else {
            nana_ui::icons_tabler::SEARCH
        };
        b.label = if shown { close.clone() } else { label.clone() }.into();
    })
    .on(move |_: &Activate| {
        log.search
            .set(if open() { None } else { Some(String::new()) });
    });
    let toggle_skin = skin.clone();
    let toggle = widget(Stack::row(0.0))
        .on(move |event: &PointerHoverChanged| {
            toggle_hovered.set_if_changed(event.hovered);
        })
        .on(move |event: &FocusWithinChanged| {
            toggle_focused.set_if_changed(event.focused);
        })
        .bind(move |s: &mut Stack| {
            let size = [log.width.get_untracked(), log.height.get_untracked()];
            let reduced = chrome.reduced_motion.get_untracked();
            let focused = toggle_focused.get();
            let states = host_part_states(
                size,
                reduced,
                [
                    ("open", if open() { "true" } else { "false" }),
                    (
                        "hover",
                        if toggle_hovered.get() {
                            "true"
                        } else {
                            "false"
                        },
                    ),
                    ("focus", if focused { "true" } else { "false" }),
                    ("focus-visible", if focused { "true" } else { "false" }),
                    ("active", "false"),
                    ("selected", "false"),
                ],
            );
            let patch = resolve_host_part_style(
                &toggle_skin,
                "nana-history",
                "search-toggle",
                states,
                size,
                reduced,
            );
            let urls = ui.display.asset_urls.get_untracked();
            if !patch.is_empty() {
                let mut surface = Surface::default();
                apply_surface_style(
                    &toggle_skin,
                    &patch,
                    &mut surface,
                    &urls,
                    host_motion_suppressed(ui),
                );
                surface.apply(s.layout_mut());
            }
            super::style_runtime::apply_style_ops_to_layout(&patch, s.layout_mut());
            super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
        })
        .children(toggle)
        .into_any();
    layer
        .visible(move || {
            chrome
                .settings
                .with(|s| log.overlay.with_untracked(|id| search_allowed_for(id, s)))
        })
        .children(cluster.children((field, toggle)))
        .into_any()
}

/// The header bar across the top of the panel.
fn title_view(
    skin: &PreparedSkin,
    t: &HistoryTitle,
    surface: Surface,
    text_patch: StylePatch,
    title_patch: StylePatch,
    urls: Arc<HashMap<String, String>>,
) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.font_size = Some(t.size);
        l.font_weight = Some(t.weight);
        l.text_ext.font_family = skin.fonts.name.families.first().cloned();
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(t.color)));
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    }
    apply_node_text_style(skin, &text_patch, &mut st);
    let background = c(t.background);
    let bar = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .height(LengthSpec::Px(t.height))
            .padding_xy(t.padding, 0.0)
            .align(AlignSpec::Center)
            .with_layout(move |l| {
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(background));
                l.flex_shrink = Some(0.0);
            }),
    )
    .children(widget(Text::new(t.text.clone()).style(st)));
    bar.bind(move |s: &mut Stack| {
        surface.apply(s.layout_mut());
        super::style_runtime::apply_style_ops_to_layout(&title_patch, s.layout_mut());
        super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
    })
    .into_any()
}

/// Meta text (time, role) is a step below the name: 11px beside a 14px name.
fn time_size(h: &nanatype_skin::History) -> f32 {
    h.time_size.unwrap_or((h.name_size - 3.0).max(10.0))
}

/// Keep enough room for a short phrase and an @ label in narrow inline logs.
pub(crate) fn inline_name_width(h: &nanatype_skin::History, col_w: f32, show_time: bool) -> f32 {
    let time = if show_time {
        time_size(h) * if h.time_seconds { 4.6 } else { 2.9 } + AVATAR_GAP
    } else {
        0.0
    };
    let body = (h.text.size * 6.0).max(80.0);
    h.name_width
        .min((col_w - time - body - AVATAR_GAP).max(32.0))
}

/// Whether a narrow inline log still has room for the time.
pub(crate) fn inline_time_fits(h: &nanatype_skin::History, col_w: f32) -> bool {
    inline_name_width(h, col_w, true) >= (h.name_size * 3.0).min(h.name_width)
}

/// Outline only text runs, so @ labels retain their own fill and lettering.
fn transparent_text(doc: &Document, color: Rgba8) -> Document {
    let mut drawn = doc.clone();
    for paragraph in &mut drawn.paragraphs {
        for inline in &mut paragraph.inlines {
            let run = match inline {
                Inline::Text(run) => run,
                Inline::Ruby(ruby) => &mut ruby.base,
                _ => continue,
            };
            if run.style.stroke.is_none() {
                run.style.stroke = Some(Stroke {
                    color: crate::skin_theme::on(run.style.color.unwrap_or(color)),
                    width_px: 1.5,
                });
            }
        }
    }
    drawn
}

/// `col` mixed `t` of the way to white.
fn lighten(col: Rgba8, t: f32) -> Rgba8 {
    let m = |x: u8| (f32::from(x) + (255.0 - f32::from(x)) * t).round() as u8;
    Rgba8::rgba(m(col.r), m(col.g), m(col.b), col.a)
}

/// The streamer's picture-less avatar: the accent, lighter towards the
/// bottom right.
fn avatar_gradient(from: Rgba8, to: Rgba8) -> BackgroundImage {
    let stop = |position: f32, col: Rgba8| GradientStop {
        position,
        color: nana_ui_core::PaintColor::srgb(c(col)),
    };
    BackgroundImage::Gradient(CssGradient::Linear(LinearGradient {
        angle_deg: 135.0,
        stops: vec![stop(0.0, from), stop(1.0, to)],
    }))
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "·".into())
}

/// Width available to a row's text column.
fn column_width(
    log: LogStage,
    skin: &PreparedSkin,
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
) -> f32 {
    let w = viewport_width(log, skin, settings);
    let h = &skin.history;

    let height = viewport_height(log, skin, settings);
    let viewport = [w, height];
    let reduced = chrome.reduced_motion.get_untracked();
    let states = history_base_states(log, chrome, settings, viewport, reduced);
    let root = resolve_history_part(skin, "root", &states, viewport, reduced);
    let panel = resolve_history_part(skin, "panel", &states, viewport, reduced);
    let list = resolve_history_part(skin, "list", &states, viewport, reduced);
    let row = resolve_history_part(skin, "row", &states, viewport, reduced);
    let avatar = resolve_history_part(skin, "avatar", &states, viewport, reduced);

    let root_extra = horizontal_fallback(horizontal_margin_px(&root.layout, w, viewport), 0.0, 0.0)
        + horizontal_fallback(horizontal_padding_px(&root.layout, w, viewport), 0.0, 0.0);

    let panel_margin = h.margin;
    let [_, panel_mr, _, panel_ml] = panel_margin.to_trbl();
    let panel_extra =
        horizontal_fallback(
            horizontal_margin_px(&panel.layout, w, viewport),
            panel_ml,
            panel_mr,
        ) + horizontal_fallback(horizontal_padding_px(&panel.layout, w, viewport), 0.0, 0.0)
            + resolved_border_horizontal(&panel).unwrap_or_else(|| {
                h.panel.as_ref().map_or(0.0, |panel| {
                    let [_, right, _, left] = panel.shape.border_widths(panel.border_width);
                    left + right
                })
            });

    let [list_left, _, list_right, _] = h.padding.to_ltrb();
    let list_extra = horizontal_fallback(horizontal_margin_px(&list.layout, w, viewport), 0.0, 0.0)
        + horizontal_fallback(
            horizontal_padding_px(&list.layout, w, viewport),
            list_left,
            list_right,
        )
        + resolved_border_horizontal(&list).unwrap_or(0.0);

    let row_extra = horizontal_fallback(horizontal_margin_px(&row.layout, w, viewport), 0.0, 0.0)
        + horizontal_fallback(
            horizontal_padding_px(&row.layout, w, viewport),
            h.row_padding,
            h.row_padding,
        )
        + resolved_border_horizontal(&row).unwrap_or(0.0);

    let avatar = if settings.history.show_avatar && h.avatar.shape != AvatarShape::None {
        let avatar_size = resolved_width_px(&avatar.layout, w, viewport).unwrap_or(h.avatar.size);
        let gap = resolved_gap_px(&row.layout, w, viewport).unwrap_or(AVATAR_GAP);
        avatar_size + gap
    } else {
        0.0
    };

    (w - root_extra - panel_extra - list_extra - row_extra - h.column_inset - avatar).max(1.0)
}

fn viewport_width(
    log: LogStage,
    skin: &PreparedSkin,
    settings: &nanatype_settings::Settings,
) -> f32 {
    let measured = log.width.get();
    if measured > 0.0 {
        measured
    } else {
        log.overlay
            .with_untracked(|id| crate::canvas::size_of(id, skin, settings))
            .0
    }
}

fn viewport_height(
    log: LogStage,
    skin: &PreparedSkin,
    settings: &nanatype_settings::Settings,
) -> f32 {
    let measured = log.height.get();
    if measured > 0.0 {
        measured
    } else {
        log.overlay
            .with_untracked(|id| crate::canvas::size_of(id, skin, settings))
            .1
    }
}

/// Positive spacing between entries: grouping never pulls one bubble into another.
fn row_gap(skin: &Skin, follows: bool) -> f32 {
    let h = &skin.history;
    if h.layout == HistoryLayout::Inline {
        h.gap.clamp(8.0, 14.0)
    } else if follows {
        (h.text.size * 0.45).round().clamp(GROUP_GAP, 12.0)
    } else {
        h.gap.max((h.text.size * 0.65).round()).clamp(12.0, 20.0)
    }
}

/// How a new row arrives, as the skin asked.
fn entrance(h: &nanatype_skin::History, reduced: bool) -> Option<(Transition, TransformOrigin)> {
    let ms = std::time::Duration::from_millis(u64::from(h.entrance_ms.min(2000)));
    let (ease, settle) = match h.entrance_ease {
        HistoryEase::Smooth => (ROW_EASE, None),
        HistoryEase::Gentle => (ROW_GENTLE, None),
        HistoryEase::Overshoot => (ROW_EASE, Some(ROW_OVERSHOOT)),
        HistoryEase::Linear => (Easing::Linear, None),
    };
    let side = match h.align {
        HistoryAlign::Start => 0.0,
        HistoryAlign::Center => 50.0,
    };
    let (from, origin) = match h.entrance {
        HistoryEntrance::None => return None,
        HistoryEntrance::Fade => (None, [50.0, 50.0]),
        _ if reduced => (None, [50.0, 50.0]),
        HistoryEntrance::SlideUp => (Some(surface::affine(0.0, 16.0, 0.0, 1.0)), [50.0, 50.0]),
        HistoryEntrance::Drop => (Some(surface::affine(0.0, -16.0, 0.0, 1.0)), [50.0, 50.0]),
        HistoryEntrance::SlideLeft => (Some(surface::affine(-24.0, 0.0, 0.0, 1.0)), [50.0, 50.0]),
        HistoryEntrance::SlideRight => (Some(surface::affine(24.0, 0.0, 0.0, 1.0)), [50.0, 50.0]),
        HistoryEntrance::Pop => (Some(surface::affine(0.0, 0.0, 0.0, 0.86)), [side, 100.0]),
        HistoryEntrance::Stamp => (Some(surface::affine(0.0, 0.0, 0.0, 1.12)), [50.0, 50.0]),
        HistoryEntrance::Unfold => (
            Some(PaintTransform {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 0.55,
                e: 0.0,
                f: 0.0,
            }),
            [50.0, 0.0],
        ),
        HistoryEntrance::Tilt => (Some(surface::affine(0.0, 10.0, -3.0, 1.0)), [side, 100.0]),
    };
    let mut enter = nana_ui::runtime::view::Presence::new(ms)
        .opacity(0.0)
        .ease(ease);
    if let Some(from) = from {
        enter = enter.transform(from);
        if let Some(settle) = settle {
            enter = enter.ease_transform(settle);
        }
    }
    let origin = TransformOrigin {
        x: LengthSpec::Percent(origin[0]),
        y: LengthSpec::Percent(origin[1]),
    };
    Some((Transition::new().enter(enter), origin))
}

fn glide_ease(h: &nanatype_skin::History) -> Easing {
    match h.entrance_ease {
        HistoryEase::Gentle => ROW_GENTLE,
        HistoryEase::Linear => Easing::Linear,
        HistoryEase::Smooth | HistoryEase::Overshoot => ROW_EASE,
    }
}

/// The rule between two speakers, in the middle of the gap above a row, for a
/// stylesheet that draws one.
fn separator_view(
    ui: Stage,
    skin: &Arc<PreparedSkin>,
    gap: f32,
    row_sig: Signal<Arc<HistoryRow>>,
    settings: &nanatype_settings::Settings,
    col_w: Computed<f32>,
) -> Option<AnyView> {
    let (log, chrome) = (ui.history, ui.chrome);
    let viewport = [
        viewport_width(log, skin, settings),
        viewport_height(log, skin, settings),
    ];
    let reduced = chrome.reduced_motion.get_untracked();
    let row = row_sig.get_untracked();
    let base = history_base_states(log, chrome, settings, viewport, reduced);
    let cw = nana_ui::runtime::view::untrack(|| col_w.get());
    // Only a row that does not follow the one before has a rule above it.
    let states = log
        .overlay
        .with_untracked(|overlay| RowFacts::of(skin, settings, overlay, &row, false, cw))
        .states(&skin.history, &row, base);
    let separator_patch = resolve_history_part(skin, "separator", &states, viewport, reduced);
    if separator_patch.is_empty() {
        return None;
    }
    let width = match separator_patch.layout.height {
        Some(LengthSpec::Px(height)) => height,
        _ => 1.0,
    };
    let style_urls = ui.display.asset_urls.get_untracked();
    let mut surface = Surface::default();
    apply_surface_style(
        skin,
        &separator_patch,
        &mut surface,
        &style_urls,
        host_motion_suppressed(ui),
    );
    Some(
        widget(Stack::row(0.0).with_layout(move |l| {
            l.position = PositionSpec::Absolute;
            l.offset_top = Some(LengthSpec::Px(((gap - width) / 2.0).max(0.0)));
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.height = Some(LengthSpec::Px(width));
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .bind(move |s: &mut Stack| {
            surface.apply(s.layout_mut());
            super::style_runtime::apply_style_ops_to_layout(&separator_patch, s.layout_mut());
            super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &style_urls);
        })
        .into_any(),
    )
}

/// Fade the entire bubble artwork as one layer via [`render_surface_with_layers`],
/// leaving its text at full strength.
#[allow(clippy::too_many_arguments)]
fn bubble_view_with(
    surface: Surface,
    layout_patch: Option<StylePatch>,
    urls: Option<Arc<HashMap<String, String>>>,
    opacity: f32,
    pad: Edges,
    stretch: bool,
    max: impl Fn() -> f32 + Send + Sync + 'static,
    shaders: Vec<AnyView>,
    body: AnyView,
) -> AnyView {
    let widths = surface.frame.as_ref().map_or_else(
        || surface.border.as_ref().map_or([0.0; 4], |b| b.widths),
        |(_, widths)| *widths,
    );
    let [top, right, bottom, left] = widths;
    let backdrop_surface = render_surface_with_layers(
        Some(&surface),
        Stack::fill_column(0.0),
        |_| {},
        None,
        SurfaceLayers::default(),
    );
    // Opacity belongs to a parent group. A leaf's CSS gradient does not
    // participate in NanaUI's primitive alpha path, unlike its solid border.
    let backdrop = widget(Stack::column(0.0).with_layout(move |l| {
        l.position = PositionSpec::Absolute;
        l.offset_top = Some(LengthSpec::Px(0.0));
        l.offset_right = Some(LengthSpec::Px(0.0));
        l.offset_bottom = Some(LengthSpec::Px(0.0));
        l.offset_left = Some(LengthSpec::Px(0.0));
        l.pointer_events = Some(PointerEventsSpec::None);
        l.opacity = Some(opacity);
    }))
    .children(backdrop_surface)
    .into_any();
    render_surface_with_layers_by(
        None,
        Stack::column(0.0).width(LengthSpec::Shrink),
        move |l| {
            l.position = PositionSpec::Relative;
            l.padding_top = Some(LengthSpec::Px(pad.top + top));
            l.padding_right = Some(LengthSpec::Px(pad.right + right));
            l.padding_bottom = Some(LengthSpec::Px(pad.bottom + bottom));
            l.padding_left = Some(LengthSpec::Px(pad.left + left));
        },
        None,
        SurfaceLayers {
            below_shaders: shaders,
            below_decor: vec![backdrop],
            content: vec![body],
            ..SurfaceLayers::default()
        },
        move |el| {
            el.bind(move |s: &mut Stack| {
                let m = max();
                let l = s.layout_mut();
                l.max_width = Some(LengthSpec::Px(m));
                if stretch {
                    l.width = Some(LengthSpec::Px(m));
                }
                if let Some(patch) = &layout_patch {
                    super::style_runtime::apply_style_ops_to_layout(patch, l);
                    if let Some(urls) = &urls {
                        super::style_runtime::rewrite_layout_asset_urls(l, urls);
                    }
                    clear_bubble_content_paint(l);
                }
                l.padding_top = Some(LengthSpec::Px(pad.top + top));
                l.padding_right = Some(LengthSpec::Px(pad.right + right));
                l.padding_bottom = Some(LengthSpec::Px(pad.bottom + bottom));
                l.padding_left = Some(LengthSpec::Px(pad.left + left));
            })
        },
    )
}

#[cfg(test)]
pub(crate) fn bubble_view(
    surface: Surface,
    opacity: f32,
    pad: Edges,
    max: f32,
    stretch: bool,
    body: AnyView,
) -> AnyView {
    bubble_view_with(
        surface,
        None,
        None,
        opacity,
        pad,
        stretch,
        move || max,
        Vec::new(),
        body,
    )
}

#[cfg(test)]
thread_local! {
    /// Rows built on this thread, to tell a rebuild from a kept row.
    pub(crate) static ROWS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Which of a log's row trees a row is built from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowMode {
    Stacked,
    Inline,
    Card,
    Notice,
}

struct RowData {
    ui: Stage,
    log: LogStage,
    chrome: ChromeStage,
    row_sig: Signal<Arc<HistoryRow>>,
    row: Arc<HistoryRow>,
    skin: Arc<PreparedSkin>,
    settings: Arc<nanatype_settings::Settings>,
    h: nanatype_skin::History,
    shader_admission: Arc<RuntimeShaderAdmission>,
}

struct RowMetrics {
    col_w: Computed<f32>,
    cw: f32,
    mode: RowMode,
    follows: bool,
    centered: bool,
    show_avatar: bool,
    show_name: bool,
    show_time: bool,
    chat: bool,
    has_reply: bool,
    has_marks: bool,
    has_text: bool,
    /// `[horizontal, vertical]`.
    plate_pad: [f32; 2],
    plate_border: f32,
    role_w_est: f32,
    time_w_est: f32,
    pad: Edges,
    mark_size: f32,
    badge_size: f32,
    avatar_extra: f32,
}

struct RowAvatarStyle {
    size: f32,
    radius: f32,
    fill: Rgba8,
    fill_gradient: Option<BackgroundImage>,
    ring: Option<(f32, [f32; 4])>,
}

struct RowPaintStyle {
    exposed: bool,
    backdrop: Option<Rgba8>,
    look: Option<EventLook>,
    name_style: NodeStyle,
    time_style: NodeStyle,
    card_styles: Option<(NodeStyle, NodeStyle)>,
    name_plate: Option<Surface>,
    row_patch: StylePatch,
    row_surface: Option<Surface>,
    urls: Arc<HashMap<String, String>>,
    bubble_patch: StylePatch,
    bubble_surface: Surface,
    body_patch: StylePatch,
    css: RowCssParts,
    platform: PlatformPaint,
    bubble_opacity: f32,
    surface_alpha: f32,
}

/// Where the platform's colour for an amount paints one row. It stands above
/// what the stylesheet says of every event, and below what it says of this kind
/// of event, unless the kind's own table asks for the colour.
#[derive(Clone, Default)]
struct PlatformPaint {
    bubble: Option<(EventPriceColor, Rgba8)>,
    /// The bubble is filled with it, so the text takes the ink that reads on it.
    ink: bool,
    badge: bool,
}

impl PlatformPaint {
    fn of(
        look: &EventLook,
        css: &RowCssParts,
        resolve: impl Fn(&str, &BTreeMap<String, String>) -> StylePatch,
    ) -> Self {
        let Some((placement, price)) = look.price else {
            return Self::default();
        };
        let any_event = |part: &str| {
            let mut states = css.states.clone();
            states.insert("event".to_owned(), "none".to_owned());
            resolve(part, &states)
        };
        let fill = |patch: &StylePatch| (patch.fill(), patch.gradient().cloned());
        let border = |patch: &StylePatch| (patch.border_color(), patch.border_widths([0.0; 4]));
        let paints = look.price_for_kind
            || match placement {
                EventPriceColor::None => false,
                EventPriceColor::Fill => fill(&any_event("bubble")) == fill(&css.bubble),
                EventPriceColor::Border => border(&any_event("bubble")) == border(&css.bubble),
                EventPriceColor::Badge => fill(&any_event("event-badge")) == fill(&css.event_badge),
            };
        let bubble = matches!(placement, EventPriceColor::Fill | EventPriceColor::Border);
        Self {
            bubble: (paints && bubble).then_some((placement, price)),
            ink: paints && placement == EventPriceColor::Fill,
            badge: paints && placement != EventPriceColor::Border,
        }
    }
}

#[derive(Clone, Default)]
struct RowCssParts {
    states: BTreeMap<String, String>,
    size: [f32; 2],
    reduced: bool,
    row: StylePatch,
    header: StylePatch,
    name: StylePatch,
    name_text: StylePatch,
    name_surface: StylePatch,
    role: StylePatch,
    time: StylePatch,
    avatar: StylePatch,
    bubble: StylePatch,
    body: StylePatch,
    event_icon: StylePatch,
    event_badge: StylePatch,
}

/// Colours one line of an event after the cascade: `ink` where the platform's
/// colour fills the row, else the sheet's own colour as long as it reads.
fn set_event_ink(look: &EventLook, platform: bool, ink: Rgba8, style: &mut NodeStyle) {
    let layout = Arc::make_mut(&mut style.layout);
    let own = layout.paint_colors.color.map(super::style_runtime::rgba8);
    let color = match own.filter(|_| !platform) {
        Some(own) => look.legible(own),
        None => ink,
    };
    layout.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(color)));
}

/// What every part of one row draws from.
struct RowScope {
    data: RowData,
    metrics: RowMetrics,
    avatar: RowAvatarStyle,
    paint: RowPaintStyle,
}

impl RowScope {
    fn new(
        ui: Stage,
        row_sig: Signal<Arc<HistoryRow>>,
        follows: bool,
        skin: Arc<PreparedSkin>,
        settings: Arc<nanatype_settings::Settings>,
        col_w: Computed<f32>,
        shader_admission: Arc<RuntimeShaderAdmission>,
    ) -> Self {
        let log = ui.history;
        let chrome = ui.chrome;
        let display = ui.display;
        let materials_on = super::super::materials::enabled(ui);
        let asset_urls = display.asset_urls.get_untracked();
        let h = skin.history.clone();
        let backdrop = h
            .panel
            .as_ref()
            .and_then(|p| super::super::quote::backdrop(p.color, false));
        let exposed = backdrop.is_none();
        let cw = nana_ui::runtime::view::untrack(|| col_w.get());
        let row = row_sig.get_untracked();
        let facts = log
            .overlay
            .with_untracked(|overlay| RowFacts::of(&skin, &settings, overlay, &row, follows, cw));
        let RowFacts {
            mode,
            follows,
            centered,
            show_avatar,
            show_name,
            show_time,
            shows_role,
            has_reply,
            has_text,
            ..
        } = facts;
        let look = facts.look.clone();
        let mut size = h.avatar.size;
        let mut radius = match h.avatar.shape {
            AvatarShape::Circle => size / 2.0,
            _ => h.avatar.radius.unwrap_or(size * 0.18),
        };
        let chat = row.item.kind != SourceKind::Typewriter;
        let mut bubble_opacity = match &look {
            Some(look) => look.opacity,
            None if chat => h.chat.bubble_opacity.clamp(0.0, 1.0),
            None => 1.0,
        };
        let accent = skin.palette().accent;
        let (mut fill, mut fill_gradient) = match h.avatar.color {
            Some(col) => (skin.color(col), None),
            None => (accent, Some(avatar_gradient(accent, lighten(accent, 0.35)))),
        };
        let mut ring = h
            .avatar
            .ring_color
            .filter(|_| h.avatar.ring_width > 0.0)
            .map(|col| (h.avatar.ring_width, c(skin.color(col))));

        let mut name_style = NodeStyle::default();
        {
            let l = Arc::make_mut(&mut name_style.layout);
            l.paint.text_material = materials_on
                .then(|| super::super::materials::resolve(&skin, h.text.material.as_deref()))
                .flatten();
            l.font_size = Some(h.name_size);
            l.font_weight = Some(h.name_weight);
            l.text_ext.font_family = skin.fonts.name.families.first().cloned();
            l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(h.name_color)));
            if let Some(p) = &h.name_plate {
                l.paint_colors.color =
                    Some(nana_ui_core::PaintColor::srgb(c(skin.color(p.text_color))));
            } else if let Some(look) = &look {
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(look.name)));
            }
            if let Some(stroke) = &h.name_stroke {
                surface::text_stroke(l, stroke);
            } else if exposed && h.name_plate.is_none() {
                surface::text_stroke(
                    l,
                    &nanatype_template::TextStrokeSpec {
                        color: crate::skin_theme::on(h.name_color),
                        width: 1.0,
                    },
                );
            }
        }
        let mut name_plate: Option<Surface> = None;
        let mut plate_pad = h.name_plate.as_ref().map_or([0.0; 2], |p| p.padding);
        let mut plate_border = 0.0;
        let mut time_style = NodeStyle::default();
        {
            let l = Arc::make_mut(&mut time_style.layout);
            l.font_size = Some(time_size(&h));
            l.font_weight = Some(skin.fonts.body.weight);
            l.text_ext.font_family = skin.fonts.body.families.first().cloned();
            l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(h.time_color)));
            if exposed {
                surface::text_stroke(
                    l,
                    &nanatype_template::TextStrokeSpec {
                        color: crate::skin_theme::on(h.time_color),
                        width: 1.0,
                    },
                );
            }
            l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
            super::super::tnum(l);
        }
        let mut card_styles = look.as_ref().map(|look| {
            let (mut name, mut time) = (name_style.clone(), time_style.clone());
            let opaque = look.fill.a >= 128;
            for (style, color) in [(&mut name, look.name), (&mut time, look.text)] {
                let l = Arc::make_mut(&mut style.layout);
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(color)));
                if opaque {
                    l.paint.text_stroke = None;
                }
            }
            {
                let nl = Arc::make_mut(&mut name.layout);
                nl.min_width = Some(LengthSpec::Px(0.0));
                nl.flex_shrink = Some(1.0);
            }
            {
                let tl = Arc::make_mut(&mut time.layout);
                tl.flex_shrink = Some(0.0);
                tl.opacity = Some(0.7);
            }
            (name, time)
        });
        let row_css = {
            let reduced = chrome.reduced_motion.get_untracked();
            let viewport_size = [
                viewport_width(log, &skin, &settings),
                viewport_height(log, &skin, &settings),
            ];
            let states = facts.states(
                &h,
                &row,
                history_base_states(log, chrome, &settings, viewport_size, reduced),
            );
            let resolve =
                |part: &str| resolve_history_part(&skin, part, &states, viewport_size, reduced);
            let resolve_if = |shown: bool, part: &str| {
                if shown {
                    resolve(part)
                } else {
                    StylePatch::default()
                }
            };
            RowCssParts {
                states: states.clone(),
                size: viewport_size,
                reduced,
                row: resolve("row"),
                header: resolve_if(facts.has_header(), "header"),
                name: resolve_if(show_name, "name"),
                name_text: resolve_if(show_name, "name-text"),
                name_surface: resolve_if(show_name, "name-surface"),
                role: resolve_if(shows_role, "role"),
                time: resolve_if(show_time, "time"),
                avatar: resolve_if(show_avatar, "avatar"),
                bubble: resolve("bubble"),
                body: resolve_if(has_text, "body"),
                event_icon: resolve_if(look.is_some(), "event-icon"),
                event_badge: resolve_if(look.is_some(), "event-badge"),
            }
        };
        let css = &row_css;
        let platform = look.as_ref().map_or_else(PlatformPaint::default, |look| {
            PlatformPaint::of(look, css, |part, states| {
                resolve_history_part(&skin, part, states, css.size, css.reduced)
            })
        });
        let row_delta = if css.row.is_empty() {
            0.0
        } else {
            let generic_states = history_base_states(log, chrome, &settings, css.size, css.reduced);
            let generic =
                resolve_history_part(&skin, "row", &generic_states, css.size, css.reduced);
            row_horizontal_inset(&css.row, h.row_padding, css.size)
                - row_horizontal_inset(&generic, h.row_padding, css.size)
        };
        let col_w = computed(move || (col_w.get() - row_delta).max(1.0));
        let cw = nana_ui::runtime::view::untrack(|| col_w.get());
        let row_patch = css.row.clone();
        let mut row_surface = None;
        if !row_patch.is_empty() {
            let mut surface = Surface::default();
            apply_surface_style(
                &skin,
                &row_patch,
                &mut surface,
                &asset_urls,
                host_motion_suppressed(ui),
            );
            row_surface = Some(surface);
        }
        {
            apply_node_text_style(&skin, &css.name_text, &mut name_style);
            apply_node_text_style(&skin, &css.time, &mut time_style);
            if let Some((card_name, card_time)) = &mut card_styles {
                apply_node_text_style(&skin, &css.name_text, card_name);
                apply_node_text_style(&skin, &css.time, card_time);
                if let Some(look) = look.as_ref() {
                    set_event_ink(look, platform.ink, look.name, card_name);
                    set_event_ink(look, platform.ink, look.text, card_time);
                }
            }
            if !css.name_surface.is_empty() {
                let mut plate = name_plate.take().unwrap_or_default();
                apply_surface_style(
                    &skin,
                    &css.name_surface,
                    &mut plate,
                    &asset_urls,
                    host_motion_suppressed(ui),
                );
                name_plate = Some(plate);
            }
            if show_name {
                let edges = resolved_padding_edges(
                    &css.name_surface,
                    Edges::vh(plate_pad[1], plate_pad[0]),
                    css.size,
                );
                plate_pad = [edges.left.max(edges.right), edges.top.max(edges.bottom)];
                plate_border = name_plate
                    .as_ref()
                    .and_then(|p| p.border.as_ref())
                    .map_or(0.0, |b| b.widths[1] + b.widths[3]);
            }
            if !css.avatar.is_empty() {
                let mut avatar_surface = Surface::default();
                apply_surface_style(
                    &skin,
                    &css.avatar,
                    &mut avatar_surface,
                    &asset_urls,
                    host_motion_suppressed(ui),
                );
                if let Some(new_fill) = avatar_surface.fill {
                    fill = Rgba8::rgba(
                        (new_fill[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (new_fill[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (new_fill[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (new_fill[3].clamp(0.0, 1.0) * 255.0).round() as u8,
                    );
                    if css.avatar.fill().is_some() && css.avatar.gradient().is_none() {
                        fill_gradient = None;
                    }
                }
                if avatar_surface.gradient.is_some() {
                    fill_gradient = avatar_surface.gradient;
                }
                if let Some(border) = avatar_surface.border {
                    ring = Some((border.widths.into_iter().fold(0.0, f32::max), border.color));
                }
                if let Some(radii) = css.avatar.radii() {
                    radius = radii[0];
                }
                if let Some(width) = resolved_width_px(
                    &css.avatar.layout,
                    viewport_width(log, &skin, &settings),
                    css.size,
                ) {
                    size = width;
                    radius = match h.avatar.shape {
                        AvatarShape::Circle => size / 2.0,
                        _ => css
                            .avatar
                            .radii()
                            .map_or(h.avatar.radius.unwrap_or(size * 0.18), |r| r[0]),
                    };
                }
            }
        }
        let role_w_est = if shows_role {
            time_size(&h).max(11.0) * 2.4 + ITEM_GAP
        } else {
            0.0
        };
        let time_w_est = if show_time {
            time_size(&h) * if h.time_seconds { 4.6 } else { 2.9 } + ITEM_GAP
        } else {
            0.0
        };

        let base_pad = look.as_ref().map_or(h.bubble.padding, |l| l.pad);
        let bubble_patch = css.bubble.clone();
        if bubble_patch.layout.opacity.is_some() {
            bubble_opacity = 1.0;
        }
        let pad = resolved_padding_edges(&bubble_patch, base_pad, css.size);
        let mut bubble_surface = Surface::default();
        if !bubble_patch.is_empty() {
            apply_surface_style(
                &skin,
                &bubble_patch,
                &mut bubble_surface,
                &asset_urls,
                host_motion_suppressed(ui),
            );
        }
        match platform.bubble {
            Some((EventPriceColor::Fill, price)) => {
                if bubble_surface.frame.take().is_some() {
                    bubble_surface.radii = bubble_patch.radii().unwrap_or_default();
                }
                bubble_surface.fill = Some(c(price));
                bubble_surface.gradient = None;
                bubble_surface.material = None;
            }
            Some((_, price)) => {
                bubble_surface.frame = None;
                bubble_surface.border_material = None;
                match &mut bubble_surface.border {
                    Some(border) => border.color = c(price),
                    None => {
                        bubble_surface.border = Some(crate::ui::surface::Border {
                            widths: [2.0; 4],
                            color: c(price),
                            style: Default::default(),
                        });
                    }
                }
            }
            None => {}
        }
        let body_patch = css.body.clone();
        // How much of what is behind the window the text has under it.
        let surface_alpha = match bubble_surface.fill {
            Some(fill) => fill[3].clamp(0.0, 1.0),
            None if bubble_surface.gradient.is_some()
                || bubble_surface.frame.is_some()
                || bubble_surface.material.is_some() =>
            {
                1.0
            }
            None => 0.0,
        } * bubble_opacity;
        let mark_size = (h.text.size * look.as_ref().map_or(1.0, |l| l.scale)).max(9.0);
        let badge_size = (mark_size * 0.72).max(10.0);
        let has_marks = facts.has_marks();
        let avatar_gap =
            resolved_gap_px(&css.row.layout, css.size[0], css.size).unwrap_or(AVATAR_GAP);
        let avatar_extra = if show_avatar { size + avatar_gap } else { 0.0 };
        Self {
            data: RowData {
                ui,
                log,
                chrome,
                row_sig,
                row,
                skin,
                settings,
                h,
                shader_admission,
            },
            metrics: RowMetrics {
                col_w,
                cw,
                mode,
                follows,
                centered,
                show_avatar,
                show_name,
                show_time,
                chat,
                has_reply,
                has_marks,
                has_text,
                plate_pad,
                plate_border,
                role_w_est,
                time_w_est,
                pad,
                mark_size,
                badge_size,
                avatar_extra,
            },
            avatar: RowAvatarStyle {
                size,
                radius,
                fill,
                fill_gradient,
                ring,
            },
            paint: RowPaintStyle {
                exposed,
                backdrop,
                look,
                name_style,
                time_style,
                card_styles,
                name_plate,
                row_patch,
                row_surface,
                urls: asset_urls,
                bubble_patch,
                bubble_surface,
                body_patch,
                css: row_css,
                platform,
                bubble_opacity,
                surface_alpha,
            },
        }
    }

    fn inline(&self) -> bool {
        self.metrics.mode == RowMode::Inline
    }

    fn boxed(&self) -> bool {
        matches!(self.metrics.mode, RowMode::Card | RowMode::Notice)
    }

    fn max_name_for(&self) -> impl Fn(f32) -> f32 + Clone + Send + Sync + 'static {
        let h = self.data.h.clone();
        let (inline, show_time) = (self.inline(), self.metrics.show_time);
        let (role_w, time_w) = (self.metrics.role_w_est, self.metrics.time_w_est);
        move |cw: f32| {
            if inline {
                inline_name_width(&h, cw, show_time)
            } else {
                cw - role_w - time_w - ITEM_GAP
            }
            .max(32.0)
        }
    }

    fn bubble_max(&self) -> impl Fn() -> f32 + Clone + Send + Sync + 'static {
        let h = self.data.h.clone();
        let (inline, show_name, show_time) = (
            self.inline(),
            self.metrics.show_name,
            self.metrics.show_time,
        );
        let col_w = self.metrics.col_w;
        move || {
            let cw = col_w.get();
            if inline {
                let name_w = if show_name {
                    inline_name_width(&h, cw, show_time) + AVATAR_GAP
                } else {
                    0.0
                };
                let digits = if h.time_seconds { 4.6 } else { 2.9 };
                let time_w = if show_time {
                    time_size(&h) * digits + AVATAR_GAP
                } else {
                    0.0
                };
                (cw - name_w - time_w).max(1.0)
            } else {
                cw
            }
        }
    }

    fn card_styles(&self) -> (NodeStyle, NodeStyle) {
        self.paint.card_styles.clone().unwrap_or_default()
    }

    fn avatar(&self) -> Option<AnyView> {
        if !self.metrics.show_avatar {
            return None;
        }
        let size = self.avatar.size;
        let avatar_patch = self.paint.css.avatar.clone();
        if self.metrics.follows {
            let patch = avatar_patch.clone();
            let urls = self.paint.urls.clone();
            return Some(
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Px(size))
                        .with_layout(move |l| {
                            l.flex_shrink = Some(0.0);
                            if !patch.is_empty() {
                                super::style_runtime::apply_style_ops_to_layout(&patch, l);
                                super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                            }
                        }),
                )
                .into_any(),
            );
        }
        let h = &self.data.h;
        let mut initial_style = NodeStyle::default();
        {
            let l = Arc::make_mut(&mut initial_style.layout);
            l.font_size = Some(h.name_size.min(size * 0.7));
            l.line_height = Some(nana_ui_core::LineHeightSpec::Relative(1.0));
            l.font_weight = Some(h.name_weight);
            l.text_ext.font_family = self.data.skin.fonts.name.families.first().cloned();
            l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(
                if crate::skin_theme::contrast(h.text.color, self.avatar.fill) >= 4.5 {
                    h.text.color
                } else {
                    crate::skin_theme::on(self.avatar.fill)
                },
            )));
        }
        if !avatar_patch.is_empty() {
            apply_node_text_style(
                &self.data.skin,
                &avatar_patch.text_only(),
                &mut initial_style,
            );
        }
        let asset = self.data.row.item.avatar.clone();
        let (radius, ring, fill, fill_gradient) = (
            self.avatar.radius,
            self.avatar.ring,
            self.avatar.fill,
            self.avatar.fill_gradient.clone(),
        );
        let urls = self.paint.urls.clone();
        Some(
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(size))
                    .height(LengthSpec::Px(size))
                    .align(AlignSpec::Center)
                    .justify(nana_ui_core::JustifySpec::Center)
                    .with_layout(move |l| {
                        l.position = PositionSpec::Relative;
                        l.border_radius = Some(radius);
                        l.flex_shrink = Some(0.0);
                        if let Some((w, col)) = ring {
                            l.border_width = Some(w);
                            l.paint_colors.border = Some(nana_ui_core::PaintColor::srgb(col));
                            l.border_style = Some(nana_ui_core::BorderStyle::Solid);
                        }
                        l.overflow_x = OverflowSpec::Hidden;
                        l.overflow_y = OverflowSpec::Hidden;
                        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(fill)));
                        l.paint.background_layers = fill_gradient.clone().into_iter().collect();
                        if !avatar_patch.is_empty() {
                            super::style_runtime::apply_style_ops_to_layout(&avatar_patch, l);
                            super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                        }
                    }),
            )
            .children((
                widget(
                    Text::new(initial(&self.data.row.item.author))
                        .decorative()
                        .style(initial_style),
                ),
                Some(super::super::avatar::reactive_picture(
                    self.data.ui,
                    asset,
                    radius,
                )),
            ))
            .into_any(),
        )
    }

    /// The name on its plate, as wide as the role and time beside it allow.
    fn plated_name(&self) -> AnyView {
        let col_w = self.metrics.col_w;
        let (plate_pad, plate_border) = (self.metrics.plate_pad, self.metrics.plate_border);
        let mut name_style = self.paint.name_style.clone();
        {
            let l = Arc::make_mut(&mut name_style.layout);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.flex_shrink = Some(1.0);
        }
        let max_name_text = self.max_name_for();
        let max_name_plate = self.max_name_for();
        let text = widget(
            Text::new(self.data.h.name(&self.data.row.item.author))
                .style(name_style)
                .truncating(),
        )
        .bind(move |t: &mut Text| {
            let mn = max_name_text(col_w.get());
            Arc::make_mut(&mut t.style.layout).max_width = Some(LengthSpec::Px(
                (mn - plate_pad[0] * 2.0 - plate_border).max(12.0),
            ));
        })
        .into_any();
        let surface_patch = self.paint.css.name_surface.clone();
        let urls = self.paint.urls.clone();
        render_surface_with_layers_by(
            self.paint.name_plate.as_ref(),
            Stack::row(0.0).padding_xy(plate_pad[0], plate_pad[1]),
            move |l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.overflow_x = OverflowSpec::Hidden;
                l.flex_shrink = Some(1.0);
                if !surface_patch.is_empty() {
                    super::style_runtime::apply_style_ops_to_layout(&surface_patch, l);
                    super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                }
            },
            None,
            SurfaceLayers::with_content(vec![text]),
            move |el| {
                el.bind(move |s: &mut Stack| {
                    s.layout_mut().max_width = Some(LengthSpec::Px(max_name_plate(col_w.get())));
                })
            },
        )
    }

    fn name(&self) -> Option<AnyView> {
        if !self.metrics.show_name {
            return None;
        }
        let col_w = self.metrics.col_w;
        let name_patch = self.paint.css.name.clone();
        Some(match self.metrics.mode {
            RowMode::Stacked => {
                let patch = name_patch.clone();
                let urls = self.paint.urls.clone();
                widget(Stack::row(0.0))
                    .bind(move |s: &mut Stack| {
                        let l = s.layout_mut();
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.flex_shrink = Some(1.0);
                        if !patch.is_empty() {
                            super::style_runtime::apply_style_ops_to_layout(&patch, l);
                            super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                        }
                    })
                    .children(self.plated_name())
                    .into_any()
            }
            RowMode::Inline => {
                let h = self.data.h.clone();
                let show_time = self.metrics.show_time;
                let patch = name_patch.clone();
                let urls = self.paint.urls.clone();
                widget(Stack::row(0.0))
                    .bind(move |s: &mut Stack| {
                        let l = s.layout_mut();
                        l.flex_shrink = Some(0.0);
                        l.width = Some(LengthSpec::Px(inline_name_width(
                            &h,
                            col_w.get(),
                            show_time,
                        )));
                        if !patch.is_empty() {
                            super::style_runtime::apply_style_ops_to_layout(&patch, l);
                            super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                        }
                    })
                    .children(self.plated_name())
                    .into_any()
            }
            RowMode::Card => {
                let patch = name_patch.clone();
                let urls = self.paint.urls.clone();
                widget(Stack::row(0.0))
                    .bind(move |s: &mut Stack| {
                        let l = s.layout_mut();
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.flex_shrink = Some(1.0);
                        l.overflow_x = OverflowSpec::Hidden;
                        if !patch.is_empty() {
                            super::style_runtime::apply_style_ops_to_layout(&patch, l);
                            super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                        }
                    })
                    .children(widget(
                        Text::new(self.data.row.item.author.clone())
                            .style(self.card_styles().0)
                            .truncating(),
                    ))
                    .into_any()
            }
            RowMode::Notice => {
                let avatar_extra = self.metrics.avatar_extra;
                let mut style = self.card_styles().0;
                Arc::make_mut(&mut style.layout).max_width = Some(LengthSpec::Px(
                    ((self.metrics.cw + avatar_extra) * 0.4).max(32.0),
                ));
                let text = widget(
                    Text::new(self.data.row.item.author.clone())
                        .style(style)
                        .truncating(),
                )
                .bind(move |t: &mut Text| {
                    let rw = col_w.get() + avatar_extra;
                    Arc::make_mut(&mut t.style.layout).max_width =
                        Some(LengthSpec::Px((rw * 0.4).max(32.0)));
                })
                .into_any();
                let patch = name_patch.clone();
                let urls = self.paint.urls.clone();
                widget(Stack::row(0.0))
                    .bind(move |s: &mut Stack| {
                        let l = s.layout_mut();
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.flex_shrink = Some(1.0);
                        if !patch.is_empty() {
                            super::style_runtime::apply_style_ops_to_layout(&patch, l);
                            super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                        }
                    })
                    .children(text)
                    .into_any()
            }
        })
    }

    fn role(&self) -> Option<AnyView> {
        let shows = self.metrics.show_name
            && !self.inline()
            && self
                .data
                .log
                .overlay
                .with_untracked(|id| *id == crate::windows::OverlayId::History)
            && (self.metrics.chat || !self.data.settings.history.chat.separate);
        shows.then(|| {
            let key = if self.metrics.chat {
                "history-role-viewer"
            } else {
                "history-role-host"
            };
            let mut role_style = self.paint.time_style.clone();
            {
                let l = Arc::make_mut(&mut role_style.layout);
                l.font_size = Some(time_size(&self.data.h).max(11.0));
                l.flex_shrink = Some(0.0);
            }
            apply_node_text_style(&self.data.skin, &self.paint.css.role, &mut role_style);
            widget(Text::new(self.data.chrome.now_t(key)).style(role_style)).into_any()
        })
    }

    fn time(&self) -> Option<AnyView> {
        let at = local_time(self.data.row.item.at, self.data.h.time_seconds);
        match self.metrics.mode {
            RowMode::Stacked => self
                .metrics
                .show_time
                .then(|| widget(Text::new(at).style(self.paint.time_style.clone())).into_any()),
            RowMode::Inline => self.metrics.show_time.then(|| {
                widget(Stack::row(0.0).with_layout(|l| {
                    l.flex_shrink = Some(0.0);
                }))
                .children(widget(Text::new(at).style(self.paint.time_style.clone())))
                .into_any()
            }),
            RowMode::Card | RowMode::Notice => self.data.settings.history.show_time.then(|| {
                let (col_w, avatar_extra, pad) = (
                    self.metrics.col_w,
                    self.metrics.avatar_extra,
                    self.metrics.pad,
                );
                widget(Text::new(at).style(self.card_styles().1))
                    .visible(move || {
                        (col_w.get() + avatar_extra) - avatar_extra - pad.horizontal() >= 200.0
                    })
                    .into_any()
            }),
        }
    }

    fn reply(&self) -> Option<AnyView> {
        if !self.metrics.has_reply {
            return None;
        }
        let reply = self.data.row.item.reply.as_ref()?;
        let css = &self.paint.css;
        Some(super::super::quote::quote_view_with_states(
            self.data.ui,
            &self.data.skin,
            &self.data.h.reply,
            reply,
            &self.data.h.text,
            self.paint.backdrop,
            css.states.clone(),
            css.size,
            css.reduced,
        ))
    }

    fn icon(&self) -> Option<AnyView> {
        let look = self.paint.look.as_ref()?;
        let glyph = look
            .style
            .icon
            .as_ref()
            .filter(|glyph| !glyph.is_empty())?
            .clone();
        let mut style = NodeStyle::default();
        {
            let l = Arc::make_mut(&mut style.layout);
            l.font_size = Some(self.metrics.mark_size);
            l.text_ext.font_family = self.data.skin.fonts.accent.families.first().cloned();
            l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(look.icon)));
            l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
            l.flex_shrink = Some(0.0);
        }
        apply_node_text_style(&self.data.skin, &self.paint.css.event_icon, &mut style);
        set_event_ink(look, self.paint.platform.ink, look.icon, &mut style);
        Some(widget(Text::new(glyph).decorative().style(style)).into_any())
    }

    fn badge(&self) -> Option<AnyView> {
        let look = self.paint.look.as_ref()?;
        let (amount, plate, lettering) = look.badge.clone()?;
        let css = self.paint.css.event_badge.clone();
        let mut text_style = NodeStyle::default();
        {
            let l = Arc::make_mut(&mut text_style.layout);
            l.font_size = Some(self.metrics.badge_size);
            l.font_weight = Some(700);
            l.text_ext.font_family = self.data.skin.fonts.name.families.first().cloned();
            l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(lettering)));
            l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
            super::super::tnum(l);
        }
        if !css.is_empty() {
            apply_node_text_style(&self.data.skin, &css.text_only(), &mut text_style);
        }
        let platform = self.paint.platform.badge;
        // Each is chosen against the plate it stands on.
        let lettering = if platform {
            lettering
        } else {
            look.own_lettering
        };
        Arc::make_mut(&mut text_style.layout).paint_colors.color =
            Some(nana_ui_core::PaintColor::srgb(c(lettering)));
        let mut base_surface = Surface {
            fill: Some(c(plate)),
            radii: [BADGE_RADIUS; 4],
            ..Surface::default()
        };
        if !css.is_empty() {
            apply_surface_style(
                &self.data.skin,
                &css,
                &mut base_surface,
                &self.paint.urls,
                host_motion_suppressed(self.data.ui),
            );
        }
        if platform {
            base_surface.fill = Some(c(plate));
            base_surface.gradient = None;
            base_surface.material = None;
        }
        let urls = self.paint.urls.clone();
        let badge = widget(
            Stack::row(0.0)
                .padding_xy((self.metrics.badge_size * 0.6).round(), 1.0)
                .with_layout(move |l| {
                    l.flex_shrink = Some(0.0);
                    base_surface.apply(l);
                    if !css.is_empty() {
                        super::style_runtime::apply_style_ops_to_layout(&css, l);
                        super::style_runtime::rewrite_layout_asset_urls(l, &urls);
                    }
                    if platform {
                        base_surface.apply(l);
                    }
                }),
        )
        .children(widget(Text::new(amount).style(text_style)))
        .into_any();
        Some(if self.metrics.mode == RowMode::Card {
            widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                .children(badge)
                .into_any()
        } else {
            badge
        })
    }

    fn body(&self) -> AnyView {
        let ui = self.data.ui;
        let row_sig = self.data.row_sig;
        let body_skin = self.data.skin.clone();
        let body_look = self.paint.look.clone();
        let platform_ink = self.paint.platform.ink;
        let body_patch = self.paint.body_patch.clone();
        let body_urls = self.paint.urls.clone();
        let reduced_motion = self.data.chrome.reduced_motion.get_untracked();
        let sticker_scale = self.data.settings.assets.sticker_scale;
        let (exposed, surface_alpha) = (self.paint.exposed, self.paint.surface_alpha);
        let admission = Arc::clone(&self.data.shader_admission);
        dynamic(
            move || {
                row_sig.with(|r| {
                    (
                        r.reveal.is_some(),
                        r.reveal.as_ref().map(|x| {
                            (
                                x.shown,
                                x.hidden_from,
                                x.segment.as_ref().map(|s| s.origin_ms),
                            )
                        }),
                    )
                })
            },
            move |_| {
                let _admission_guard = enter_scene_shader_admission((*admission).clone());
                let row = row_sig.get_untracked();
                let skin = body_skin.clone();
                let entrance = Entrance {
                    kind: skin.dialogue.reveal.entrance.kind,
                    ms: skin.dialogue.reveal.entrance.ms,
                };
                let mut base = Base::history(&skin, entrance, reduced_motion);
                base.sticker_scale = sticker_scale;
                if let Some(look) = body_look.as_ref().filter(|l| l.text != base.color) {
                    base.color = look.text;
                    if look.fill.a >= 128 {
                        base.stroke = None;
                        base.shadow = None;
                    }
                }
                base.apply_css(&skin, &body_patch);
                // The scale multiplies whatever size the cascade decided.
                if row.item.kind != SourceKind::Typewriter {
                    let scale = body_look
                        .as_ref()
                        .map_or(skin.history.chat.text_scale, |l| l.scale);
                    if scale.is_finite() && scale > 0.0 {
                        base.size *= scale.clamp(0.3, 3.0);
                    }
                }
                if let Some(look) = body_look.as_ref() {
                    base.color = if platform_ink {
                        look.text
                    } else {
                        look.legible(base.color)
                    };
                }
                let dressed = body_look.as_ref().map(|look| look.dress(row.doc()));
                let doc = dressed.as_ref().unwrap_or_else(|| row.doc());
                let timing = match &row.reveal {
                    Some(r) => Timing::Reveal(r.clone()),
                    None => Timing::Static,
                };
                let see_through = exposed && surface_alpha < 0.5;
                let view = if see_through && base.stroke.is_none() {
                    document(ui, &transparent_text(doc, base.color), &base, timing)
                } else {
                    document(ui, doc, &base, timing)
                };
                if body_patch.is_empty() {
                    view
                } else {
                    let patch = body_patch.clone();
                    let urls = body_urls.clone();
                    let ink = body_look.is_some().then_some(base.color);
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Fill)
                            .with_layout(move |layout| {
                                super::style_runtime::apply_style_ops_to_layout(&patch, layout);
                                super::style_runtime::rewrite_layout_asset_urls(layout, &urls);
                                if let Some(ink) = ink {
                                    layout.paint_colors.color =
                                        Some(nana_ui_core::PaintColor::srgb(c(ink)));
                                }
                            }),
                    )
                    .children(view)
                    .into_any()
                }
            },
        )
        .into_any()
    }

    fn text(&self) -> Option<AnyView> {
        if self.boxed() {
            return self.metrics.has_text.then(|| self.body());
        }
        if !self.metrics.has_marks {
            return Some(self.body());
        }
        self.metrics.has_text.then(|| {
            widget(Stack::row(0.0).width(LengthSpec::Shrink).with_layout(|l| {
                l.flex_shrink = Some(1.0);
                l.min_width = Some(LengthSpec::Px(0.0));
            }))
            .children(self.body())
            .into_any()
        })
    }

    fn wrap_frame(&self, children: Vec<AnyView>) -> AnyView {
        row_frame(
            self.data.log,
            self.data.chrome,
            &self.data.settings,
            &self.data.h,
            self.data.row.item.at,
            &self.paint.row_patch,
            self.paint.row_surface.clone(),
            &self.paint.urls,
            children,
        )
    }

    fn section_bubble(&self, children: Vec<AnyView>) -> AnyView {
        let body = children.into_any();
        let shaders = log_surface_layers(
            self.data.ui,
            super::super::dialogue::Source::Display,
            &self.data.skin,
            &self.paint.bubble_surface,
            Some(self.data.shader_admission.as_ref()),
        );
        let layout_patch =
            (!self.paint.bubble_patch.is_empty()).then(|| self.paint.bubble_patch.clone());
        let urls = Some(self.paint.urls.clone());
        if self.boxed() {
            let col_w = self.metrics.col_w;
            let avatar_extra = self.metrics.avatar_extra;
            bubble_view_with(
                self.paint.bubble_surface.clone(),
                layout_patch,
                urls,
                self.paint.bubble_opacity,
                self.metrics.pad,
                true,
                move || col_w.get() + avatar_extra,
                shaders,
                body,
            )
        } else {
            bubble_view_with(
                self.paint.bubble_surface.clone(),
                layout_patch,
                urls,
                self.paint.bubble_opacity,
                self.metrics.pad,
                false,
                self.bubble_max(),
                shaders,
                body,
            )
        }
    }

    fn section_marks(&self, children: Vec<AnyView>) -> AnyView {
        if !self.metrics.has_marks {
            return children.into_any();
        }
        widget(
            Stack::row(ITEM_GAP)
                .width(LengthSpec::Shrink)
                .with_layout(|l| {
                    l.align_items = AlignSpec::Baseline;
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
        )
        .children(children)
        .into_any()
    }

    fn marked_bubble(&self) -> AnyView {
        self.section_bubble(vec![self.section_marks(vec![
            self.icon().into_any(),
            self.badge().into_any(),
            self.text().into_any(),
        ])])
    }

    fn section_entry(&self, children: Vec<AnyView>) -> AnyView {
        let col_w = self.metrics.col_w;
        let centered = self.metrics.centered;
        widget(Stack::column(ITEM_GAP).with_layout(move |l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.align_items = if centered {
                AlignSpec::Center
            } else {
                AlignSpec::Start
            };
        }))
        .bind(move |s: &mut Stack| {
            s.layout_mut().width = Some(LengthSpec::Px(col_w.get()));
        })
        .children(children)
        .into_any()
    }

    fn section_header(&self, children: Vec<AnyView>) -> Option<AnyView> {
        if !self.metrics.show_name && !self.metrics.show_time {
            return None;
        }
        let col_w = self.metrics.col_w;
        let centered = self.metrics.centered;
        let header_patch = self.paint.css.header.clone();
        let urls = self.paint.urls.clone();
        Some(
            widget(
                Stack::row(ITEM_GAP)
                    .align(AlignSpec::Center)
                    .justify(if centered {
                        nana_ui_core::JustifySpec::Center
                    } else {
                        nana_ui_core::JustifySpec::Start
                    })
                    .width(LengthSpec::Fill),
            )
            .bind(move |s: &mut Stack| {
                s.layout_mut().flex_wrap = if col_w.get() < 180.0 {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                };
                if !header_patch.is_empty() {
                    super::style_runtime::apply_style_ops_to_layout(&header_patch, s.layout_mut());
                    super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
                }
            })
            .children(children)
            .into_any(),
        )
    }

    fn section_quoted(&self, children: Vec<AnyView>) -> AnyView {
        if !self.metrics.has_reply {
            return children.into_any();
        }
        let centered = self.metrics.centered;
        let bubble_max = self.bubble_max();
        widget(
            Stack::column(QUOTE_GAP)
                .width(LengthSpec::Shrink)
                .with_layout(move |l| {
                    l.align_items = if centered {
                        AlignSpec::Center
                    } else {
                        AlignSpec::Start
                    };
                }),
        )
        .bind(move |s: &mut Stack| {
            s.layout_mut().max_width = Some(LengthSpec::Px(bubble_max()));
        })
        .children(children)
        .into_any()
    }

    fn section_fill(children: Vec<AnyView>) -> AnyView {
        widget(Stack::row(0.0).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(children)
        .into_any()
    }

    fn build_stacked(&self) -> AnyView {
        self.wrap_frame(vec![
            self.avatar().into_any(),
            self.section_entry(vec![
                self.section_header(vec![
                    self.name().into_any(),
                    self.role().into_any(),
                    self.time().into_any(),
                ])
                .into_any(),
                self.section_quoted(vec![self.reply().into_any(), self.marked_bubble()]),
            ]),
        ])
    }

    fn build_inline(&self) -> AnyView {
        let col_w = self.metrics.col_w;
        let h = self.data.h.clone();
        let (show_name, show_time) = (self.metrics.show_name, self.metrics.show_time);
        let inline_quote = if self.metrics.has_reply {
            Some(
                widget(Stack::column(0.0).with_layout(|l| {
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_shrink = Some(0.0);
                }))
                .bind(move |s: &mut Stack| {
                    let cw = col_w.get();
                    let indent = if show_name {
                        inline_name_width(&h, cw, show_time) + AVATAR_GAP
                    } else {
                        0.0
                    };
                    let l = s.layout_mut();
                    l.margin_left = Some(LengthSpec::Px(indent));
                    l.width = Some(LengthSpec::Px((cw - indent).max(40.0)));
                })
                .children(vec![self.reply().into_any()])
                .into_any(),
            )
        } else {
            None
        };
        let inline_line = widget(Stack::row(AVATAR_GAP).with_layout(|l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.align_items = AlignSpec::Baseline;
        }))
        .bind(move |s: &mut Stack| {
            s.layout_mut().width = Some(LengthSpec::Px(col_w.get()));
        })
        .children(vec![
            self.name().into_any(),
            Self::section_fill(vec![self.marked_bubble()]),
            self.time().into_any(),
        ])
        .into_any();
        let inline_col = widget(Stack::column(QUOTE_GAP).with_layout(|l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.align_items = AlignSpec::Start;
        }))
        .bind(move |s: &mut Stack| {
            s.layout_mut().width = Some(LengthSpec::Px(col_w.get()));
        })
        .children(vec![inline_quote.into_any(), inline_line])
        .into_any();
        self.wrap_frame(vec![self.avatar().into_any(), inline_col])
    }

    fn build_card(&self) -> AnyView {
        let header_patch = self.paint.css.header.clone();
        let header_urls = self.paint.urls.clone();
        let card_head = widget(
            Stack::row(ITEM_GAP)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .bind(move |s: &mut Stack| {
            if !header_patch.is_empty() {
                super::style_runtime::apply_style_ops_to_layout(&header_patch, s.layout_mut());
                super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &header_urls);
            }
        })
        .children(vec![
            self.icon().into_any(),
            self.name().into_any(),
            Self::section_fill(vec![]),
            self.badge().into_any(),
            self.time().into_any(),
        ])
        .into_any();
        let card_text = widget(Stack::column(CARD_BODY_GAP).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(vec![card_head, self.text().into_any()])
        .into_any();
        let card_inner = widget(
            Stack::row(AVATAR_GAP)
                .align(if self.metrics.has_text {
                    AlignSpec::Start
                } else {
                    AlignSpec::Center
                })
                .width(LengthSpec::Fill),
        )
        .children(vec![self.avatar().into_any(), card_text])
        .into_any();
        self.wrap_frame(vec![self.section_bubble(vec![card_inner])])
    }

    fn build_notice(&self) -> AnyView {
        let header_patch = self.paint.css.header.clone();
        let header_urls = self.paint.urls.clone();
        let notice_line = widget(
            Stack::row(ITEM_GAP)
                .width(LengthSpec::Fill)
                .with_layout(|l| {
                    l.align_items = AlignSpec::Baseline;
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
        )
        .bind(move |s: &mut Stack| {
            if !header_patch.is_empty() {
                super::style_runtime::apply_style_ops_to_layout(&header_patch, s.layout_mut());
                super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &header_urls);
            }
        })
        .children(vec![
            self.icon().into_any(),
            self.name().into_any(),
            Self::section_fill(vec![self.text().into_any()]),
            self.badge().into_any(),
        ])
        .into_any();
        self.wrap_frame(vec![self.section_bubble(vec![notice_line])])
    }
}

fn message_view(
    ui: Stage,
    row_sig: Signal<Arc<HistoryRow>>,
    follows: bool,
    skin: Arc<PreparedSkin>,
    settings: Arc<nanatype_settings::Settings>,
    col_w: Computed<f32>,
    shader_admission: Arc<RuntimeShaderAdmission>,
) -> AnyView {
    #[cfg(test)]
    ROWS_BUILT.set(ROWS_BUILT.get() + 1);
    let scope = RowScope::new(
        ui,
        row_sig,
        follows,
        skin,
        settings,
        col_w,
        shader_admission,
    );
    match scope.metrics.mode {
        RowMode::Stacked => scope.build_stacked(),
        RowMode::Inline => scope.build_inline(),
        RowMode::Card => scope.build_card(),
        RowMode::Notice => scope.build_notice(),
    }
}

/// A finished row: its avatar slot and content, fading with age when the
/// user set that.
#[allow(clippy::too_many_arguments)]
fn row_frame(
    log: LogStage,
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    h: &nanatype_skin::History,
    at: u64,
    patch: &StylePatch,
    surface: Option<Surface>,
    urls: &Arc<HashMap<String, String>>,
    children: Vec<AnyView>,
) -> AnyView {
    let fade_after = settings.history.fade_after_s;
    let patch = patch.clone();
    let urls = urls.clone();
    let row_padding = h.row_padding;
    widget(
        Stack::row(AVATAR_GAP)
            .align(AlignSpec::Start)
            .width(LengthSpec::Fill),
    )
    .bind(move |s: &mut Stack| {
        {
            let l = s.layout_mut();
            l.padding_left = Some(LengthSpec::Px(row_padding));
            l.padding_right = Some(LengthSpec::Px(row_padding));
        }
        if let Some(surface) = &surface {
            surface.apply(s.layout_mut());
        }
        super::style_runtime::apply_style_ops_to_layout(&patch, s.layout_mut());
        super::style_runtime::rewrite_layout_asset_urls(s.layout_mut(), &urls);
        if fade_after.is_some() {
            let opacity = row_opacity(log, chrome, at, fade_after);
            if patch.layout.opacity.is_none()
                && surface
                    .as_ref()
                    .is_none_or(|surface| surface.opacity.is_none())
            {
                s.layout_mut().opacity = Some(opacity);
            }
        }
    })
    .children(children)
    .into_any()
}

#[cfg(test)]
mod tree_tests {
    use nanatype_model::{Document, EventInfo, EventKind, SourceId};

    use super::*;
    use crate::ui::test_skin;

    fn row(key: u64, kind: SourceKind, text: &str, event: Option<EventKind>) -> Arc<HistoryRow> {
        Arc::new(HistoryRow {
            key,
            item: nanatype_model::HistoryItem {
                source: SourceId::local(),
                kind,
                line: None,
                author: "Nana".into(),
                avatar: None,
                doc: Document::plain(text),
                at: key * 1000,
                uid: None,
                reply: None,
                event: event.map(|kind| EventInfo {
                    kind,
                    amount: Some("¥30".into()),
                    color: None,
                }),
            },
            reveal: None,
        })
    }

    /// What the budget counts must be a tree the contract allows, since that
    /// is where the view's own lookups place the same parts.
    #[test]
    fn every_builtin_log_counts_a_tree_its_contract_allows() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let rows = [
            row(1, SourceKind::Typewriter, "hello", None),
            row(2, SourceKind::Chat, "hello", None),
            row(3, SourceKind::Event, "", Some(EventKind::Gift)),
            row(4, SourceKind::Event, "hello", Some(EventKind::SuperChat)),
            row(5, SourceKind::Event, "", Some(EventKind::Member)),
        ];
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            let settings = Arc::new(nanatype_settings::Settings::default());
            let ui = Stage::new(settings.clone(), skin.clone(), crate::i18n::Locale::ZhCn);
            let contract = skin
                .part_registry
                .contract_id_by_tag("nana-history")
                .unwrap();
            for width in [120.0, 400.0] {
                let tree = history_budget_tree(
                    contract.clone(),
                    &skin,
                    ui.history,
                    ui.chrome,
                    &settings,
                    &rows,
                    &[2],
                    [width, 600.0],
                    false,
                    true,
                );
                let checked = skin.part_registry.validate_tree(&tree);
                assert!(checked.is_ok(), "{} {width}: {checked:?}", entry.id);
            }
        }
    }

    /// The colours the host reads a row's sheet for are the ones the row draws:
    /// none of a built-in skin is so faint that the host has to replace it,
    /// and an event with a bubble of its own keeps no frame of the messages'.
    #[test]
    fn every_builtin_dresses_messages_and_events_apart() {
        let rgba = |color: Option<nana_ui_core::PaintColor>| {
            color.map(crate::ui::scene::style_runtime::rgba8)
        };
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut wrong = Vec::new();
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            let h = &skin.history;
            for (source, event, kind) in [
                ("typewriter", "none", None),
                ("chat", "none", None),
                ("event", "notice", Some(EventKind::Notice)),
                ("event", "gift", Some(EventKind::Gift)),
                ("event", "super_chat", Some(EventKind::SuperChat)),
                ("event", "member", Some(EventKind::Member)),
            ] {
                let states = BTreeMap::from(
                    [("source", source), ("event", event)]
                        .map(|(name, value)| (name.to_owned(), value.to_owned())),
                );
                let part =
                    |part: &str| resolve_history_part(&skin, part, &states, [420.0, 600.0], false);
                let look = kind.map(|kind| {
                    let row = row(1, SourceKind::Event, "", Some(kind));
                    EventLook::of(&skin, &row.item).unwrap()
                });
                let mut check = |what: &str, css: Option<Rgba8>, host: Rgba8| {
                    let Some(css) = css else { return };
                    if css != host && (css.a, host.a) != (0, 0) {
                        wrong.push(format!(
                            "{} {event} {what}: {css:?}, host {host:?}",
                            entry.id
                        ));
                    }
                };
                let bubble = part("bubble");
                check(
                    "fill",
                    // Only the fill has nothing to fall back to.
                    Some(rgba(bubble.fill()).unwrap_or(Rgba8::rgba(0, 0, 0, 0))),
                    look.as_ref().map_or(h.bubble.color, |look| look.fill),
                );
                let text = rgba(part("body").layout.paint_colors.color);
                check(
                    "text",
                    text,
                    look.as_ref().map_or(h.text.color, |look| look.text),
                );
                if let Some(look) = &look {
                    if look.layout != nanatype_skin::HistoryEventLayout::Bubble {
                        let name = rgba(part("name-text").layout.paint_colors.color);
                        check("name", name, look.name);
                    }
                    let icon = rgba(part("event-icon").layout.paint_colors.color);
                    check("icon", icon, look.icon);
                    if let Some((_, plate, ink)) = &look.badge {
                        let badge = part("event-badge");
                        check("badge", rgba(badge.fill()), *plate);
                        check("badge text", rgba(badge.layout.paint_colors.color), *ink);
                    }
                    if h.event.as_ref().unwrap().colors[&kind.unwrap()].has_surface && bubble.nana_ops.iter().any(|op| {
                            matches!(op, nanatype_style::NanaStyleOp::Frame(f) if f.resource.is_some())
                        }) {
                        wrong.push(format!("{} {event} keeps the bubble's frame", entry.id));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn a_part_is_found_under_the_parents_its_contract_names() {
        let skin = test_skin::skin(
            "",
            r#"nana-history[part="header"] nana-history[part="name-text"] { font-size: 33px; }"#,
            &[],
        );
        let name =
            resolve_history_part(&skin, "name-text", &BTreeMap::new(), [400.0, 600.0], false);
        assert_eq!(name.layout.font_size, Some(33.0));
    }
}
