//! Declarative `<LogFeed>` host renderer: scrollable history & danmaku feed
//! with search, speaker grouping, fade-out, glide animations, and unified
//! surface rendering via [`render_surface_with_layers`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, Computed, Implicit, IntoView, Signal, Transition, computed, dynamic, each, signal,
    watch_effect, widget,
};
use nana_ui::runtime::{
    Activate, AnimatableProperty, IconButton, NodeStyle, PaintTransform, ScrollAxes, ScrollView,
    SizeChanged, Stack, Text, TextChanged, TextInput, TextInputState,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, ControlSize, CssGradient, Easing, FlexWrap, GradientStop,
    LengthSpec, LinearGradient, OverflowSpec, PointerEventsSpec, PositionSpec, TransformOrigin,
};
use nanatype_core::HistoryRow;
use nanatype_model::{Document, Entrance, Inline, Rgba8, SourceKind, Stroke};
use nanatype_skin::{
    AvatarShape, HistoryAlign, HistoryEase, HistoryEntrance, HistoryEventLayout, HistoryLayout,
    HistoryTitle, PreparedSkin, Skin,
};
use nanatype_template::{DecorLayer, Edges, LogFeedKind};

use super::super::dialogue::{self, Base, Timing, document};
use super::super::history::event_look::EventLook;
use super::super::history::selection::{
    follow_ups, log_presence, query, row_opacity, search_allowed_for, visible_rows,
};
use super::super::surface::{
    self, Surface, SurfaceLayers, affine, render_surface_with_layers, render_surface_with_layers_by,
};
use super::super::{ChromeStage, DisplayStage, LogStage, Stage, c};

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
    log_frame(log_stage, move |scope| {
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
    log_frame(ui, move |scope| {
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
) -> AnyView {
    let gap = if first { 0.0 } else { row_gap(&skin, follows) };
    let origin = entrance(&skin.history, false).map(|(_, origin)| origin);
    let rule = (!first && !follows)
        .then(|| separator_view(&skin, gap))
        .flatten();
    let message = message_view(ui, row_sig, follows, skin.clone(), settings.clone(), col_w);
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
    skin: String,
    overrides: nanatype_settings::SkinOverrides,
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
            skin: s.skin.id.clone(),
            overrides: s.skin.overrides.clone(),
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
    materials_on: bool,
}

/// The message log's frame: the skin's margin, the window's size report
/// and the unlocked overlay's placeholder.
fn log_frame(
    ui: Stage,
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
    let key = move || {
        let skin = display.skin.get();
        (
            Arc::as_ptr(&skin) as usize,
            chrome
                .settings
                .with(|s| log.overlay.with_untracked(|id| LogSettings::of(id, s))),
            chrome.locale.get(),
            chrome.reduced_motion.get(),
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
            move || column_width(log, &skin, &settings)
        });
        let vp_h = computed({
            let skin = skin.clone();
            let settings = settings.clone();
            move || viewport_height(log, &skin, &settings)
        });
        let is_compact = computed(move || vp_h.get() < 180.0);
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
        };
        let h = &scope.skin.history;
        let [mt, mr, mb, ml] = h.panel.as_ref().map_or(h.margin, |p| p.margin).to_trbl();
        let unlocked = chrome.settings.with_untracked(|x| {
            log.overlay.with_untracked(|id| {
                id.window_config(x)
                    .is_some_and(|o| o.lock != nanatype_settings::Lock::Locked)
            })
        });
        widget(Stack::fill_column(0.0))
            .bind(move |s: &mut Stack| {
                let compact = is_compact.get();
                let l = s.layout_mut();
                l.padding_top = Some(LengthSpec::Px(if compact { mt.min(4.0) } else { mt }));
                l.padding_right = Some(LengthSpec::Px(mr));
                l.padding_bottom = Some(LengthSpec::Px(if compact { mb.min(4.0) } else { mb }));
                l.padding_left = Some(LengthSpec::Px(ml));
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
    let panel_surface =
        Surface::history_panel(&scope.skin).map(|s| s.materials(scope.materials_on));
    let layers = SurfaceLayers {
        below_decor: vec![log_decor(scope, DecorLayer::Below)],
        content: vec![log_title(scope), log_list(scope)],
        above_decor: vec![log_decor(scope, DecorLayer::Above)],
        extra_overlays,
        ..SurfaceLayers::default()
    };
    render_surface_with_layers(
        panel_surface.as_ref(),
        Stack::fill_column(0.0),
        |l| {
            l.position = PositionSpec::Relative;
        },
        None,
        layers,
    )
}

/// The log's still ornaments on `layer` (`[[history.decor]]`), shrunk with
/// a compact window.
fn log_decor(scope: &LogScope, layer: DecorLayer) -> AnyView {
    let display = scope.display;
    let skin = scope.skin.clone();
    let h = &skin.history;
    let materials_on = scope.materials_on;
    let vp_h = scope.vp_h;
    let compact_height = computed(move || {
        let height = vp_h.get();
        (height < 180.0).then_some(height)
    });
    if !h.decor.iter().any(|d| d.layer == layer) {
        return widget(Stack::row(0.0)).into_any();
    }
    let skin = skin.clone();
    dynamic(
        move || compact_height.get().map(|h| h.to_bits()),
        move |compact_bits| {
            let compact_h = compact_bits.map(f32::from_bits);
            let children: Vec<AnyView> = skin
                .history
                .decor
                .iter()
                .filter(|d| d.layer == layer)
                .map(|d| {
                    let image = d.image.as_ref().and_then(|path| {
                        display
                            .asset_urls
                            .with_untracked(|urls| urls.get(&format!("skin:{path}")).cloned())
                    });
                    let mut decor = d.clone();
                    if let Some(height) = compact_h {
                        let extent = decor
                            .size
                            .iter()
                            .filter_map(|v| match v {
                                nanatype_template::Len::Px(v) => Some(*v),
                                _ => None,
                            })
                            .fold(1.0_f32, f32::max);
                        let scale = (height * 0.25 / extent).min(1.0);
                        for v in &mut decor.size {
                            if let nanatype_template::Len::Px(v) = v {
                                *v *= scale;
                            }
                        }
                        decor.offset = decor.offset.map(|v| v * scale);
                        decor.text_size *= scale;
                    }
                    dialogue::decor(&skin, &decor, None::<fn() -> bool>, image, materials_on)
                })
                .collect();
            widget(Stack::row(0.0)).children(children).into_any()
        },
    )
    .into_any()
}

/// The log's title bar (`[history.title]`), hidden in a compact window.
fn log_title(scope: &LogScope) -> AnyView {
    let is_compact = scope.is_compact;
    scope
        .skin
        .history
        .title
        .as_ref()
        .map(|t| {
            widget(Stack::row(0.0).width(LengthSpec::Fill))
                .visible(move || !is_compact.get())
                .children(title_view(&scope.skin, t))
        })
        .into_any()
}

/// The search button that unfolds into a field.
fn log_search(scope: &LogScope) -> AnyView {
    search_bar(scope.log, scope.chrome)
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

    let row_signals: Arc<Mutex<HashMap<u64, Signal<Arc<HistoryRow>>>>> = Arc::default();
    let row_signals_effect = row_signals.clone();
    watch_effect(move || {
        shown_rows.with(|rows| sync_row_signals(&row_signals_effect, rows));
    });

    let row_slide = slide.clone();
    let row_skin = skin.clone();
    let row_settings = settings.clone();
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
    let h = &skin.history;
    let [pl, pt, pr, pb] = h.panel.as_ref().map_or(h.padding, |p| p.padding).to_ltrb();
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
fn search_bar(log: LogStage, chrome: ChromeStage) -> AnyView {
    let open = move || log.search.with(Option::is_some);
    let label = chrome.now_t("history-search");
    let close = chrome.now_t("history-search-close");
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
    );
    layer
        .visible(move || {
            chrome
                .settings
                .with(|s| log.overlay.with_untracked(|id| search_allowed_for(id, s)))
        })
        .children(
            cluster.children((
                widget(Stack::row(0.0).width(LengthSpec::Px(160.0)))
                    .visible(open)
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
                    ),
                widget(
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
                }),
            )),
        )
        .into_any()
}

/// The header bar across the top of the panel.
fn title_view(skin: &Skin, t: &HistoryTitle) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.font_size = Some(t.size);
        l.font_weight = Some(t.weight);
        l.text_ext.font_family = skin.fonts.name.families.first().cloned();
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(t.color)));
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    }
    let background = c(t.background);
    widget(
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
    .children(widget(Text::new(t.text.clone()).style(st)))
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

/// Space the list loses to the window padding, or to the panel's margin,
/// border and padding.
fn list_inset(h: &nanatype_skin::History) -> f32 {
    match &h.panel {
        Some(p) => {
            let [_, right, _, left] = p.shape.border_widths(p.border_width);
            p.margin.horizontal() + left + right + p.padding.horizontal()
        }
        None => h.margin.horizontal() + h.padding.horizontal(),
    }
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "·".into())
}

/// Width available to a row's text column.
fn column_width(log: LogStage, skin: &PreparedSkin, settings: &nanatype_settings::Settings) -> f32 {
    let w = viewport_width(log, skin, settings);
    let avatar = if settings.history.show_avatar && skin.history.avatar.shape != AvatarShape::None {
        skin.history.avatar.size + 10.0
    } else {
        0.0
    };
    (w - list_inset(&skin.history)
        - 2.0 * skin.history.row_padding
        - skin.history.column_inset
        - avatar)
        .max(1.0)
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

/// The rule between two speakers, in the middle of the gap above a row.
fn separator_view(skin: &Skin, gap: f32) -> Option<AnyView> {
    let rule = skin.history.separator.as_ref().filter(|r| r.width > 0.0)?;
    let color = skin.color(rule.color);
    let (width, inset, fade) = (rule.width, rule.inset, rule.fade);
    let clear = Rgba8::rgba(color.r, color.g, color.b, 0);
    let stop = |position: f32, col: Rgba8| GradientStop {
        position,
        color: nana_ui_core::PaintColor::srgb(c(col)),
    };
    Some(
        widget(Stack::row(0.0).with_layout(move |l| {
            l.position = PositionSpec::Absolute;
            l.offset_top = Some(LengthSpec::Px(((gap - width) / 2.0).max(0.0)));
            l.offset_left = Some(LengthSpec::Px(inset));
            l.offset_right = Some(LengthSpec::Px(inset));
            l.height = Some(LengthSpec::Px(width));
            l.pointer_events = Some(PointerEventsSpec::None);
            if fade {
                l.paint.background_layers = vec![BackgroundImage::Gradient(CssGradient::Linear(
                    LinearGradient {
                        angle_deg: 90.0,
                        stops: vec![
                            stop(0.0, clear),
                            stop(0.18, color),
                            stop(0.82, color),
                            stop(1.0, clear),
                        ],
                    },
                ))];
            } else {
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(color)));
            }
        }))
        .into_any(),
    )
}

/// Fade the entire bubble artwork as one layer via [`render_surface_with_layers`],
/// leaving its text at full strength.
fn bubble_view_with(
    surface: Surface,
    opacity: f32,
    pad: Edges,
    stretch: bool,
    max: impl Fn() -> f32 + Send + Sync + 'static,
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
    bubble_view_with(surface, opacity, pad, stretch, move || max, body)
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
    bubble_surface: Surface,
    bubble_opacity: f32,
    surface_alpha: f32,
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
    ) -> Self {
        let log = ui.history;
        let chrome = ui.chrome;
        let display = ui.display;
        let materials_on = super::super::materials::enabled(ui);
        let h = skin.history.clone();
        let backdrop = h
            .panel
            .as_ref()
            .and_then(|p| super::super::quote::backdrop(p.color, false));
        let exposed = backdrop.is_none();
        let show_avatar = settings.history.show_avatar && h.avatar.shape != AvatarShape::None;
        let cw = nana_ui::runtime::view::untrack(|| col_w.get());
        let row = row_sig.get_untracked();
        let inline = h.layout == HistoryLayout::Inline && cw >= 160.0;
        let centered = h.align == HistoryAlign::Center && !inline;
        let look = EventLook::of(&skin, &row.item);
        let boxed = look
            .as_ref()
            .map(|l| l.layout)
            .filter(|l| *l != HistoryEventLayout::Bubble);
        let mode = match boxed {
            Some(HistoryEventLayout::Notice) => RowMode::Notice,
            Some(_) => RowMode::Card,
            None if inline => RowMode::Inline,
            None => RowMode::Stacked,
        };
        let follows = follows && !inline && boxed.is_none();
        let size = h.avatar.size;
        let radius = match h.avatar.shape {
            AvatarShape::Circle => size / 2.0,
            _ => h.avatar.radius.unwrap_or(size * 0.18),
        };
        let chat = row.item.kind != SourceKind::Typewriter;
        let bubble_opacity = match &look {
            Some(look) => look.opacity,
            None if chat => h.chat.bubble_opacity.clamp(0.0, 1.0),
            None => 1.0,
        };
        let has_reply = row.item.reply.is_some() && settings.history.show_quote && h.reply.visible;
        let accent = skin.palette().accent;
        let (fill, fill_gradient) = match h.avatar.color {
            Some(col) => (skin.color(col), None),
            None => (accent, Some(avatar_gradient(accent, lighten(accent, 0.35)))),
        };
        let ring = h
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
            } else if let Some(col) = look.as_ref().and_then(|l| l.style.name_color) {
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(skin.color(col))));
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
        let name_plate = Surface::history_name_plate(&skin).map(|s| s.materials(materials_on));
        let plate_pad = h.name_plate.as_ref().map_or([0.0; 2], |p| p.padding);
        let plate_border = name_plate
            .as_ref()
            .and_then(|p| p.border.as_ref())
            .map_or(0.0, |b| b.widths[1] + b.widths[3]);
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
        let show_name = settings.history.show_name && !row.item.author.is_empty() && !follows;
        let show_time =
            settings.history.show_time && !follows && (!inline || inline_time_fits(&h, cw));
        let shows_role = show_name
            && !inline
            && log
                .overlay
                .with_untracked(|id| *id == crate::windows::OverlayId::History)
            && (chat || !settings.history.chat.separate);
        let card_styles = look.as_ref().map(|look| {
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

        let pad = look.as_ref().map_or(h.bubble.padding, |l| l.pad);
        let frame_url = h.bubble.frame.as_ref().and_then(|f| {
            display
                .asset_urls
                .with_untracked(|m| m.get(&format!("skin:{}", f.image)).cloned())
        });
        let mut bubble_surface = match &look {
            Some(look) => look.surface(&skin, frame_url),
            None => Surface::bubble(&skin, frame_url),
        }
        .materials(materials_on);
        let surface_alpha =
            f32::from(look.as_ref().map_or(h.bubble.color, |l| l.fill).a) * bubble_opacity;
        if follows {
            bubble_surface.radii[0] = bubble_surface.radii[0].max(h.bubble.radius);
        }
        let mark_size = (h.text.size * look.as_ref().map_or(1.0, |l| l.scale)).max(9.0);
        let badge_size = (mark_size * 0.72).max(10.0);
        let has_marks = look.as_ref().is_some_and(|l| {
            l.icon_view(&skin, mark_size).is_some() || l.badge_view(&skin, badge_size).is_some()
        });
        let has_text = look
            .as_ref()
            .map(|look| look.dress(row.doc()))
            .is_none_or(|doc| !doc.is_blank());
        let avatar_extra = if show_avatar { size + AVATAR_GAP } else { 0.0 };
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
                bubble_surface,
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
        if self.metrics.follows {
            return Some(
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Px(size))
                        .with_layout(|l| l.flex_shrink = Some(0.0)),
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
        let asset = self.data.row.item.avatar.clone();
        let (radius, ring, fill, fill_gradient) = (
            self.avatar.radius,
            self.avatar.ring,
            self.avatar.fill,
            self.avatar.fill_gradient.clone(),
        );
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
        render_surface_with_layers_by(
            self.paint.name_plate.as_ref(),
            Stack::row(0.0).padding_xy(plate_pad[0], plate_pad[1]),
            |l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.overflow_x = OverflowSpec::Hidden;
                l.flex_shrink = Some(1.0);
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
        Some(match self.metrics.mode {
            RowMode::Stacked => self.plated_name(),
            RowMode::Inline => {
                let h = self.data.h.clone();
                let show_time = self.metrics.show_time;
                widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                    .bind(move |s: &mut Stack| {
                        s.layout_mut().width = Some(LengthSpec::Px(inline_name_width(
                            &h,
                            col_w.get(),
                            show_time,
                        )));
                    })
                    .children(self.plated_name())
                    .into_any()
            }
            RowMode::Card => widget(Stack::row(0.0).with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
                l.overflow_x = OverflowSpec::Hidden;
            }))
            .children(widget(
                Text::new(self.data.row.item.author.clone())
                    .style(self.card_styles().0)
                    .truncating(),
            ))
            .into_any(),
            RowMode::Notice => {
                let avatar_extra = self.metrics.avatar_extra;
                let mut style = self.card_styles().0;
                Arc::make_mut(&mut style.layout).max_width = Some(LengthSpec::Px(
                    ((self.metrics.cw + avatar_extra) * 0.4).max(32.0),
                ));
                widget(
                    Text::new(self.data.row.item.author.clone())
                        .style(style)
                        .truncating(),
                )
                .bind(move |t: &mut Text| {
                    let rw = col_w.get() + avatar_extra;
                    Arc::make_mut(&mut t.style.layout).max_width =
                        Some(LengthSpec::Px((rw * 0.4).max(32.0)));
                })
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
        Some(super::super::quote::quote_view(
            self.data.ui,
            &self.data.skin,
            &self.data.h.reply,
            reply,
            &self.data.h.text,
            self.paint.backdrop,
        ))
    }

    fn icon(&self) -> Option<AnyView> {
        self.paint
            .look
            .as_ref()
            .and_then(|l| l.icon_view(&self.data.skin, self.metrics.mark_size))
    }

    fn badge(&self) -> Option<AnyView> {
        let badge = self
            .paint
            .look
            .as_ref()
            .and_then(|l| l.badge_view(&self.data.skin, self.metrics.badge_size))?;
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
        let reduced_motion = self.data.chrome.reduced_motion.get_untracked();
        let sticker_scale = self.data.settings.assets.sticker_scale;
        let (exposed, surface_alpha) = (self.paint.exposed, self.paint.surface_alpha);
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
                let row = row_sig.get_untracked();
                let skin = body_skin.clone();
                let entrance = Entrance {
                    kind: skin.dialogue.reveal.entrance.kind,
                    ms: skin.dialogue.reveal.entrance.ms,
                };
                let mut base = Base::history(&skin, entrance, reduced_motion);
                base.sticker_scale = sticker_scale;
                if row.item.kind != SourceKind::Typewriter {
                    let scale = body_look
                        .as_ref()
                        .map_or(skin.history.chat.text_scale, |l| l.scale);
                    if scale.is_finite() && scale > 0.0 {
                        base.size *= scale.clamp(0.3, 3.0);
                    }
                }
                if let Some(look) = body_look.as_ref().filter(|l| l.text != base.color) {
                    base.color = look.text;
                    if look.fill.a >= 128 {
                        base.stroke = None;
                        base.shadow = None;
                    }
                }
                let dressed = body_look.as_ref().map(|look| look.dress(row.doc()));
                let doc = dressed.as_ref().unwrap_or_else(|| row.doc());
                let timing = match &row.reveal {
                    Some(r) => Timing::Reveal(r.clone()),
                    None => Timing::Static,
                };
                let see_through = exposed && surface_alpha < 128.0;
                if see_through && base.stroke.is_none() {
                    document(ui, &transparent_text(doc, base.color), &base, timing)
                } else {
                    document(ui, doc, &base, timing)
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
            children,
        )
    }

    fn section_bubble(&self, children: Vec<AnyView>) -> AnyView {
        let body = children.into_any();
        if self.boxed() {
            let col_w = self.metrics.col_w;
            let avatar_extra = self.metrics.avatar_extra;
            bubble_view_with(
                self.paint.bubble_surface.clone(),
                self.paint.bubble_opacity,
                self.metrics.pad,
                true,
                move || col_w.get() + avatar_extra,
                body,
            )
        } else {
            bubble_view_with(
                self.paint.bubble_surface.clone(),
                self.paint.bubble_opacity,
                self.metrics.pad,
                false,
                self.bubble_max(),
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
        let card_head = widget(
            Stack::row(ITEM_GAP)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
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
        let notice_line = widget(
            Stack::row(ITEM_GAP)
                .width(LengthSpec::Fill)
                .with_layout(|l| {
                    l.align_items = AlignSpec::Baseline;
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
        )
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
) -> AnyView {
    #[cfg(test)]
    ROWS_BUILT.set(ROWS_BUILT.get() + 1);
    let scope = RowScope::new(ui, row_sig, follows, skin, settings, col_w);
    match scope.metrics.mode {
        RowMode::Stacked => scope.build_stacked(),
        RowMode::Inline => scope.build_inline(),
        RowMode::Card => scope.build_card(),
        RowMode::Notice => scope.build_notice(),
    }
}

/// A finished row: its avatar slot and content, fading with age when the
/// user set that.
fn row_frame(
    log: LogStage,
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    h: &nanatype_skin::History,
    at: u64,
    children: Vec<AnyView>,
) -> AnyView {
    let fade_after = settings.history.fade_after_s;
    let view = widget(
        Stack::row(AVATAR_GAP)
            .align(AlignSpec::Start)
            .width(LengthSpec::Fill),
    )
    .bind(move |s: &mut Stack| {
        if fade_after.is_none() {
            return;
        }
        s.layout_mut().opacity = Some(row_opacity(log, chrome, at, fade_after));
    })
    .children(children)
    .into_any();
    if h.row_padding > 0.0 {
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .padding_xy(h.row_padding, 0.0),
        )
        .children(view)
        .into_any()
    } else {
        view
    }
}
