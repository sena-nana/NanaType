use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, Computed, Implicit, IntoView, Signal, computed, dynamic, each, signal, watch_effect,
    widget,
};
use nana_ui::runtime::{
    Activate, AnimatableProperty, IconButton, NodeStyle, ScrollAxes, ScrollView, SizeChanged,
    Stack, Text, TextChanged, TextInput, TextInputState,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, PointerEventsSpec, PositionSpec};
use nanatype_core::HistoryRow;
use nanatype_skin::{HistoryLayout, HistoryTitle, PreparedSkin, Skin};
use nanatype_template::DecorLayer;

use super::super::dialogue;
use super::super::surface::{Surface, affine};
use super::super::{ChromeStage, DisplayStage, LogStage, Stage, c};
use super::row::{
    RECEDE_MS, ROW_GENTLE, column_width, entrance, glide_ease, inline_time_fits, message_view,
    row_gap, separator_view, viewport_height,
};
use super::selection::{follow_ups, log_presence, query, search_allowed_for, visible_rows};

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

/// Rows already on screen glide to their new place instead of jumping
/// there. `follow_end` scrolls to a new row at once (in `BottomToTop`), and
/// the list's own FLIP sees no scroll; so the list's outer layer jumps back
/// by each move and its inner layer eases the same distance back out. Each
/// layout event adds only its own part of the move, so they may arrive in
/// any order.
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
/// Signals are created in each `each` item's own scope (`row_signal_for`) so
/// `watch_effect` re-runs never dispose live row signals.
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

/// The settings the history window reads while it builds its rows; the
/// rest (sound, hotkeys, integrations, the dialogue's own window...) never
/// changes what the log shows.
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
            log_panel(
                scope,
                vec![
                    log_decor(scope, DecorLayer::Below),
                    log_title(scope),
                    log_list(scope),
                    log_decor(scope, DecorLayer::Above),
                    overlay(),
                ],
            ),
            search.then(|| log_search(scope)).into_any(),
        ]
    })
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
/// and the unlocked overlay's placeholder. `parts` builds what it holds
/// from its scope. Rebuilding mounts every row anew, so only what the log is
/// drawn from rebuilds it: not every edit, which replaces the whole
/// settings value, and never viewport width/height changes.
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

/// The log's panel (`[history.panel]`), holding `children`.
fn log_panel(scope: &LogScope, children: Vec<AnyView>) -> AnyView {
    let panel_surface =
        Surface::history_panel(&scope.skin).map(|s| s.materials(scope.materials_on));
    widget(
        Surface::optional_stack(panel_surface.as_ref(), Stack::fill_column(0.0)).with_layout(
            move |l| {
                l.position = PositionSpec::Relative;
            },
        ),
    )
    .children(children)
    .into_any()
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
    // Takes the panel's height left under the title (and no more), so the
    // list scrolls inside it instead of running past the window's foot.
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
        // `TopToBottom` starts at the top and puts the newest row first;
        // `BottomToTop` anchors short logs to the bottom and `follow_end`
        // keeps overflowing logs scrolled to the newest row at the end.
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
    // Across the window's top, at its end; only the field and the button
    // take clicks, so the rest still drags the window.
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
                        // Folding clears it, so it opens empty.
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
