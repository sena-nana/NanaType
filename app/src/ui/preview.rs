//! Isolated, scaled samples of a skin through the real dialogue, history and
//! input renderers. Samples use private signals: no live draft, history or
//! source is written.
use nanatype_template::ParamSet;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nana_ui::runtime::view::{
    AnyView, IntoView, RaisedSurfacePainter, Signal, computed, dynamic, signal, widget,
};
use nana_ui::runtime::{Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec,
    RadiusTier, TransformOrigin,
};
use nanatype_model::{
    ChatRef, ChatUser, EventInfo, EventKind, HistoryItem, Rgba8, SourceId, SourceKind,
};
use nanatype_settings::{Settings, SkinPersonalization, SurfacePersonalization};
use nanatype_skin::Skin;

use super::kit::{gap, hint, inset};
use super::{
    ChromeStage, EditShared, PreviewStage, SkinRow, Stage, Ui, dialogue, materials,
    retire_skin_urls, shader_effects,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pane {
    pub font: String,
    pub size: String,
    pub line_height: String,
    pub color: String,
    pub width: String,
    pub height: String,
    pub text: String,
}

impl Pane {
    fn from_saved(p: &SurfacePersonalization, size: Option<[f32; 2]>, text: String) -> Self {
        Self {
            font: p.font_family.clone().unwrap_or_default(),
            size: p.text_size.map(|v| v.to_string()).unwrap_or_default(),
            line_height: p.line_height.map(|v| v.to_string()).unwrap_or_default(),
            color: p.text_color.map(|v| v.to_hex()).unwrap_or_default(),
            width: size.map(|v| v[0].to_string()).unwrap_or_default(),
            height: size.map(|v| v[1].to_string()).unwrap_or_default(),
            text,
        }
    }

    pub(crate) fn parse_size(&self, default_size: [f32; 2]) -> Result<Option<[f32; 2]>, ()> {
        let number = |s: &str| -> Result<Option<f32>, ()> {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                s.trim().parse().map(Some).map_err(|_| ())
            }
        };
        let width = number(&self.width)?;
        let height = number(&self.height)?;
        if width.is_none() && height.is_none() {
            return Ok(None);
        }
        let size = [
            width.unwrap_or(default_size[0]),
            height.unwrap_or(default_size[1]),
        ];
        if (160.0..=8192.0).contains(&size[0]) && (96.0..=8192.0).contains(&size[1]) {
            Ok(Some(size))
        } else {
            Err(())
        }
    }

    fn parse(&self, default_size: [f32; 2]) -> Result<SurfacePersonalization, ()> {
        let number = |s: &str| -> Result<Option<f32>, ()> {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                s.trim().parse().map(Some).map_err(|_| ())
            }
        };
        self.parse_size(default_size)?;
        let p = SurfacePersonalization {
            font_family: (!self.font.trim().is_empty()).then(|| self.font.trim().to_owned()),
            text_size: number(&self.size)?,
            line_height: number(&self.line_height)?,
            text_color: if self.color.trim().is_empty() {
                None
            } else {
                Some(self.color.trim().parse::<Rgba8>().map_err(|_| ())?)
            },
        };
        p.valid().then_some(p).ok_or(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub display: Pane,
    pub history: Pane,
    pub params: ParamDraft,
    /// The name plate and ornament settings, as the profile keeps them.
    pub name_visible: Option<bool>,
    pub name_scale: Option<f32>,
    pub decor_scale: Option<f32>,
}

/// Unsaved param values. `values` holds the last valid value of each param
/// the user touched; `raw` the text of fields that do not parse yet, which
/// the page shows with an error while the sample keeps the valid value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamDraft {
    pub values: std::collections::BTreeMap<String, nanatype_model::ParamValue>,
    pub raw: std::collections::BTreeMap<String, String>,
}

impl ParamDraft {
    /// The value `id` currently shows: the draft's, else the default.
    pub fn current(&self, set: ParamSet<'_>, id: &str) -> Option<nanatype_template::Resolved> {
        let spec = set.params.get(id)?;
        self.values
            .get(id)
            .and_then(|v| spec.coerce(v).ok())
            .or_else(|| spec.default_resolved())
    }

    /// Every param's current value.
    pub fn resolved(
        &self,
        set: ParamSet<'_>,
    ) -> std::collections::BTreeMap<String, nanatype_template::Resolved> {
        set.coerce(&self.values, &mut Vec::new())
    }

    pub fn set(&mut self, id: &str, value: nanatype_model::ParamValue) {
        self.raw.remove(id);
        self.values.insert(id.to_owned(), value);
    }

    /// Text typed into `id`'s field: kept as the value when it parses,
    /// otherwise kept aside so the field can show what is wrong.
    pub fn input(
        &mut self,
        set: ParamSet<'_>,
        id: &str,
        text: &str,
    ) -> Result<(), nanatype_template::ParamError> {
        let Some(spec) = set.params.get(id) else {
            return Ok(());
        };
        match spec.parse_input(text) {
            Ok(v) => {
                self.set(id, v);
                Ok(())
            }
            Err(e) => {
                self.raw.insert(id.to_owned(), text.to_owned());
                Err(e)
            }
        }
    }

    /// Apply a preset: its values, and every other param back to default.
    pub fn apply_preset(&mut self, set: ParamSet<'_>, preset: &str) {
        if let Some(values) = set.preset_values(preset) {
            self.raw.clear();
            self.values = values.into_iter().map(|(k, v)| (k, v.to_value())).collect();
        }
    }

    /// The preset whose values the draft shows exactly, if any.
    pub fn matching_preset<'a>(&self, set: ParamSet<'a>) -> Option<&'a str> {
        let current = self.resolved(set);
        set.ordered_presets()
            .into_iter()
            .map(|(id, _)| id)
            .find(|id| set.preset_values(id).as_ref() == Some(&current))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct InvalidProfile;
impl std::fmt::Display for InvalidProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid preview font, dimensions or color")
    }
}
impl std::error::Error for InvalidProfile {}

impl Draft {
    /// The saved personalization of skin `id`, as fields. A skin without one
    /// starts from the windows' own sizes.
    pub fn load(settings: &Settings, id: &str, ui: Stage) -> Self {
        Self::load_with(settings, id, ui.chrome_stage())
    }

    pub(crate) fn load_with(settings: &Settings, id: &str, chrome: ChromeStage) -> Self {
        let p = settings
            .skin
            .personalizations
            .get(id)
            .cloned()
            .unwrap_or_default();
        Self {
            display: Pane::from_saved(
                &p.display,
                settings.overlays.display.size,
                chrome.now_t("skin-edit-sample"),
            ),
            history: Pane::from_saved(
                &p.history,
                settings.overlays.history.size,
                chrome.now_t("skin-edit-history-host"),
            ),
            params: ParamDraft {
                values: p.params,
                raw: Default::default(),
            },
            name_visible: p.name_visible,
            name_scale: p.name_scale,
            decor_scale: p.decor_scale,
        }
    }

    pub fn pane(&self, history: bool) -> &Pane {
        if history {
            &self.history
        } else {
            &self.display
        }
    }
    pub fn pane_mut(&mut self, history: bool) -> &mut Pane {
        if history {
            &mut self.history
        } else {
            &mut self.display
        }
    }

    pub fn profile(&self, base: &Skin) -> Result<SkinPersonalization, InvalidProfile> {
        Ok(SkinPersonalization {
            display: self
                .display
                .parse(default_size(base, false))
                .map_err(|()| InvalidProfile)?,
            history: self
                .history
                .parse(default_size(base, true))
                .map_err(|()| InvalidProfile)?,
            params: {
                let mut values = self.params.values.clone();
                nanatype_skin::retain_valid_params(base, &mut values);
                values
            },
            name_visible: self.name_visible,
            name_scale: self.name_scale,
            decor_scale: self.decor_scale,
        })
    }
}

pub fn default_size(skin: &Skin, history: bool) -> [f32; 2] {
    if history {
        [skin.history.width, skin.history.height]
    } else {
        skin.dialogue
            .region
            .map(|v| v + skin.dialogue.overscan * 2.0)
    }
}

/// The unsaved fields of skin `id`, or its saved ones (see [`Draft::load`]).
pub fn draft(ui: Stage, id: &str) -> Draft {
    draft_in(ui.preview_stage(), ui.chrome_stage(), id)
}

fn draft_in(preview: PreviewStage, chrome: ChromeStage, id: &str) -> Draft {
    preview
        .skin_drafts
        .with(|map| map.get(id).cloned())
        .unwrap_or_else(|| {
            chrome
                .settings
                .with_untracked(|s| Draft::load_with(s, id, chrome))
        })
}

pub fn change(ui: Stage, id: &str, f: impl FnOnce(&mut Draft)) {
    change_in(ui.preview_stage(), ui.chrome_stage(), id, f);
}

fn change_in(preview: PreviewStage, chrome: ChromeStage, id: &str, f: impl FnOnce(&mut Draft)) {
    let mut value = draft_in(preview, chrome, id);
    f(&mut value);
    preview.skin_drafts.update(|map| {
        map.insert(id.to_owned(), value);
    });
}

/// Whether the skin previews on screen have effects that move, so the window
/// showing them needs frames.
pub fn animating(ui: Stage, now: u64) -> bool {
    super::shader_effects::preview_animating(ui)
        || super::text_light::preview_animating(ui, now)
        || super::text_scramble::preview_animating(ui, now)
}

/// One prepared skin and the private stage both windows draw from.
struct SampleStage {
    preview: Stage,
    skin: Arc<Skin>,
    urls: Arc<HashMap<String, String>>,
    display: [f32; 2],
    history: [f32; 2],
}

fn display_view(ready: &SampleStage, chrome: ChromeStage, text: &str) -> AnyView {
    let ctx = dialogue::BoxCtx {
        skin: ready.skin.clone(),
        urls: ready.urls.clone(),
        source: dialogue::Source::Preview,
        preview_name: chrome.now_t("skins-preview-name"),
    };
    dialogue::preview_box(ready.preview, ctx, &nanatype_markup::parse(text).doc)
}

fn history_scene_view(ready: &SampleStage) -> AnyView {
    let template =
        nanatype_skin::resolve_template(nanatype_template::TEMPLATE_HISTORY, &ready.skin, None)
            .map(|resolved| Arc::new(resolved.spec.clone()))
            .expect("the history template is built in");
    super::scene::render_scene(super::scene::SceneInput {
        stage: ready.preview,
        skin: ready.skin.clone(),
        template,
        params: Arc::default(),
        urls: ready.urls.clone(),
        media: ready.preview.media_scene,
        lyrics: ready.preview.lyrics_scene,
        display: ready.preview.display,
        history: ready.preview.history,
        size: signal(ready.history),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: dialogue::Source::Preview,
        script_package: None,
        force_universal: false,
    })
}

#[cfg(test)]
pub fn sample_history(
    ui: Stage,
    base: &Skin,
    id: &str,
    draft: &Draft,
) -> Option<(AnyView, [f32; 2])> {
    let (preview_stage, chrome) = (ui.preview_stage(), ui.chrome_stage());
    let mut ready = sample_stage(preview_stage, chrome, base, id, draft, Arc::default())?;
    let mut rows = designed_history(chrome);
    if let Some(row) = rows.first_mut() {
        let doc = nanatype_markup::parse(&draft.history.text).doc;
        Arc::make_mut(row).item.doc = doc;
    }
    play_history(&mut ready.preview, preview_stage, chrome, Arc::new(rows));
    Some((history_scene_view(&ready), ready.history))
}

/// Personalise and prepare `base` once. Display and history share this skin.
fn sample_stage(
    preview_stage: PreviewStage,
    chrome: ChromeStage,
    base: &Skin,
    id: &str,
    draft: &Draft,
    urls: Arc<HashMap<String, String>>,
) -> Option<SampleStage> {
    let profile = draft.profile(base).ok()?;
    let mut settings = (*chrome.settings.get_untracked()).clone();
    settings.overlays.display.size = draft.display.parse_size(default_size(base, false)).ok()?;
    settings.overlays.history.size = draft.history.parse_size(default_size(base, true)).ok()?;
    settings.skin.id = id.to_owned();
    let name = chrome.now_t("skins-preview-name");
    settings.general.characters = vec![nanatype_settings::Character {
        name,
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
    let settings = Arc::new(settings);
    let display = crate::canvas::size_of(crate::canvas::Canvas::Display, &skin, &settings);
    let history = crate::canvas::size_of(crate::canvas::Canvas::History, &skin, &settings);
    let mut preview = Stage::new(settings, skin.clone(), chrome.locale.get_untracked());
    preview.asset_urls.set(urls.clone());
    preview.reduced_motion = chrome.reduced_motion;
    preview.now = signal(crate::clock::now_ms());
    // Background stroke maps announce themselves on the host's epoch; a
    // private one would leave the sample on the plain fade until it replays.
    preview.layout_epoch = chrome.layout_epoch;
    preview.shader_epoch = chrome.shader_epoch;
    preview.preview_playback = preview_stage.playback;
    // The sample line lives on this signal, so the settings window can
    // restart it. The private stage would otherwise keep a clock nobody ticks.
    preview.preview_display = preview_stage.display;
    preview.preview_text_exit_ms = preview_stage.text_exit_ms;
    preview.shader_preview = chrome.shader_preview;
    preview.live_preview = chrome.live_preview;
    Some(SampleStage {
        preview,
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

/// Reveal the next sample message when one is due. The first call only
/// starts the clock. Returns when the following message is due.
pub fn tick_history_playback(ui: Stage, now: u64) -> Option<u64> {
    tick_history_playback_in(ui.preview_stage(), ui.chrome_stage(), now)
}

fn tick_history_playback_in(preview: PreviewStage, chrome: ChromeStage, now: u64) -> Option<u64> {
    if !history_looping(chrome) {
        return None;
    }
    let (step, at) = preview.playback.get_untracked();
    let (step, at) = if at == 0 {
        (step, now)
    } else if now >= at.saturating_add(HISTORY_PLAYBACK_STEP_MS) {
        (step.saturating_add(1), now)
    } else {
        return Some(at.saturating_add(HISTORY_PLAYBACK_STEP_MS));
    };
    preview.playback.set((step, at));
    Some(at.saturating_add(HISTORY_PLAYBACK_STEP_MS))
}

/// When the next message is due, without advancing. `now` is the deadline
/// until the clock has started.
pub fn history_playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    history_playback_deadline_in(ui.preview_stage(), ui.chrome_stage(), now)
}

fn history_playback_deadline_in(
    preview: PreviewStage,
    chrome: ChromeStage,
    now: u64,
) -> Option<u64> {
    if !history_looping(chrome) {
        return None;
    }
    let (_, at) = preview.playback.get_untracked();
    Some(if at == 0 {
        now
    } else {
        at.saturating_add(HISTORY_PLAYBACK_STEP_MS)
    })
}

/// How long the finished sample line stays before it leaves.
const SAMPLE_HOLD_MS: u64 = 1_600;

fn sample_shown_until(view: &nanatype_core::DisplayView) -> Option<u64> {
    let seg = view.reveal.segment.as_ref()?;
    let last = u64::from(seg.reveal_ms.last().copied().unwrap_or(0));
    Some(
        seg.origin_ms
            .saturating_add(last)
            .saturating_add(u64::from(view.entrance.ms))
            .saturating_add(SAMPLE_HOLD_MS),
    )
}

fn sample_playing(
    preview: PreviewStage,
    chrome: ChromeStage,
) -> Option<Arc<nanatype_core::DisplayView>> {
    if !history_looping(chrome) || !chrome.shader_preview.get_untracked() {
        return None;
    }
    let view = preview.display.get_untracked();
    view.reveal.segment.is_some().then_some(view)
}

fn phase_end(view: &nanatype_core::DisplayView, now: u64) -> u64 {
    if let Some((at_ms, ms)) = view.exit.and_then(|e| e.presentation()) {
        return at_ms.saturating_add(u64::from(ms));
    }
    if view.empty {
        return now;
    }
    sample_shown_until(view).unwrap_or(now)
}

fn revise(preview: PreviewStage, mut next: nanatype_core::DisplayView) {
    next.revision = next.revision.wrapping_add(1);
    preview.display.set(Arc::new(next));
}

/// Play the sample line, then its disappearance, then start again.
/// Clearing the line between passes drops the previous text node, so the
/// next typewriter does not keep glyphs that have already appeared.
/// Returns when the next change is due.
pub fn tick_sample_playback(ui: Stage, now: u64) -> Option<u64> {
    tick_sample_playback_in(ui.preview_stage(), ui.chrome_stage(), now)
}

fn tick_sample_playback_in(preview: PreviewStage, chrome: ChromeStage, now: u64) -> Option<u64> {
    let view = sample_playing(preview, chrome)?;
    let end = phase_end(&view, now);
    if !view.empty && now < end {
        return Some(end);
    }
    let mut next = (*view).clone();
    if view.empty {
        next.empty = false;
        next.exit = None;
        next.line = Some(super::dialogue::fresh_preview_line());
        if let Some(seg) = next.reveal.segment.as_mut() {
            seg.origin_ms = now;
        }
        revise(preview, next);
        return sample_shown_until(&preview.display.get_untracked());
    }
    let exit_ms = preview.text_exit_ms.get_untracked();
    if view.exit.and_then(|e| e.presentation()).is_some() || exit_ms == 0 {
        next.exit = None;
        next.empty = true;
        revise(preview, next);
        return Some(now);
    }
    next.exit = Some(nanatype_core::DisplayExit::Presentation {
        at_ms: now,
        ms: exit_ms,
    });
    revise(preview, next);
    Some(now.saturating_add(u64::from(exit_ms)))
}

/// When the sample line next changes phase, without advancing.
pub fn sample_playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    sample_playback_deadline_in(ui.preview_stage(), ui.chrome_stage(), now)
}

fn sample_playback_deadline_in(
    preview: PreviewStage,
    chrome: ChromeStage,
    now: u64,
) -> Option<u64> {
    let view = sample_playing(preview, chrome)?;
    let end = phase_end(&view, now);
    Some(if view.empty || now >= end { now } else { end })
}

/// The earlier of the history step and the sample-line replay.
pub fn playback_deadline(ui: Stage, now: u64) -> Option<u64> {
    let (preview, chrome) = (ui.preview_stage(), ui.chrome_stage());
    match (
        history_playback_deadline_in(preview, chrome, now),
        sample_playback_deadline_in(preview, chrome, now),
    ) {
        (Some(history), Some(sample)) => Some(history.min(sample)),
        (history, sample) => history.or(sample),
    }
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
    preview: PreviewStage,
    chrome: ChromeStage,
    script: Arc<Vec<Arc<nanatype_core::HistoryRow>>>,
) {
    let playback = preview.playback;
    let live_preview = chrome.live_preview;
    let reduced_motion = chrome.reduced_motion;
    let rows = computed(move || {
        let (step, _) = playback.get();
        if live_preview.get() && !reduced_motion.get() {
            Arc::new(playback_rows(&script, step))
        } else {
            script.clone()
        }
    });
    ui.history_rows = rows;
    ui.history_index = computed(move || {
        Arc::new(rows.with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()))
    });
}

#[cfg(test)]
thread_local! {
    static SAMPLE_BOTH_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Display and history from one prepared skin, on one private stage.
fn sample_both(
    preview: PreviewStage,
    chrome: ChromeStage,
    base: &Skin,
    id: &str,
    draft: &Draft,
    urls: Arc<HashMap<String, String>>,
) -> Option<(AnyView, AnyView, [f32; 2], [f32; 2])> {
    #[cfg(test)]
    SAMPLE_BOTH_BUILDS.with(|c| c.set(c.get() + 1));
    let mut ready = sample_stage(preview, chrome, base, id, draft, urls)?;
    play_history(
        &mut ready.preview,
        preview,
        chrome,
        Arc::new(designed_history(chrome)),
    );
    let display = display_view(&ready, chrome, &draft.display.text);
    let history = history_scene_view(&ready);
    Some((display, history, ready.display, ready.history))
}

/// A font registered for the skin previews. Previews that use the same font
/// share its registration; dropping the last one withdraws it.
pub struct PreviewFont {
    _scope: nana_ui::HostFontScope,
    pub family: Option<String>,
}

/// Preview fonts still held, by what they were registered from: a
/// `builtin:` reference, or a skin's font file with a hash of its bytes.
type FontKey = (String, u64);
static PREVIEW_FONTS: LazyLock<Mutex<HashMap<FontKey, Weak<PreviewFont>>>> =
    LazyLock::new(Default::default);

/// The registration of `key`, registering `bytes` only when no preview holds
/// it: every registration restarts the text layout of every window.
pub fn preview_font(
    key: FontKey,
    bytes: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Arc<PreviewFont>> {
    let mut fonts = PREVIEW_FONTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(font) = fonts.get(&key).and_then(Weak::upgrade) {
        return Some(font);
    }
    let mut scope = nana_ui::HostFontScope::new();
    let family = scope.add_bytes(bytes()?).ok()?.families().first().cloned();
    let font = Arc::new(PreviewFont {
        _scope: scope,
        family,
    });
    fonts.retain(|_, f| f.strong_count() > 0);
    fonts.insert(key, Arc::downgrade(&font));
    Some(font)
}

/// What a skin preview needs before it can draw: the skin with its own fonts
/// registered and its font roles resolved. Building it reads and registers
/// font files, so callers build it off the UI thread.
pub struct StageAssets {
    pub base: Arc<Skin>,
    fonts: Vec<Arc<PreviewFont>>,
    /// Built-in fonts a draft named by family, registered when first named.
    picked: Mutex<Vec<Arc<PreviewFont>>>,
}

impl StageAssets {
    /// `raw` with its fonts registered, read with `read_font` unless built
    /// in, and prepared for the UI `language`.
    pub fn prepare(
        mut raw: Skin,
        read_font: impl Fn(&str) -> Option<Vec<u8>>,
        language: &str,
    ) -> Self {
        let mut fonts = Vec::new();
        let mut register = |role: &nanatype_skin::FontSpec| {
            let file = role.file.as_deref()?;
            let font = if nanatype_skin::is_builtin_font(file) {
                preview_font((file.to_owned(), 0), || {
                    nanatype_skin::builtin_font(file).map(<[u8]>::to_vec)
                })
            } else {
                let bytes = read_font(file)?;
                let mut hash = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(&bytes, &mut hash);
                let key = (file.to_owned(), std::hash::Hasher::finish(&hash));
                preview_font(key, move || Some(bytes))
            }?;
            let family = font.family.clone();
            fonts.push(font);
            family
        };
        let families = [&raw.fonts.body, &raw.fonts.name, &raw.fonts.accent].map(&mut register);
        if let Some(role) = &mut raw.fonts.latin
            && let Some(family) = register(role)
        {
            role.families.insert(0, family);
        }
        let base = Arc::new(crate::skin_theme::prepare(
            &raw,
            &Default::default(),
            &families,
            language,
        ));
        Self {
            base,
            fonts,
            picked: Mutex::default(),
        }
    }

    /// Register the built-in font whose family `family` names, so a draft
    /// that picks it shows it. Other families are the system's.
    pub fn pick_family(&self, family: &str) {
        self.pick_families(&[family]);
    }

    pub fn pick_families(&self, families: &[&str]) {
        let mut picked = self.picked.lock().unwrap_or_else(|e| e.into_inner());
        for family in families {
            let family = family.trim();
            let named = |f: &Arc<PreviewFont>| {
                f.family
                    .as_deref()
                    .is_some_and(|g| g.eq_ignore_ascii_case(family))
            };
            if family.is_empty() || self.fonts.iter().chain(picked.iter()).any(named) {
                continue;
            }
            let Some(font) = builtin_font_by_family(family) else {
                continue;
            };
            let bytes = font.bytes;
            if let Some(font) = preview_font((format!("builtin:{}", font.path), 0), || {
                Some(bytes.to_vec())
            }) {
                picked.push(font);
            }
        }
    }
}

pub(crate) fn builtin_font_by_family(family: &str) -> Option<&'static nanatype_skin::BuiltinFont> {
    nanatype_skin::BuiltinFonts::shipped()
        .fonts()
        .iter()
        .find(|f| f.family().is_some_and(|g| g.eq_ignore_ascii_case(family)))
}

/// Prepare only the playing preview, preserving the active skin and the
/// other catalogue models. A row change rebuilds this one preview once.
/// The skin preview's prepared stage, and what it was prepared from: a
/// newer catalogue model or another language asks for a new one.
pub struct SkinPreview {
    pub id: String,
    pub source: Arc<Skin>,
    pub language: String,
    pub assets: Arc<StageAssets>,
}

impl SkinPreview {
    /// Whether this is the stage of `row` in `language`.
    pub fn shows(&self, row: &SkinRow, language: &str) -> bool {
        self.id == row.id
            && self.language == language
            && row
                .skin
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &self.source))
    }
}

/// A skin preview to prepare: what the UI thread knows, for the loading,
/// font registration and theming [`PreviewJob::run`] does on any thread.
pub struct PreviewJob {
    id: String,
    play: bool,
    effects: bool,
    materials: bool,
    row: Option<SkinRow>,
    language: String,
}

/// The fully loaded skin, with its preview images when not built in.
type LoadedPreview = (Arc<Skin>, Option<HashMap<String, String>>);

/// A prepared skin preview, for [`apply_skin_preview`] on the UI thread.
pub struct PreparedPreview {
    id: String,
    animate: bool,
    loaded: Option<LoadedPreview>,
    errors: Vec<nanatype_pkg::SkinDiagnostic>,
    preview: Option<SkinPreview>,
}

impl PreviewJob {
    pub fn new(ui: Ui, id: &str, play: bool) -> Self {
        Self {
            id: id.to_owned(),
            play,
            effects: shader_effects::enabled(*ui),
            materials: materials::enabled(*ui),
            row: ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == id).cloned()),
            language: ui.locale.get_untracked().tag().to_owned(),
        }
    }

    pub fn run(self, registry: &nanatype_skin::SkinRegistry) -> PreparedPreview {
        let id = self.id.as_str();
        let catalogued = registry.entry(id).and_then(|e| e.skin.as_ref());
        // Only effects, static shader fallbacks and materials need the
        // fully loaded skin; everything else draws from the catalogue.
        let load = self.effects
            || catalogued.is_some_and(|s| s.shaders.values().any(|s| s.static_fallback))
            || (self.materials && catalogued.is_some_and(|s| !s.materials.is_empty()));
        let row_skin = self.row.as_ref().and_then(|r| r.skin.clone());
        let builtin = self.row.as_ref().is_none_or(|r| r.builtin);
        let (loaded, errors, animate) = match load.then(|| registry.load(id)) {
            None => (None, Vec::new(), false),
            Some(Err(errors)) => (None, errors, false),
            Some(Ok(loaded)) => {
                let skin = &loaded.skin;
                let animate = self.play
                    && self.effects
                    && (skin
                        .dialogue
                        .shader_effects
                        .iter()
                        .any(|e| skin.shaders.get(&e.shader).is_some_and(|s| s.animated))
                        || skin.dialogue.reveal.light.is_some()
                        || skin.entrance_needs_text_layout()
                        || skin.dialogue.reveal.scramble.is_some()
                        || skin.dialogue.decor.iter().any(|d| d.shader.is_some()));
                let urls =
                    (!builtin).then(|| crate::assets::skin_preview_urls(skin, &*loaded.files));
                (Some((loaded.skin.clone(), urls)), Vec::new(), animate)
            }
        };
        let source = loaded.as_ref().map(|(s, _)| s.clone()).or(row_skin);
        let folder = self.row.and_then(|r| r.folder);
        let preview = source.map(|source| SkinPreview {
            assets: Arc::new(StageAssets::prepare(
                (*source).clone(),
                |file| {
                    folder
                        .as_ref()
                        .and_then(|dir| std::fs::read(dir.join(file)).ok())
                },
                &self.language,
            )),
            id: self.id.clone(),
            source,
            language: self.language,
        });
        PreparedPreview {
            id: self.id,
            animate,
            loaded,
            errors,
            preview,
        }
    }
}

impl PreparedPreview {
    /// Let go of a preview that was asked for again before it was ready.
    pub fn discard(self, ui: Ui) {
        if let Some((_, Some(urls))) = self.loaded {
            retire_skin_urls(ui, urls.into_values());
        }
    }
}

/// Show `prepared`: the loaded skin in its catalogue row, its stage, and
/// whether its effects play. Returns the errors loading it reported.
pub fn apply_skin_preview(
    ui: Ui,
    prepared: PreparedPreview,
) -> Result<(), Vec<nanatype_pkg::SkinDiagnostic>> {
    let id = prepared.id.as_str();
    if let Some((skin, urls)) = prepared.loaded {
        // A built-in skin loads to the same model each time: leave the
        // catalogue, and the library drawn from it, alone.
        let changed = urls.is_some()
            || ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .is_some_and(|r| !r.skin.as_ref().is_some_and(|s| Arc::ptr_eq(s, &skin)))
            });
        if changed {
            let previous = ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .map(|r| r.image_urls.values().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            });
            ui.media.skins.edit(|rows| {
                if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                    if let Some(urls) = urls {
                        row.image_urls = Arc::new(urls);
                    }
                    row.skin = Some(skin);
                }
            });
            retire_skin_urls(ui, previous);
        }
    }
    ui.shader_preview.set(prepared.animate);
    if let Some(preview) = prepared.preview {
        // Keep the stage on screen when it already shows this skin.
        let current = ui.media.skin_preview.with_untracked(|p| {
            p.as_ref().is_some_and(|p| {
                p.id == preview.id
                    && p.language == preview.language
                    && Arc::ptr_eq(&p.source, &preview.source)
            })
        });
        if !current {
            ui.media.skin_preview.set(Some(Arc::new(preview)));
        }
    }
    if prepared.errors.is_empty() {
        Ok(())
    } else {
        Err(prepared.errors)
    }
}

/// Prepare skin `id`'s preview on this thread; see [`PreviewJob`].
pub fn prepare_skin_preview(
    ui: Ui,
    registry: &nanatype_skin::SkinRegistry,
    id: &str,
    play: bool,
) -> Result<(), Vec<nanatype_pkg::SkinDiagnostic>> {
    apply_skin_preview(ui, PreviewJob::new(ui, id, play).run(registry))
}

/// Maximum logical height of a fitted preview sample.
const MAX_PREVIEW_H: f32 = 340.0;

/// How far a `w` × `h` sample shrinks to fit `available` px: tall previews
/// as well as wide ones, without altering their layout.
fn fit(available: f32, [w, h]: [f32; 2]) -> f32 {
    ((available - 2.0 * inset::PANEL).max(1.0) / w)
        .min(MAX_PREVIEW_H / h)
        .min(1.0)
}

/// Scale that makes a sample `w` px wide fill the preview column.
fn fill_width(available: f32, w: f32) -> f32 {
    (available - 2.0 * inset::PANEL).max(1.0) / w.max(1.0)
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

/// One render on the checkerboard, with its resolution and scale above it.
fn labeled_preview(
    dark: bool,
    metrics_key: &'static str,
    caption: impl Fn() -> String + Send + Sync + 'static,
    stage: impl IntoView,
) -> AnyView {
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .padding_step(inset::step::PANEL, inset::step::PANEL)
            .align(AlignSpec::Start)
            .with_layout(move |l| {
                l.paint.background_layers =
                    vec![BackgroundImage::url(super::kit::checker_url(dark))];
            }),
    )
    .children((metrics_badge(metrics_key, caption), stage))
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

fn pane_size(preview: PreviewStage, chrome: ChromeStage, skin: &Skin, history: bool) -> [f32; 2] {
    let d = draft_in(preview, chrome, &skin.meta.id);
    let def = default_size(skin, history);
    d.pane(history)
        .parse_size(def)
        .ok()
        .flatten()
        .unwrap_or(def)
}

/// Display and history from one prepared skin, each on its own checkerboard.
/// The display fits the column; history scales to the column's width.
pub fn stage_pair(
    ui: Stage,
    assets: Arc<StageAssets>,
    urls: Arc<HashMap<String, String>>,
    width: Signal<f32>,
) -> AnyView {
    let (preview, chrome) = (ui.preview_stage(), ui.chrome_stage());
    let sample_id = assets.base.meta.id.clone();
    dynamic(
        move || {
            (
                draft_in(preview, chrome, &sample_id),
                chrome.chrome_dark.get(),
                chrome.shader_preview.get(),
                chrome
                    .settings
                    .with(|s| (s.skin.single_line, s.skin.overrides.clone())),
            )
        },
        move |(draft, dark, _, _)| {
            assets.pick_families(&[&draft.display.font, &draft.history.font]);
            let Some((display, history_view, display_size, history_size)) = sample_both(
                preview,
                chrome,
                &assets.base,
                &assets.base.meta.id,
                draft,
                urls.clone(),
            ) else {
                return hint(chrome.now_t("skin-edit-invalid"));
            };
            let display_scale = move || fit(width.get(), display_size);
            let history_scale = move || fill_width(width.get(), history_size[0]);
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .children((
                labeled_preview(
                    *dark,
                    "skin-preview-display-metrics",
                    move || size_caption(display_size, display_scale()),
                    scaled_stage(
                        "skin-preview-display-box",
                        "skin-preview-canvas",
                        "skin-preview-display",
                        display,
                        display_size,
                        display_scale,
                    ),
                ),
                labeled_preview(
                    *dark,
                    "skin-preview-history-metrics",
                    move || size_caption(history_size, history_scale()),
                    scaled_stage(
                        "skin-preview-history-box",
                        "skin-preview-history-canvas",
                        "skin-preview-history",
                        history_view,
                        history_size,
                        history_scale,
                    ),
                ),
            ))
            .into_any()
        },
    )
    .into_any()
}

/// [`stage_pair`] at the size both windows will take, before the skin is prepared.
pub fn stage_pair_placeholder(ui: Stage, skin: &Skin, width: Signal<f32>) -> AnyView {
    let (preview, chrome) = (ui.preview_stage(), ui.chrome_stage());
    let display = pane_size(preview, chrome, skin, false);
    let history = pane_size(preview, chrome, skin, true);
    dynamic(
        move || (width.get(), chrome.chrome_dark.get()),
        move |(available, dark)| {
            let display_scale = fit(*available, display);
            let history_scale = fill_width(*available, history[0]);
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
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .children((
                labeled_preview(
                    *dark,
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
                labeled_preview(
                    *dark,
                    "skin-preview-history-metrics",
                    move || size_caption(history, history_scale),
                    history_box,
                ),
            ))
            .into_any()
        },
    )
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(id: &str) -> Skin {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        (*registry.load(id).unwrap().skin).clone()
    }

    #[test]
    fn previews_register_only_the_fonts_they_use_once_and_share_them() {
        let mut halo = skin("nanatype.halo");
        for role in [
            &mut halo.fonts.body,
            &mut halo.fonts.name,
            &mut halo.fonts.accent,
        ] {
            role.file = Some("fonts/body.ttf".into());
        }
        let read =
            |file: &str| (file == "fonts/body.ttf").then(|| nana_ui::UI_FONT_REGULAR.to_vec());
        let a = StageAssets::prepare(halo.clone(), read, "zh-CN");
        let b = StageAssets::prepare(halo, read, "zh-CN");
        // Body, name and accent name the same file: one registration, which
        // a second preview of the skin reuses.
        assert_eq!(a.fonts.len(), 3);
        assert!(a.fonts.iter().all(|f| Arc::ptr_eq(f, &a.fonts[0])));
        assert!(Arc::ptr_eq(&a.fonts[0], &b.fonts[0]));
        let own = a.fonts[0].family.clone().unwrap();
        assert_eq!(a.base.fonts.body.families.first(), Some(&own));
        // Nothing else registers until a draft names a built-in family.
        a.pick_family(&own);
        a.pick_family("Arial");
        assert!(a.picked.lock().unwrap().is_empty());
        if let Some(other) = nanatype_skin::BuiltinFonts::shipped()
            .fonts()
            .iter()
            .filter_map(|f| f.family())
            .find(|f| !f.eq_ignore_ascii_case(&own))
        {
            a.pick_family(&other);
            a.pick_family(&other.to_uppercase());
            assert_eq!(a.picked.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn sample_stage_follows_the_host_layout_epoch() {
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let ready = sample_stage(
            ui.preview_stage(),
            ui.chrome_stage(),
            &Skin::default(),
            "nanatype.love_letter",
            &Draft::default(),
            Default::default(),
        )
        .unwrap();
        ui.layout_epoch.update(|e| *e += 1);
        assert_eq!(ready.preview.layout_epoch.get_untracked(), 1);
    }

    #[test]
    fn history_sample_reveals_one_message_at_a_time_and_then_repeats() {
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let script = designed_history(ui.chrome_stage());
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
            Arc::new(Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        ui.live_preview = nana_ui::runtime::view::computed(|| true);
        ui.shader_preview.set(true);
        let origin = 1_000u64;
        let mut view = nanatype_core::DisplayView::empty(nanatype_model::Entrance {
            kind: nanatype_model::EntranceKind::None,
            ms: 0,
        });
        view.empty = false;
        view.reveal = nanatype_core::Reveal {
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
        ui.preview_display.set(Arc::new(view));
        let end = origin + 130 + SAMPLE_HOLD_MS;
        assert_eq!(tick_sample_playback(ui, end - 1), Some(end));
        assert_eq!(
            ui.preview_display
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
        assert!(ui.preview_display.get_untracked().empty);
        assert_eq!(
            tick_sample_playback(ui, end),
            Some(end + 130 + SAMPLE_HOLD_MS)
        );
        let next = ui.preview_display.get_untracked();
        assert!(!next.empty);
        assert!(next.exit.is_none());
        assert_eq!(next.reveal.segment.as_ref().unwrap().origin_ms, end);
        assert!(next.line.is_some());

        ui.preview_text_exit_ms.set(700);
        let mut again = (*ui.preview_display.get_untracked()).clone();
        again.exit = None;
        again.empty = false;
        again.reveal.segment.as_mut().unwrap().origin_ms = origin;
        ui.preview_display.set(Arc::new(again));
        assert_eq!(tick_sample_playback(ui, end), Some(end + 700));
        let leaving = ui.preview_display.get_untracked();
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
        assert!(ui.preview_display.get_untracked().empty);
        assert!(ui.preview_display.get_untracked().exit.is_none());

        ui.shader_preview.set(false);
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

            let expected_scale = fit(next_w, display_size);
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
        ui.chrome_dark.set(!ui.chrome_dark.get_untracked());
        session.flush().unwrap();
        assert_eq!(SAMPLE_BOTH_BUILDS.with(|c| c.get()), 2);
    }
}
