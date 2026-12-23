//! Isolated, scaled samples of a skin routed through the scene engine.
//! Each preview mounts with its own [`PreviewChannel`]: no live draft, history,
//! or sibling preview channel is written.
mod assets;
mod draft;
mod look;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use nana_ui::runtime::view::{
    AnyView, IntoView, RaisedSurfacePainter, Signal, computed, dynamic, signal, untrack, widget,
};
use nana_ui::runtime::{Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec,
    RadiusTier, TransformOrigin,
};
use nanatype_core::{DisplayView, Reveal};
use nanatype_model::{
    ChatRef, ChatUser, Entrance, EntranceKind, EventInfo, EventKind, HistoryItem, SourceId,
    SourceKind,
};
use nanatype_skin::PreparedSkin;

use super::effects::Registry;
use super::kit::{gap, hint, inset};
use super::{ChromeStage, PreviewStage, Stage, dialogue, materials};

pub(crate) use assets::builtin_font_by_family;
pub use assets::{
    PreparedPreview, PreviewFont, PreviewJob, SkinPreview, StageAssets, apply_skin_preview,
    prepare_skin_preview, preview_font,
};
use draft::draft_in;
pub use draft::{Draft, InvalidProfile, Pane, ParamDraft, change, default_size, draft};
use look::staged_in;
pub use look::{
    Change, EffectsDraft, LookDraft, OverlayDraft, Pending, catalogue_skin, change_effects,
    change_overlay, discard, kept_by, pending, pick_skin, set_template, skin_of, staged,
};

/// Live per-preview playback channels, automatically cleaned up on [`Drop`].
static CHANNELS: LazyLock<Registry<PreviewChannel>> = LazyLock::new(Default::default);

/// Per-preview isolated reactive playback channel.
///
/// Each mounted preview (`stage_pair` / `SampleStage`) owns private signals for
/// its display sample line, exit duration, speaker name, and history playback
/// clock so concurrent previews never overwrite each other or the host stage.
pub struct PreviewChannel {
    id: u64,
    host_shader_preview: Signal<bool>,
    pub display: Signal<Arc<DisplayView>>,
    pub text_exit_ms: Signal<u16>,
    pub name: Signal<String>,
    pub playback: Signal<(u64, u64)>,
}

impl Drop for PreviewChannel {
    fn drop(&mut self) {
        CHANNELS.remove(self.id);
    }
}

impl PreviewChannel {
    /// Allocate and register a fresh channel tied to `chrome`'s lifecycle.
    pub fn register(chrome: ChromeStage, name: String) -> Arc<Self> {
        let id = CHANNELS.next_id();
        let entrance = Entrance {
            kind: EntranceKind::None,
            ms: 0,
        };
        let channel = Arc::new(Self {
            id,
            host_shader_preview: chrome.shader_preview,
            display: signal(Arc::new(DisplayView::empty(entrance))),
            text_exit_ms: signal(0),
            name: signal(name),
            playback: signal((0, 0)),
        });
        CHANNELS.insert(id, &channel);
        channel
    }

    /// Bind this channel's signals onto a private preview [`PreviewStage`].
    pub fn attach(&self, stage: &mut PreviewStage) {
        stage.display = self.display;
        stage.text_exit_ms = self.text_exit_ms;
        stage.name = self.name;
        stage.playback = self.playback;
    }

    fn signals(&self) -> ChannelSignals {
        ChannelSignals {
            display: self.display,
            text_exit_ms: self.text_exit_ms,
            playback: self.playback,
        }
    }
}

#[derive(Clone, Copy)]
struct ChannelSignals {
    display: Signal<Arc<DisplayView>>,
    text_exit_ms: Signal<u16>,
    playback: Signal<(u64, u64)>,
}

impl ChannelSignals {
    fn from_stage(preview: PreviewStage) -> Self {
        Self {
            display: preview.display,
            text_exit_ms: preview.text_exit_ms,
            playback: preview.playback,
        }
    }
}

fn active_channels(chrome: ChromeStage) -> Vec<Arc<PreviewChannel>> {
    CHANNELS
        .snapshot()
        .into_iter()
        .filter(|ch| ch.host_shader_preview == chrome.shader_preview)
        .collect()
}

fn min_deadline(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    }
}

/// Whether the skin previews on screen have effects that move, so the window
/// showing them needs frames.
pub fn animating(ui: Stage, now: u64) -> bool {
    super::shader_effects::preview_animating(ui)
        || super::text_effects::light::preview_animating(ui, now)
        || super::text_effects::scramble::preview_animating(ui, now)
}

/// One prepared skin and the private stage + [`PreviewChannel`] both windows draw from.
struct SampleStage {
    preview: Stage,
    channel: Arc<PreviewChannel>,
    skin: Arc<PreparedSkin>,
    urls: Arc<HashMap<String, String>>,
    display: [f32; 2],
    history: [f32; 2],
}

/// How long this skin's text takes to leave during preview playback.
fn preview_text_exit_ms(skin: &PreparedSkin, materials_enabled: bool) -> u16 {
    if !materials_enabled {
        return 0;
    }
    if let Some(scramble) = &skin.dialogue.reveal.scramble {
        return scramble.exit_ms;
    }
    skin.dialogue
        .reveal
        .exit
        .as_ref()
        .filter(|exit| exit.ms > 0)
        .filter(|exit| {
            exit.material
                .as_ref()
                .is_some_and(|name| skin.material_programs.contains_key(name))
        })
        .map(|exit| exit.ms)
        .unwrap_or(0)
}

/// Populate `ready.channel` with the preview sample line and route the Display
/// preview through [`super::scene::render_scene`] with `TEMPLATE_DIALOGUE`, or
/// `TEMPLATE_SUBTITLE_LINE` when the display window draws a single-line bar.
fn display_scene_view(ready: &SampleStage, chrome: ChromeStage, text: &str) -> AnyView {
    play_sample_line(ready, chrome, chrome.now_t("skins-preview-name"), text);
    let skin = &ready.skin;
    let single_line = skin.dialogue.overflow.unwrapped();
    let template_id = if single_line {
        nanatype_template::TEMPLATE_SUBTITLE_LINE
    } else {
        nanatype_template::TEMPLATE_DIALOGUE
    };
    let settings = ready.preview.chrome.settings.get_untracked();
    let force_universal = settings.overlays.display.force_universal_template;
    let template =
        crate::canvas::resolve_overlay_template(template_id, skin, None, force_universal)
            .map(|resolved| Arc::new(resolved.spec.clone()))
            .expect("the dialogue templates are built in");
    let is_vertical = crate::windows::OverlayId::Display.vertical_text(&settings, skin);
    super::scene::render_scene(super::scene::SceneInput {
        stage: ready.preview,
        skin: skin.clone(),
        template,
        params: Arc::default(),
        urls: ready.urls.clone(),
        media: ready.preview.scene.media_scene,
        lyrics: ready.preview.scene.lyrics_scene,
        display: ready.channel.display,
        history: ready.preview.history.rows,
        size: signal(ready.display),
        single_line: signal(single_line),
        is_vertical: signal(is_vertical),
        dialogue_source: dialogue::Source::Preview,
        script_package: None,
        force_universal,
    })
}

/// Start `preview_name` saying the sample line on `ready`'s channel.
fn play_sample_line(ready: &SampleStage, chrome: ChromeStage, preview_name: String, text: &str) {
    let skin = &ready.skin;
    ready.preview.display.skin.set(skin.clone());
    ready.preview.display.size.set(ready.display);
    ready.channel.name.set(preview_name.clone());

    let doc = nanatype_markup::parse(text).doc;
    let now = crate::clock::now_ms();
    let units = doc.unit_count() as u32;
    let materials_enabled = materials::enabled(ready.preview);
    let animate_text = chrome.shader_preview.get_untracked()
        && !chrome.reduced_motion.get_untracked()
        && materials_enabled
        && (skin.dialogue.reveal.light.is_some()
            || skin.dialogue.reveal.scramble.is_some()
            || skin.entrance_needs_text_layout());
    let entrance = if animate_text {
        Entrance {
            kind: skin.dialogue.reveal.entrance.kind,
            ms: skin.dialogue.reveal.entrance.ms,
        }
    } else {
        Entrance {
            kind: EntranceKind::None,
            ms: 0,
        }
    };
    let reveal = if animate_text {
        Reveal {
            visible_from: 0,
            shown: 0,
            hidden_from: units,
            segment: Some(nanatype_core::SegmentReveal {
                origin_ms: now,
                start: 0,
                reveal_ms: (0..units).map(|i| i * 65).collect::<Vec<_>>().into(),
            }),
            unit_times: None,
        }
    } else {
        Reveal::full(units)
    };
    let mut display = DisplayView::empty(entrance);
    display.revision = 1;
    display.line = Some(dialogue::fresh_preview_line());
    display.doc = Arc::new(doc);
    display.speaker.name = preview_name;
    display.reveal = reveal;
    display.empty = false;
    ready
        .channel
        .text_exit_ms
        .set(preview_text_exit_ms(skin, materials_enabled));
    ready.channel.display.set(Arc::new(display));
}

fn history_scene_view(ready: &SampleStage) -> AnyView {
    let force_universal = ready
        .preview
        .chrome
        .settings
        .with_untracked(|s| s.overlays.history.force_universal_template);
    let template = crate::canvas::resolve_overlay_template(
        nanatype_template::TEMPLATE_HISTORY,
        &ready.skin,
        None,
        force_universal,
    )
    .map(|resolved| Arc::new(resolved.spec.clone()))
    .expect("the history template is built in");
    super::scene::render_scene(super::scene::SceneInput {
        stage: ready.preview,
        skin: ready.skin.clone(),
        template,
        params: Arc::default(),
        urls: ready.urls.clone(),
        media: ready.preview.scene.media_scene,
        lyrics: ready.preview.scene.lyrics_scene,
        display: ready.channel.display,
        history: ready.preview.history.rows,
        size: signal(ready.history),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: dialogue::Source::Preview,
        script_package: None,
        force_universal,
    })
}

#[cfg(test)]
pub fn sample_history(
    ui: Stage,
    base: &PreparedSkin,
    id: &str,
    draft: &Draft,
) -> Option<(AnyView, [f32; 2])> {
    let chrome = ui.chrome;
    let settings = chrome.settings.get_untracked();
    let mut ready = sample_stage(chrome, &settings, base, id, draft, Arc::default())?;
    let rows = designed_history(chrome);
    play_history(
        &mut ready.preview,
        Arc::clone(&ready.channel),
        chrome,
        Arc::new(rows),
    );
    Some((history_scene_view(&ready), ready.history))
}

/// Personalise and prepare `base` once. Display and history share this skin
/// and its dedicated [`PreviewChannel`].
fn sample_stage(
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    base: &PreparedSkin,
    id: &str,
    draft: &Draft,
    urls: Arc<HashMap<String, String>>,
) -> Option<SampleStage> {
    let profile = draft.profile(base).ok()?;
    let mut settings = settings.clone();
    settings.skin.id = id.to_owned();
    let name = chrome.now_t("skins-preview-name");
    settings.general.characters = vec![nanatype_settings::Character {
        name: name.clone(),
        ..Default::default()
    }];
    settings.general.character = 0;
    settings
        .skin
        .personalizations
        .insert(id.to_owned(), profile);
    settings.overlays.history.lock = nanatype_settings::Lock::Locked;
    settings.history.hide_latest = nanatype_settings::HideLatest::Never;
    settings.history.fade_after_s = None;
    settings.history.show_time = true;
    let skin = Arc::new(crate::skin_theme::prepare(
        &crate::skin_theme::personalized(base, &settings, id),
        &Default::default(),
        &Default::default(),
        chrome.locale.get_untracked().tag(),
    ));
    let single_line = crate::windows::OverlayId::Display.single_line(&settings, &skin, None);
    let restore = skin.dialogue.overflow;
    let skin = crate::skin_theme::for_window(skin, single_line, restore);
    let settings = Arc::new(settings);
    let display = crate::canvas::size_of(&crate::windows::OverlayId::Display, &skin, &settings);
    let history = crate::canvas::size_of(&crate::windows::OverlayId::History, &skin, &settings);
    let mut preview = Stage::new(settings, skin.clone(), chrome.locale.get_untracked());
    preview.display.asset_urls.set(urls.clone());
    preview.chrome.reduced_motion = chrome.reduced_motion;
    preview.display.now = signal(crate::clock::now_ms());
    // Background stroke maps announce themselves on the host's epoch; a
    // private one would leave the sample on the plain fade until it replays.
    preview.chrome.layout_epoch = chrome.layout_epoch;
    preview.chrome.shader_epoch = chrome.shader_epoch;
    preview.chrome.shader_preview = chrome.shader_preview;
    preview.chrome.live_preview = chrome.live_preview;

    let channel = PreviewChannel::register(chrome, name);
    channel.attach(&mut preview.preview);
    Some(SampleStage {
        preview,
        channel,
        skin,
        urls,
        display: [display.0, display.1],
        history: [history.0, history.1],
    })
}

fn history_row(
    key: u64,
    kind: SourceKind,
    author: String,
    uid: Option<&str>,
    reply: Option<ChatRef>,
    at: u64,
    markup: String,
) -> nanatype_core::HistoryRow {
    let parsed = nanatype_markup::parse(&markup);
    debug_assert!(
        parsed.diagnostics.is_empty(),
        "{markup:?} {:?}",
        parsed.diagnostics
    );
    let doc = parsed.doc;
    nanatype_core::HistoryRow {
        key,
        item: HistoryItem {
            source: if kind == SourceKind::Typewriter {
                SourceId::local()
            } else {
                SourceId("blivechat".into())
            },
            kind,
            line: None,
            author,
            avatar: None,
            doc: doc.clone(),
            at,
            uid: uid.map(str::to_owned),
            reply: reply.map(Box::new),
            event: None,
        },
        reveal: None,
    }
}

/// History preview rows, oldest first. Twenty seconds keeps a follow-up in
/// one speaker group; three minutes starts another. The host, a viewer, a
/// long name, a reply, a gift and a membership each appear once.
fn designed_history(chrome: ChromeStage) -> Vec<Arc<nanatype_core::HistoryRow>> {
    let host = chrome.now_t("skins-preview-name");
    let viewer = chrome.now_t("skin-edit-history-viewer-name");
    let said = chrome.now_t("skin-edit-history-viewer");
    let quote = ChatRef::new(
        ChatUser {
            uid: "preview-viewer".into(),
            name: viewer.clone(),
            avatar: None,
        },
        &said,
        SourceKind::Chat,
    );
    let t0 = 1_700_000_000_000u64;
    let paid_viewer = viewer.clone();
    let mut rows = vec![
        history_row(
            0,
            SourceKind::Typewriter,
            host.clone(),
            None,
            None,
            t0,
            chrome.now_t("skin-edit-history-host"),
        ),
        history_row(
            1,
            SourceKind::Typewriter,
            host.clone(),
            None,
            None,
            t0 + 20_000,
            chrome.now_t("skin-edit-history-host-more"),
        ),
        history_row(
            2,
            SourceKind::Typewriter,
            host.clone(),
            None,
            None,
            t0 + 200_000,
            chrome.now_t("skin-edit-history-long"),
        ),
        history_row(
            3,
            SourceKind::Chat,
            viewer.clone(),
            Some("preview-viewer"),
            None,
            t0 + 260_000,
            said,
        ),
        history_row(
            4,
            SourceKind::Chat,
            viewer,
            Some("preview-viewer"),
            None,
            t0 + 275_000,
            chrome.now_t("skin-edit-history-viewer-more"),
        ),
        history_row(
            5,
            SourceKind::Chat,
            chrome.now_t("skin-edit-long-name"),
            Some("preview-long"),
            None,
            t0 + 400_000,
            chrome.now_t("skin-edit-history-long-body"),
        ),
        history_row(
            6,
            SourceKind::Typewriter,
            host,
            None,
            Some(quote),
            t0 + 460_000,
            chrome.now_t("skin-edit-history-reply"),
        ),
        history_row(
            7,
            SourceKind::Event,
            chrome.now_t("skin-edit-history-fan-name"),
            Some("preview-fan"),
            None,
            t0 + 520_000,
            chrome.now_t("skin-edit-history-gift"),
        ),
        history_row(
            8,
            SourceKind::Event,
            chrome.now_t("skin-edit-history-captain-name"),
            Some("preview-captain"),
            None,
            t0 + 580_000,
            chrome.now_t("skin-edit-history-member"),
        ),
        history_row(
            9,
            SourceKind::Event,
            paid_viewer,
            Some("preview-viewer"),
            None,
            t0 + 640_000,
            format!(
                "[b]¥30 [/b]{}",
                chrome.now_t("skin-edit-history-viewer-more")
            ),
        ),
    ];
    // Each event names its kind, so a skin's gift, membership and paid
    // message looks all show.
    let event = |kind, amount: Option<&str>, color| EventInfo {
        kind,
        amount: amount.map(str::to_owned),
        color,
    };
    rows[7].item.event = Some(event(EventKind::Gift, Some("¥1"), None));
    rows[8].item.event = Some(event(EventKind::Member, Some("¥138"), None));
    rows[9].item.event = Some(event(EventKind::SuperChat, Some("¥30"), Some(0x00e5ff)));
    rows.into_iter().map(Arc::new).collect()
}

/// How long one history-sample message stays before the next appears.
const HISTORY_PLAYBACK_STEP_MS: u64 = 2_000;

fn history_looping(chrome: ChromeStage) -> bool {
    nana_ui::runtime::view::untrack(|| chrome.live_preview.get())
        && !chrome.reduced_motion.get_untracked()
}

/// Reveal the next sample message when one is due across all mounted preview
/// channels for `ui`. The first call only starts the clock. Returns when the
/// following message is due.
pub fn tick_history_playback(ui: Stage, now: u64) -> Option<u64> {
    let mut next = tick_history_channel(ChannelSignals::from_stage(ui.preview), ui.chrome, now);
    for ch in active_channels(ui.chrome) {
        next = min_deadline(next, tick_history_channel(ch.signals(), ui.chrome, now));
    }
    next
}

fn tick_history_channel(channel: ChannelSignals, chrome: ChromeStage, now: u64) -> Option<u64> {
    if !history_looping(chrome) {
        return None;
    }
    let (step, at) = channel.playback.get_untracked();
    let (step, at) = if at == 0 {
        (step, now)
    } else if now >= at.saturating_add(HISTORY_PLAYBACK_STEP_MS) {
        (step.saturating_add(1), now)
    } else {
        return Some(at.saturating_add(HISTORY_PLAYBACK_STEP_MS));
    };
    channel.playback.set((step, at));
    Some(at.saturating_add(HISTORY_PLAYBACK_STEP_MS))
}

/// When the next message is due, without advancing. `now` is the deadline
/// until the clock has started.
pub fn history_playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    let mut next = history_channel_deadline(ChannelSignals::from_stage(ui.preview), ui.chrome, now);
    for ch in active_channels(ui.chrome) {
        next = min_deadline(next, history_channel_deadline(ch.signals(), ui.chrome, now));
    }
    next
}

fn history_channel_deadline(channel: ChannelSignals, chrome: ChromeStage, now: u64) -> Option<u64> {
    if !history_looping(chrome) {
        return None;
    }
    let (_, at) = channel.playback.get_untracked();
    Some(if at == 0 {
        now
    } else {
        at.saturating_add(HISTORY_PLAYBACK_STEP_MS)
    })
}

/// How long the finished sample line stays before it leaves.
const SAMPLE_HOLD_MS: u64 = 1_600;

fn sample_shown_until(view: &DisplayView) -> Option<u64> {
    let seg = view.reveal.segment.as_ref()?;
    let last = u64::from(seg.reveal_ms.last().copied().unwrap_or(0));
    Some(
        seg.origin_ms
            .saturating_add(last)
            .saturating_add(u64::from(view.entrance.ms))
            .saturating_add(SAMPLE_HOLD_MS),
    )
}

fn sample_playing(channel: ChannelSignals, chrome: ChromeStage) -> Option<Arc<DisplayView>> {
    if !history_looping(chrome) || !chrome.shader_preview.get_untracked() {
        return None;
    }
    let view = channel.display.get_untracked();
    view.reveal.segment.is_some().then_some(view)
}

fn phase_end(view: &DisplayView, now: u64) -> u64 {
    if let Some((at_ms, ms)) = view.exit.and_then(|e| e.presentation()) {
        return at_ms.saturating_add(u64::from(ms));
    }
    if view.empty {
        return now;
    }
    sample_shown_until(view).unwrap_or(now)
}

fn revise(channel: ChannelSignals, mut next: DisplayView) {
    next.revision = next.revision.wrapping_add(1);
    channel.display.set(Arc::new(next));
}

/// Play the sample line, then its disappearance, then start again across all
/// mounted preview channels for `ui`. Clearing the line between passes drops
/// the previous text node, so the next typewriter does not keep glyphs that
/// have already appeared. Returns when the next change is due.
pub fn tick_sample_playback(ui: Stage, now: u64) -> Option<u64> {
    let mut next = tick_sample_channel(ChannelSignals::from_stage(ui.preview), ui.chrome, now);
    for ch in active_channels(ui.chrome) {
        next = min_deadline(next, tick_sample_channel(ch.signals(), ui.chrome, now));
    }
    next
}

fn tick_sample_channel(channel: ChannelSignals, chrome: ChromeStage, now: u64) -> Option<u64> {
    let view = sample_playing(channel, chrome)?;
    let end = phase_end(&view, now);
    if !view.empty && now < end {
        return Some(end);
    }
    let mut next = (*view).clone();
    if view.empty {
        next.empty = false;
        next.exit = None;
        next.line = Some(dialogue::fresh_preview_line());
        if let Some(seg) = next.reveal.segment.as_mut() {
            seg.origin_ms = now;
        }
        revise(channel, next);
        return sample_shown_until(&channel.display.get_untracked());
    }
    let exit_ms = channel.text_exit_ms.get_untracked();
    if view.exit.and_then(|e| e.presentation()).is_some() || exit_ms == 0 {
        next.exit = None;
        next.empty = true;
        revise(channel, next);
        return Some(now);
    }
    next.exit = Some(nanatype_core::DisplayExit::Presentation {
        at_ms: now,
        ms: exit_ms,
    });
    revise(channel, next);
    Some(now.saturating_add(u64::from(exit_ms)))
}

/// When any sample line next changes phase, without advancing.
pub fn sample_playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    let mut next = sample_channel_deadline(ChannelSignals::from_stage(ui.preview), ui.chrome, now);
    for ch in active_channels(ui.chrome) {
        next = min_deadline(next, sample_channel_deadline(ch.signals(), ui.chrome, now));
    }
    next
}

fn sample_channel_deadline(channel: ChannelSignals, chrome: ChromeStage, now: u64) -> Option<u64> {
    let view = sample_playing(channel, chrome)?;
    let end = phase_end(&view, now);
    Some(if view.empty || now >= end { now } else { end })
}

/// The earlier of the history step and the sample-line replay.
pub fn playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    min_deadline(
        history_playback_deadline(ui, now),
        sample_playback_deadline(ui, now),
    )
}

/// Messages revealed at `step`. The last phase of a cycle holds the whole
/// log, then the next step starts again with new row keys so entrances replay.
fn playback_rows(
    script: &[Arc<nanatype_core::HistoryRow>],
    step: u64,
) -> Vec<Arc<nanatype_core::HistoryRow>> {
    let n = script.len();
    if n == 0 {
        return Vec::new();
    }
    let cycle = n as u64 + 1;
    let phase = step % cycle;
    let count = if phase + 1 >= cycle {
        n
    } else {
        phase as usize + 1
    };
    let generation = step / cycle;
    script
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, row)| {
            let mut next = (**row).clone();
            next.key = generation * 16 + i as u64;
            Arc::new(next)
        })
        .collect()
}

/// Show the script one message at a time while a preview is on screen via a
/// lazy `Computed`, so rebuilding previews never leaks a `watch_effect`.
/// Reduced motion, and any preview that is not live, keeps the whole log.
fn play_history(
    ui: &mut Stage,
    channel: Arc<PreviewChannel>,
    chrome: ChromeStage,
    script: Arc<Vec<Arc<nanatype_core::HistoryRow>>>,
) {
    let live_preview = chrome.live_preview;
    let reduced_motion = chrome.reduced_motion;
    let rows = computed(move || {
        let (step, _) = channel.playback.get();
        if live_preview.get() && !reduced_motion.get() {
            Arc::new(playback_rows(&script, step))
        } else {
            script.clone()
        }
    });
    ui.history.rows = rows;
    ui.history.index = computed(move || {
        Arc::new(rows.with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()))
    });
}

#[cfg(test)]
thread_local! {
    static SAMPLE_BOTH_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct SamplePair {
    display: AnyView,
    history: AnyView,
    display_size: [f32; 2],
    history_size: [f32; 2],
    channel: Arc<PreviewChannel>,
}

/// Display and history from one prepared skin, on one private stage and
/// dedicated [`PreviewChannel`].
fn sample_both(
    chrome: ChromeStage,
    settings: &nanatype_settings::Settings,
    base: &PreparedSkin,
    id: &str,
    draft: &Draft,
    urls: Arc<HashMap<String, String>>,
) -> Option<SamplePair> {
    #[cfg(test)]
    SAMPLE_BOTH_BUILDS.with(|c| c.set(c.get() + 1));
    let mut ready = sample_stage(chrome, settings, base, id, draft, urls)?;
    play_history(
        &mut ready.preview,
        Arc::clone(&ready.channel),
        chrome,
        Arc::new(designed_history(chrome)),
    );
    let display = display_scene_view(&ready, chrome, &draft.sample);
    let history = history_scene_view(&ready);
    Some(SamplePair {
        display,
        history,
        display_size: ready.display,
        history_size: ready.history,
        channel: ready.channel,
    })
}

/// Maximum logical height of a fitted preview sample.
const MAX_PREVIEW_H: f32 = 240.0;

/// How far a `w` × `h` sample shrinks to fit `available` px: tall previews
/// as well as wide ones, without altering their layout.
fn fit(available: f32, [w, h]: [f32; 2]) -> f32 {
    ((available - 2.0 * inset::PANEL).max(1.0) / w)
        .min(MAX_PREVIEW_H / h)
        .min(1.0)
}

/// The dialogue's share of a pair's row; the history takes the rest.
const PAIR_DISPLAY: f32 = 0.6;

/// The widths the dialogue and the history sample get side by side, each with
/// the board's inset [`fit`] takes off: they share the one between them.
fn pair_widths(available: f32) -> [f32; 2] {
    let room = (available - 3.0 * inset::PANEL).max(1.0);
    [PAIR_DISPLAY, 1.0 - PAIR_DISPLAY].map(|share| room * share + 2.0 * inset::PANEL)
}

/// The dialogue's sample beside the history's, the song's under it, all on
/// one checkerboard: boards of their own would end at different heights.
fn pair_row(dark: bool, display: AnyView, song: Option<AnyView>, history: AnyView) -> AnyView {
    let side = |share: f32| {
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Start)
            .grow(share)
            .shrink(1.0)
            .with_layout(|l| {
                l.flex_basis = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
            })
    };
    widget(checkerboard(dark).width(LengthSpec::Fill))
        .children(
            widget(
                Stack::row(0.0)
                    .gap_step(inset::step::PANEL)
                    .align(AlignSpec::Start)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(side(PAIR_DISPLAY)).children((display, song)),
                widget(side(1.0 - PAIR_DISPLAY)).children(history),
            )),
        )
        .into_any()
}

fn size_caption([w, h]: [f32; 2], scale: f32) -> String {
    format!("{} × {} px · {:.0}%", w.round(), h.round(), scale * 100.0)
}

/// Resolution and scale. It sits in the flow above its render, so the sample
/// can move down instead of being covered.
fn metrics_badge(
    key: &'static str,
    caption: impl Fn() -> String + Send + Sync + 'static,
) -> AnyView {
    let mut style = super::kit::Type::Micro.style();
    let layout = Arc::make_mut(&mut style.layout);
    layout.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    super::tnum(layout);
    widget(
        Stack::row(0.0)
            .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
            .radius(RadiusTier::Sm)
            .painter(RaisedSurfacePainter(RadiusTier::Sm))
            .with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .key(key)
    .children(
        widget(Text::new("").style(style)).bind(move |t: &mut Text| {
            let val = caption();
            if t.value != val {
                t.value = val;
            }
        }),
    )
    .into_any()
}

/// The checkerboard samples stand on.
fn checkerboard(dark: bool) -> Stack {
    Stack::column(0.0)
        .gap_step(gap::step::CONTROL)
        .padding_step(inset::step::PANEL, inset::step::PANEL)
        .align(AlignSpec::Start)
        .radius(RadiusTier::Md)
        .with_layout(move |l| {
            l.paint.background_layers = vec![BackgroundImage::url(super::kit::checker_url(dark))];
        })
}

/// One render with its resolution and scale above it.
fn labeled(
    metrics_key: &'static str,
    caption: impl Fn() -> String + Send + Sync + 'static,
    stage: impl IntoView,
) -> AnyView {
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Start),
    )
    .children((metrics_badge(metrics_key, caption), stage))
    .into_any()
}

/// [`labeled`] on a checkerboard of its own.
fn labeled_preview(
    dark: bool,
    metrics_key: &'static str,
    caption: impl Fn() -> String + Send + Sync + 'static,
    stage: impl IntoView,
) -> AnyView {
    widget(checkerboard(dark).grow(1.0))
        .children(labeled(metrics_key, caption, stage))
        .into_any()
}

/// A render at `scale`, with its resolution and scale at the top-left.
fn scaled_stage(
    box_key: &'static str,
    canvas_key: &'static str,
    content_key: &'static str,
    view: AnyView,
    size: [f32; 2],
    scale: impl Fn() -> f32 + Copy + Send + Sync + 'static,
    channel: Arc<PreviewChannel>,
) -> AnyView {
    let [w, h] = size;
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(w))
            .height(LengthSpec::Px(h))
            .with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .bind(move |s: &mut Stack| {
        let _keep = &channel;
        let sc = scale();
        crate::ui::restyle(s, |l| {
            l.width = Some(LengthSpec::Px(w * sc));
            l.height = Some(LengthSpec::Px(h * sc));
        });
    })
    .key(box_key)
    .children((widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(w))
            .height(LengthSpec::Px(h))
            .with_layout(move |l| {
                l.position = PositionSpec::Absolute;
                l.offset_left = Some(LengthSpec::Px(0.0));
                l.offset_top = Some(LengthSpec::Px(0.0));
                l.pointer_events = Some(PointerEventsSpec::None);
                l.transforms.origin = Some(TransformOrigin {
                    x: LengthSpec::Px(0.0),
                    y: LengthSpec::Px(0.0),
                });
            }),
    )
    .bind(move |s: &mut Stack| {
        let sc = scale();
        crate::ui::restyle(s, |l| {
            l.transforms.transform = Some(super::surface::affine(0.0, 0.0, 0.0, sc));
        });
    })
    .key(canvas_key)
    .children(
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Px(w))
                .height(LengthSpec::Px(h))
                .with_layout(|l| {
                    l.overflow_x = OverflowSpec::Hidden;
                    l.overflow_y = OverflowSpec::Hidden;
                }),
        )
        .key(content_key)
        .children(view),
    ),))
    .into_any()
}

/// The effect switches a sample draws by.
fn effects_key(s: &nanatype_settings::Settings) -> (bool, bool, u32) {
    (s.skin.advanced_effects, s.skin.motion, s.skin.frame_rate)
}

/// The size `overlay` takes in `skin`: its saved size, else the skin's.
fn pane_size(
    chrome: ChromeStage,
    skin: &PreparedSkin,
    overlay: &crate::windows::OverlayId,
) -> [f32; 2] {
    let (w, h) = chrome
        .settings
        .with_untracked(|s| crate::canvas::size_of(overlay, skin, s));
    [w, h]
}

/// Display, now-playing card and history from one prepared skin. The history stands
/// beside the other two, so the controls under them stay in view.
pub fn stage_pair(
    ui: Stage,
    assets: Arc<StageAssets>,
    urls: Arc<HashMap<String, String>>,
    width: Signal<f32>,
) -> AnyView {
    let (preview, chrome, host) = (ui.preview, ui.chrome, ui.scene);
    let sample_id = assets.base.meta.id.clone();
    dynamic(
        move || {
            let s = staged_in(preview, chrome);
            (
                draft_in(preview, chrome, &sample_id),
                chrome.chrome_dark.get(),
                chrome.shader_preview.get(),
                effects_key(&s),
                (
                    s.overlays.display.template.clone(),
                    s.overlays.display.force_universal_template,
                    s.overlays.history.force_universal_template,
                    s.overlays.display.size,
                    s.overlays.history.size,
                ),
                (
                    song_scene(&s),
                    host.external_templates.with(|e| Arc::as_ptr(e) as usize),
                ),
            )
        },
        move |(draft, dark, _, _, _, _)| {
            assets.pick_families(&draft.fonts());
            let Some(SamplePair {
                display,
                history: history_view,
                display_size,
                history_size,
                channel,
            }) = sample_both(
                chrome,
                &untrack(|| staged_in(preview, chrome)),
                &assets.base,
                &assets.base.meta.id,
                draft,
                urls.clone(),
            )
            else {
                return hint(chrome.now_t("skin-edit-invalid"));
            };
            let display_scale = move || fit(pair_widths(width.get())[0], display_size);
            let history_scale = move || fit(pair_widths(width.get())[1], history_size);
            let (settings, song) = with_song_scene(&untrack(|| staged_in(preview, chrome)));
            let song = sample_stage(
                chrome,
                &settings,
                &assets.base,
                &assets.base.meta.id,
                draft,
                urls.clone(),
            )
            // A skin that cannot draw it leaves it to another skin on stream too.
            .filter(|ready| {
                crate::canvas::resolve_overlay_template(
                    nanatype_template::TEMPLATE_NOW_PLAYING,
                    &ready.skin,
                    None,
                    false,
                )
                .is_some_and(|t| super::scene::check_skin_template(&ready.skin, t.spec).compatible)
            })
            .and_then(|mut ready| {
                let (view, size) = component_scene_view(&mut ready, host, chrome, draft, &song)?;
                let scale = move || fit(pair_widths(width.get())[0], size);
                Some(labeled(
                    "skin-preview-song-metrics",
                    move || size_caption(size, scale()),
                    scaled_stage(
                        "skin-preview-song-box",
                        "skin-preview-song-canvas",
                        "skin-preview-song",
                        view,
                        size,
                        scale,
                        ready.channel,
                    ),
                ))
            });
            pair_row(
                *dark,
                labeled(
                    "skin-preview-display-metrics",
                    move || size_caption(display_size, display_scale()),
                    scaled_stage(
                        "skin-preview-display-box",
                        "skin-preview-canvas",
                        "skin-preview-display",
                        display,
                        display_size,
                        display_scale,
                        Arc::clone(&channel),
                    ),
                ),
                song,
                labeled(
                    "skin-preview-history-metrics",
                    move || size_caption(history_size, history_scale()),
                    scaled_stage(
                        "skin-preview-history-box",
                        "skin-preview-history-canvas",
                        "skin-preview-history",
                        history_view,
                        history_size,
                        history_scale,
                        channel,
                    ),
                ),
            )
        },
    )
    .into_any()
}

/// [`stage_pair`] at the size both windows will take, before the skin is prepared.
pub fn stage_pair_placeholder(ui: Stage, skin: &PreparedSkin, width: Signal<f32>) -> AnyView {
    let chrome = ui.chrome;
    let display = pane_size(chrome, skin, &crate::windows::OverlayId::Display);
    let history = pane_size(chrome, skin, &crate::windows::OverlayId::History);
    let song: [f32; 2] = {
        let (settings, id) = with_song_scene(&untrack(|| staged_in(ui.preview, chrome)));
        crate::canvas::size_of(&id, skin, &settings).into()
    };
    dynamic(
        move || (width.get(), chrome.chrome_dark.get()),
        move |(available, dark)| {
            let [display_w, history_w] = pair_widths(*available);
            let display_scale = fit(display_w, display);
            let history_scale = fit(history_w, history);
            let song_scale = fit(display_w, song);
            let loading = widget(
                Stack::column(0.0)
                    .width(LengthSpec::Px(display[0] * display_scale))
                    .height(LengthSpec::Px(display[1] * display_scale))
                    .align(AlignSpec::Center)
                    .justify(nana_ui_core::JustifySpec::Center),
            )
            .key("skin-preview-loading")
            .children(hint(chrome.now_t("skin-preview-loading")));
            let history_box = widget(
                Stack::column(0.0)
                    .width(LengthSpec::Px(history[0] * history_scale))
                    .height(LengthSpec::Px(history[1] * history_scale))
                    .with_layout(|l| l.position = PositionSpec::Relative),
            )
            .key("skin-preview-history-box");
            pair_row(
                *dark,
                labeled(
                    "skin-preview-display-metrics",
                    move || size_caption(display, display_scale),
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Px(display[0] * display_scale))
                            .height(LengthSpec::Px(display[1] * display_scale))
                            .with_layout(|l| l.position = PositionSpec::Relative),
                    )
                    .key("skin-preview-display-box")
                    .children(loading),
                ),
                Some(labeled(
                    "skin-preview-song-metrics",
                    move || size_caption(song, song_scale),
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Px(song[0] * song_scale))
                            .height(LengthSpec::Px(song[1] * song_scale)),
                    )
                    .key("skin-preview-song-box"),
                )),
                labeled(
                    "skin-preview-history-metrics",
                    move || size_caption(history, history_scale),
                    history_box,
                ),
            )
        },
    )
    .into_any()
}

/// The sample song's cover: a low sun over a dusk sea, as a data URL.
static SAMPLE_COVER: LazyLock<String> = LazyLock::new(|| {
    const SIDE: u32 = 192;
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        std::array::from_fn::<f32, 3, _>(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let img = image::RgbImage::from_fn(SIDE, SIDE, |x, y| {
        let (u, v) = (x as f32 / SIDE as f32, y as f32 / SIDE as f32);
        let sun = [255.0, 226.0, 170.0];
        let color = if v < 0.64 {
            let sky = mix([72.0, 62.0, 140.0], [244.0, 138.0, 132.0], v / 0.64);
            let edge = ((u - 0.5).hypot(v - 0.5) - 0.2) * SIDE as f32;
            mix(sun, sky, edge)
        } else {
            let sea = mix([146.0, 84.0, 140.0], [38.0, 40.0, 92.0], (v - 0.64) / 0.36);
            // The sun's reflection, in bars that narrow towards the viewer.
            let bar = ((v - 0.64) * 28.0).fract() < 0.45;
            let lit = bar && (u - 0.5).abs() < 0.2 - (v - 0.64) * 0.4;
            if lit { mix(sea, sun, 0.65) } else { sea }
        };
        image::Rgb(color.map(|c| c as u8))
    });
    let mut png = Vec::new();
    let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    format!("data:image/png;base64,{}", crate::assets::base64(&png))
});

/// The now-playing scene the whole skin's sample shows: the user's own while
/// it follows the main skin, else one as it would be added.
fn song_scene(settings: &nanatype_settings::Settings) -> nanatype_settings::SceneOverlayConfig {
    let song = Some(nanatype_template::TEMPLATE_NOW_PLAYING);
    settings
        .overlays
        .custom
        .iter()
        .find(|c| c.overlay.skin.is_none() && c.overlay.template.as_deref() == song)
        .cloned()
        .unwrap_or_else(|| nanatype_settings::SceneOverlayConfig {
            id: "preview-song".into(),
            overlay: nanatype_settings::OverlaySettings {
                template: song.map(Into::into),
                ..Default::default()
            },
            ..Default::default()
        })
}

/// `settings` with [`song_scene`] in them, and its id.
fn with_song_scene(
    settings: &nanatype_settings::Settings,
) -> (nanatype_settings::Settings, crate::windows::OverlayId) {
    let mut settings = settings.clone();
    let scene = song_scene(&settings);
    let id = crate::windows::OverlayId::Custom(scene.id.clone().into());
    settings.overlays.custom = vec![scene];
    (settings, id)
}

/// A song and its lyrics for the samples of templates that show them.
fn sample_media(
    chrome: ChromeStage,
) -> (
    super::scene::MediaSceneState,
    super::scene::LyricsSceneState,
) {
    let line = |key: &str| chrome.now_t(key);
    let media = super::scene::MediaSceneState {
        has_track: true,
        title: line("skin-preview-song-title"),
        artist: line("skin-preview-song-artist"),
        album: line("skin-preview-song-album"),
        status: nanatype_lyrics::PlaybackState::Playing,
        playing: true,
        position_ms: 84_000,
        duration_ms: 200_000,
        progress: 0.42,
        has_cover: true,
        cover_url: Some(SAMPLE_COVER.clone()),
        ..Default::default()
    };
    let lines = [
        "skin-preview-lyric-past",
        "skin-preview-lyric-current",
        "skin-preview-lyric-next",
    ];
    let lyrics = super::scene::LyricsSceneState {
        has_lyrics: true,
        has_synced: true,
        has_secondary: false,
        is_interlude: false,
        current: line(lines[1]),
        secondary: String::new(),
        next: line(lines[2]),
        lines: Arc::new(
            lines
                .iter()
                .enumerate()
                .map(|(index, key)| super::scene::LyricLineItem {
                    text: line(key),
                    secondary: String::new(),
                    active: index == 1,
                    past: index == 0,
                    index,
                })
                .collect(),
        ),
    };
    (media, lyrics)
}

/// One component drawn from `ready`: its template, its own text in this
/// skin, sample messages, a sample line and a sample song. `None` when its
/// template is not there.
fn component_scene_view(
    ready: &mut SampleStage,
    host: super::SceneStage,
    chrome: ChromeStage,
    draft: &Draft,
    overlay: &crate::windows::OverlayId,
) -> Option<(AnyView, [f32; 2])> {
    use crate::windows::OverlayId;
    play_history(
        &mut ready.preview,
        Arc::clone(&ready.channel),
        chrome,
        Arc::new(designed_history(chrome)),
    );
    match overlay {
        OverlayId::Display => {
            return Some((
                display_scene_view(ready, chrome, &draft.sample),
                ready.display,
            ));
        }
        OverlayId::History => return Some((history_scene_view(ready), ready.history)),
        _ => {}
    }
    if let Ok(profile) = draft.profile(&ready.skin)
        && let Some(own) =
            crate::skin_theme::with_surface(&ready.skin, profile.surface(&overlay.surface_key()))
    {
        ready.skin = Arc::new(own);
    }
    ready.preview.scene.external_templates = host.external_templates;
    ready.preview.scene.external_template_owners = host.external_template_owners;
    let (media, lyrics) = sample_media(chrome);
    ready.preview.scene.media_scene.set(Arc::new(media));
    ready.preview.scene.lyrics_scene.set(Arc::new(lyrics));
    if *overlay == OverlayId::Lyrics {
        // The name plate holds the song, where the lyrics show one.
        let song = if chrome.settings.with_untracked(|s| s.lyrics.show_nameplate) {
            format!(
                "♪ {} - {}",
                chrome.now_t("skin-preview-song-title"),
                chrome.now_t("skin-preview-song-artist")
            )
        } else {
            String::new()
        };
        play_sample_line(
            ready,
            chrome,
            song,
            &chrome.now_t("skin-preview-lyric-current"),
        );
    } else {
        let name = chrome.now_t("skins-preview-name");
        play_sample_line(ready, chrome, name, &draft.sample);
    }
    let meta = ready.preview.scene.resolve_overlay_meta_untracked(
        ready.preview.chrome,
        overlay,
        &ready.skin,
    )?;
    let settings = ready.preview.chrome.settings.get_untracked();
    let params = {
        let mut params = (*meta.default_params).clone();
        if let Some(own) = overlay.window_config(&settings) {
            params.extend(own.template_params.clone());
        }
        Arc::new(params)
    };
    let size = host.external_templates.with_untracked(|ext| {
        let (w, h) =
            crate::canvas::size_of_with_templates(overlay, &ready.skin, &settings, Some(ext));
        [w, h]
    });
    let view = super::scene::render_scene(super::scene::SceneInput {
        stage: ready.preview,
        skin: ready.skin.clone(),
        template: meta.spec.clone(),
        params,
        urls: ready.urls.clone(),
        media: ready.preview.scene.media_scene,
        lyrics: ready.preview.scene.lyrics_scene,
        display: ready.channel.display,
        history: ready.preview.history.rows,
        size: signal(size),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: dialogue::Source::Preview,
        script_package: meta.script_package.clone(),
        force_universal: overlay
            .window_config(&settings)
            .is_some_and(|w| w.force_universal_template),
    });
    Some((view, size))
}

/// One component of one prepared skin on its checkerboard, fitted to the
/// column: what the component pages show above their fields.
pub fn stage_component(
    ui: Stage,
    assets: Arc<StageAssets>,
    urls: Arc<HashMap<String, String>>,
    width: Signal<f32>,
    overlay: crate::windows::OverlayId,
) -> AnyView {
    let (preview, chrome, host) = (ui.preview, ui.chrome, ui.scene);
    let sample_id = assets.base.meta.id.clone();
    let key_overlay = overlay.clone();
    dynamic(
        move || {
            let s = staged_in(preview, chrome);
            (
                draft_in(preview, chrome, &sample_id),
                chrome.chrome_dark.get(),
                chrome.shader_preview.get(),
                effects_key(&s),
                key_overlay.overlay_settings(&s).map(|o| {
                    (
                        o.template.clone(),
                        o.window.template_params.clone(),
                        o.window.size,
                        o.window.force_universal_template,
                    )
                }),
                host.external_templates.with(|e| Arc::as_ptr(e) as usize),
            )
        },
        move |(draft, dark, _, _, _, _)| {
            assets.pick_families(&draft.fonts());
            let Some(mut ready) = sample_stage(
                chrome,
                &untrack(|| staged_in(preview, chrome)),
                &assets.base,
                &assets.base.meta.id,
                draft,
                urls.clone(),
            ) else {
                return hint(chrome.now_t("skin-edit-invalid"));
            };
            let Some((view, size)) =
                component_scene_view(&mut ready, host, chrome, draft, &overlay)
            else {
                return hint(chrome.now_t("components-preview-unavailable"));
            };
            let scale = move || fit(width.get(), size);
            labeled_preview(
                *dark,
                "component-preview-metrics",
                move || size_caption(size, scale()),
                scaled_stage(
                    "component-preview-box",
                    "component-preview-canvas",
                    "component-preview",
                    view,
                    size,
                    scale,
                    ready.channel,
                ),
            )
        },
    )
    .into_any()
}

/// [`stage_component`] at the size the component takes, before the skin is
/// prepared.
pub fn stage_component_placeholder(
    ui: Stage,
    skin: &PreparedSkin,
    width: Signal<f32>,
    overlay: &crate::windows::OverlayId,
) -> AnyView {
    let chrome = ui.chrome;
    let size = pane_size(chrome, skin, overlay);
    dynamic(
        move || (width.get(), chrome.chrome_dark.get()),
        move |(available, dark)| {
            let scale = fit(*available, size);
            labeled_preview(
                *dark,
                "component-preview-metrics",
                move || size_caption(size, scale),
                widget(
                    Stack::column(0.0)
                        .width(LengthSpec::Px(size[0] * scale))
                        .height(LengthSpec::Px(size[1] * scale))
                        .align(AlignSpec::Center)
                        .justify(nana_ui_core::JustifySpec::Center),
                )
                .key("component-preview-box")
                .children(hint(chrome.now_t("skin-preview-loading"))),
            )
        },
    )
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(id: &str) -> PreparedSkin {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        (*registry.load(id).unwrap().skin).clone()
    }

    #[test]
    fn sample_stage_follows_the_host_layout_epoch() {
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(PreparedSkin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let ready = sample_stage(
            ui.chrome,
            &ui.chrome.settings.get_untracked(),
            &PreparedSkin::default(),
            "nanatype.love_letter",
            &Draft::default(),
            Default::default(),
        )
        .unwrap();
        ui.chrome.layout_epoch.update(|e| *e += 1);
        assert_eq!(ready.preview.chrome.layout_epoch.get_untracked(), 1);
    }

    #[test]
    fn preview_channels_isolate_concurrent_previews_and_tick_independently() {
        let mut ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(PreparedSkin::default()),
            crate::i18n::Locale::ZhCn,
        );
        ui.chrome.live_preview = computed(|| true);
        ui.chrome.shader_preview.set(true);

        let a = sample_stage(
            ui.chrome,
            &ui.chrome.settings.get_untracked(),
            &PreparedSkin::default(),
            "nanatype.vanilla",
            &Draft::default(),
            Default::default(),
        )
        .unwrap();
        let b = sample_stage(
            ui.chrome,
            &ui.chrome.settings.get_untracked(),
            &PreparedSkin::default(),
            "nanatype.vanilla",
            &Draft::default(),
            Default::default(),
        )
        .unwrap();

        assert_ne!(a.channel.display, b.channel.display);
        assert_ne!(a.channel.display, ui.preview.display);
        assert_ne!(a.channel.playback, b.channel.playback);

        a.channel.name.set("Speaker A".into());
        b.channel.name.set("Speaker B".into());
        assert_eq!(a.channel.name.get_untracked(), "Speaker A");
        assert_eq!(b.channel.name.get_untracked(), "Speaker B");

        assert_eq!(tick_history_playback(ui, 1_000), Some(3_000));
        assert_eq!(a.channel.playback.get_untracked(), (0, 1_000));
        assert_eq!(b.channel.playback.get_untracked(), (0, 1_000));
        assert_eq!(tick_history_playback(ui, 3_000), Some(5_000));
        assert_eq!(a.channel.playback.get_untracked(), (1, 3_000));
        assert_eq!(b.channel.playback.get_untracked(), (1, 3_000));

        drop(a);
        assert_eq!(active_channels(ui.chrome).len(), 1);
        drop(b);
        assert!(active_channels(ui.chrome).is_empty());
    }

    #[test]
    fn history_sample_reveals_one_message_at_a_time_and_then_repeats() {
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(PreparedSkin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let script = designed_history(ui.chrome);
        let n = script.len() as u64;
        assert!(n > 4, "the sample covers more than a few lines");
        assert!(script.iter().any(|r| r.item.kind == SourceKind::Typewriter));
        assert!(script.iter().any(|r| r.item.kind == SourceKind::Chat));
        assert!(script.iter().any(|r| r.item.kind == SourceKind::Event));
        assert!(script.iter().any(|r| r.item.reply.is_some()));
        assert_eq!(playback_rows(&script, 0).len(), 1);
        assert_eq!(playback_rows(&script, 1).len(), 2);
        assert_eq!(playback_rows(&script, n - 1).len(), n as usize);
        assert_eq!(playback_rows(&script, n).len(), n as usize);
        let again = playback_rows(&script, n + 1);
        assert_eq!(again.len(), 1);
        assert_ne!(again[0].key, playback_rows(&script, 0)[0].key);
    }

    #[test]
    fn sample_line_replays_after_it_finishes_and_stays_still_without_effects() {
        let mut ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(PreparedSkin::default()),
            crate::i18n::Locale::ZhCn,
        );
        ui.chrome.live_preview = computed(|| true);
        ui.chrome.shader_preview.set(true);
        let origin = 1_000u64;
        let mut view = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        view.empty = false;
        view.reveal = Reveal {
            visible_from: 0,
            shown: 0,
            hidden_from: 3,
            segment: Some(nanatype_core::SegmentReveal {
                origin_ms: origin,
                start: 0,
                reveal_ms: Arc::from([0u32, 65, 130]),
            }),
            unit_times: None,
        };
        ui.preview.display.set(Arc::new(view));
        let end = origin + 130 + SAMPLE_HOLD_MS;
        assert_eq!(tick_sample_playback(ui, end - 1), Some(end));
        assert_eq!(
            ui.preview
                .display
                .get_untracked()
                .reveal
                .segment
                .as_ref()
                .unwrap()
                .origin_ms,
            origin
        );
        // No disappearance on this skin: the line still clears before the
        // next pass, so the previous glyphs are not the ones that type again.
        assert_eq!(tick_sample_playback(ui, end), Some(end));
        assert!(ui.preview.display.get_untracked().empty);
        assert_eq!(
            tick_sample_playback(ui, end),
            Some(end + 130 + SAMPLE_HOLD_MS)
        );
        let next = ui.preview.display.get_untracked();
        assert!(!next.empty);
        assert!(next.exit.is_none());
        assert_eq!(next.reveal.segment.as_ref().unwrap().origin_ms, end);
        assert!(next.line.is_some());

        ui.preview.text_exit_ms.set(700);
        let mut again = (*ui.preview.display.get_untracked()).clone();
        again.exit = None;
        again.empty = false;
        again.reveal.segment.as_mut().unwrap().origin_ms = origin;
        ui.preview.display.set(Arc::new(again));
        assert_eq!(tick_sample_playback(ui, end), Some(end + 700));
        let leaving = ui.preview.display.get_untracked();
        assert!(!leaving.empty);
        assert_eq!(
            leaving.exit,
            Some(nanatype_core::DisplayExit::Presentation {
                at_ms: end,
                ms: 700
            })
        );
        assert_eq!(leaving.reveal.segment.as_ref().unwrap().origin_ms, origin);
        assert_eq!(tick_sample_playback(ui, end + 700), Some(end + 700));
        assert!(ui.preview.display.get_untracked().empty);
        assert!(ui.preview.display.get_untracked().exit.is_none());

        ui.chrome.shader_preview.set(false);
        assert!(tick_sample_playback(ui, end + 10_000).is_none());
    }

    #[test]
    fn stage_pair_width_resize_updates_scale_without_rebuilding_stage() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument, StableNodeId};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let halo = skin("nanatype.halo");
        let display_size = default_size(&halo, false);
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(halo.clone()),
            crate::i18n::Locale::ZhCn,
        );
        let assets = Arc::new(StageAssets::prepare(halo, |_| None, "zh-CN"));
        let width = signal(520.0_f32);

        SAMPLE_BOTH_BUILDS.with(|c| c.set(0));
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                stage_pair(ui, assets.clone(), Default::default(), width)
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 600, 900).unwrap();
        session.flush().unwrap();

        assert_eq!(SAMPLE_BOTH_BUILDS.with(|c| c.get()), 1);

        let find_id = |session: &RuntimeAgentSession, suffix: &str| -> StableNodeId {
            let raw = session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(suffix)))
                .unwrap_or_else(|| panic!("missing node ending with `{suffix}`"))
                .id;
            StableNodeId::new(raw).unwrap()
        };

        let display_box = find_id(&session, "skin-preview-display-box");
        let display_canvas = find_id(&session, "skin-preview-canvas");
        let display_content = find_id(&session, "skin-preview-display");
        let history_box = find_id(&session, "skin-preview-history-box");
        let display_child = session
            .document()
            .context()
            .world()
            .node(display_content)
            .and_then(|n| n.children.first().copied())
            .expect("display stage child mounted");

        // Trigger multiple 1px and large width changes; Stage must NOT rebuild or remount children.
        for next_w in [519.0_f32, 420.0, 320.0, 321.0] {
            width.set(next_w);
            session.flush().unwrap();

            assert_eq!(
                SAMPLE_BOTH_BUILDS.with(|c| c.get()),
                1,
                "width resize to {next_w} must not rebuild Stage via sample_both"
            );
            assert_eq!(find_id(&session, "skin-preview-display-box"), display_box);
            assert_eq!(find_id(&session, "skin-preview-canvas"), display_canvas);
            assert_eq!(find_id(&session, "skin-preview-display"), display_content);
            assert_eq!(find_id(&session, "skin-preview-history-box"), history_box);

            let world = session.document().context().world();
            let current_child = world
                .node(display_content)
                .and_then(|n| n.children.first().copied());
            assert_eq!(
                current_child,
                Some(display_child),
                "display content children must not remount on width={next_w}"
            );

            let expected_scale = fit(pair_widths(next_w)[0], display_size);
            let box_layout = world.layout_box(display_box).unwrap();
            assert!(
                (box_layout.width - display_size[0] * expected_scale).abs() < 1.0,
                "expected scaled width {} at {next_w}, got {}",
                display_size[0] * expected_scale,
                box_layout.width
            );
            let canvas_transform = world
                .node_style(display_canvas)
                .unwrap()
                .layout
                .transforms
                .transform;
            assert_eq!(
                canvas_transform,
                Some(crate::ui::surface::affine(0.0, 0.0, 0.0, expected_scale))
            );
        }

        // Changing a structural setting (chrome_dark) must still trigger a rebuild.
        ui.chrome
            .chrome_dark
            .set(!ui.chrome.chrome_dark.get_untracked());
        session.flush().unwrap();
        assert_eq!(SAMPLE_BOTH_BUILDS.with(|c| c.get()), 2);
    }
}
