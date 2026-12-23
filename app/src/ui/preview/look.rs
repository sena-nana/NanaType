//! What the Skins & components page changes before it is applied: the main
//! skin, each component's template, skin and params, and every edited skin
//! profile ([`Draft`]). Nothing here reaches a window until it is applied.
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui::runtime::view::untrack;
use nanatype_model::ParamValue;
use nanatype_settings::{Settings, SkinPersonalization};
use nanatype_skin::PreparedSkin;

use super::super::{ChromeStage, PreviewStage, Stage, Ui};
use super::draft::{Draft, draft_in};
use crate::windows::OverlayId;

/// One component's unsaved choices; `None` is what the settings hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayDraft {
    pub template: Option<Option<String>>,
    pub skin: Option<Option<String>>,
    pub force_universal: Option<bool>,
    pub params: Option<BTreeMap<String, ParamValue>>,
    /// Typed param text that does not parse yet.
    pub raw: BTreeMap<String, String>,
}

impl OverlayDraft {
    fn stage(&self, id: &OverlayId, s: &mut Settings) {
        let Some(o) = id.overlay_settings_mut(s) else {
            return;
        };
        if let Some(template) = &self.template
            && o.template != *template
            // A scene is nothing without a template.
            && !(template.is_none() && matches!(id, OverlayId::Custom(_)))
        {
            o.template = template.clone();
            // Params belong to the template that declared them.
            o.window.template_params.clear();
        }
        if let Some(skin) = &self.skin {
            o.window.skin = skin.clone();
        }
        if let Some(force) = self.force_universal {
            o.window.force_universal_template = force;
        }
        if let Some(params) = &self.params {
            o.window.template_params = params.clone();
        }
    }

    /// Drop every choice that is what `id` already has in `s`.
    fn settle(&mut self, id: &OverlayId, s: &Settings) {
        let Some(o) = id.overlay_settings(s) else {
            return;
        };
        if self.template.as_ref() == Some(&o.template) {
            self.template = None;
        }
        if self.skin.as_ref() == Some(&o.window.skin) {
            self.skin = None;
        }
        if self.force_universal == Some(o.window.force_universal_template) {
            self.force_universal = None;
        }
        let same = match (&self.params, &self.template) {
            (Some(params), Some(_)) => params.is_empty(),
            (Some(params), None) => *params == o.window.template_params,
            (None, _) => false,
        };
        if same {
            self.params = None;
        }
    }

    fn changes(&self) -> usize {
        usize::from(self.template.is_some())
            + usize::from(self.skin.is_some())
            + usize::from(self.force_universal.is_some())
            + usize::from(self.params.is_some())
    }
}

/// The unsaved switches every skin draws by; `None` is what is saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectsDraft {
    pub advanced: Option<bool>,
    pub motion: Option<bool>,
    pub frame_rate: Option<u32>,
}

impl EffectsDraft {
    /// Drop every choice that is what `s` already has.
    fn settle(&mut self, s: &Settings) {
        self.advanced = self.advanced.filter(|v| *v != s.skin.advanced_effects);
        self.motion = self.motion.filter(|v| *v != s.skin.motion);
        self.frame_rate = self.frame_rate.filter(|v| *v != s.skin.frame_rate);
    }

    fn changes(&self) -> usize {
        usize::from(self.advanced.is_some())
            + usize::from(self.motion.is_some())
            + usize::from(self.frame_rate.is_some())
    }
}

/// The unsaved main skin and component choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookDraft {
    /// The main skin picked, when it is not the one in use.
    pub skin: Option<String>,
    pub effects: EffectsDraft,
    pub overlays: BTreeMap<OverlayId, OverlayDraft>,
    /// Components the picked skin cannot draw, which keep the skin in use as
    /// their own; picking another skin decides again.
    pub kept: Vec<OverlayId>,
}

impl LookDraft {
    /// Write the choices into `s`. A component gone since is left out.
    pub fn stage(&self, s: &mut Settings) {
        if let Some(skin) = &self.skin {
            s.skin.id = skin.clone();
        }
        if let Some(on) = self.effects.advanced {
            s.skin.advanced_effects = on;
        }
        if let Some(on) = self.effects.motion {
            s.skin.motion = on;
        }
        if let Some(fps) = self.effects.frame_rate {
            s.skin.frame_rate = fps;
        }
        for (id, draft) in &self.overlays {
            draft.stage(id, s);
        }
    }

    fn is_empty(&self) -> bool {
        self.skin.is_none() && self.effects == EffectsDraft::default() && self.overlays.is_empty()
    }

    /// Skin `id` was deleted: nothing can pick it any more.
    pub(crate) fn forget_skin(&mut self, id: &str) {
        self.skin = self.skin.take().filter(|skin| skin != id);
        for draft in self.overlays.values_mut() {
            draft.skin = draft.skin.take().filter(|skin| skin.as_deref() != Some(id));
        }
    }

    /// Drop what is saved already, and components no longer there: the
    /// settings may have changed since each choice was made.
    fn settled(&self, s: &Settings) -> Self {
        let mut look = self.clone();
        look.skin = look.skin.filter(|id| *id != s.skin.id);
        look.effects.settle(s);
        look.overlays.retain(|id, draft| {
            draft.settle(id, s);
            id.overlay_settings(s).is_some() && draft.changes() > 0
        });
        look
    }
}

/// The settings with the unsaved choices in them, tracked. Skin profiles
/// stay apart (see [`super::draft()`]).
pub fn staged(ui: Stage) -> Arc<Settings> {
    staged_in(ui.preview, ui.chrome)
}

pub(super) fn staged_in(preview: PreviewStage, chrome: ChromeStage) -> Arc<Settings> {
    let settings = chrome.settings.get();
    preview.look_draft.with(|look| {
        if look.is_empty() {
            return settings.clone();
        }
        let mut s = (*settings).clone();
        look.stage(&mut s);
        Arc::new(s)
    })
}

/// The skin component `id` is drawn in under `s`: its own unless that is
/// disabled, else the main one.
pub fn skin_of<'a>(s: &'a Settings, id: &OverlayId) -> &'a str {
    id.skin_override(s)
        .map(str::trim)
        .filter(|skin| !skin.is_empty())
        .filter(|skin| !s.disabled_packages.iter().any(|p| p == skin))
        .unwrap_or(&s.skin.id)
}

/// Skin `id` as the catalogue loaded it, or the one in use.
pub fn catalogue_skin(ui: Ui, id: &str) -> Arc<PreparedSkin> {
    ui.media
        .skins
        .with(|rows| {
            rows.iter()
                .find(|r| r.id == id)
                .and_then(|r| r.skin.clone())
        })
        .unwrap_or_else(|| ui.display.skin.get())
}

/// Edit component `id`'s unsaved choices.
pub fn change_overlay(ui: Stage, id: &OverlayId, f: impl FnOnce(&mut OverlayDraft)) {
    let settings = ui.chrome.settings.get_untracked();
    ui.preview.look_draft.update(|look| {
        let mut draft = look.overlays.remove(id).unwrap_or_default();
        let skin = draft.skin.clone();
        f(&mut draft);
        draft.settle(id, &settings);
        if draft.skin != skin {
            look.kept.retain(|kept| kept != id);
        }
        if draft != OverlayDraft::default() {
            look.overlays.insert(id.clone(), draft);
        }
    });
}

/// Edit the unsaved effect switches.
pub fn change_effects(ui: Stage, f: impl FnOnce(&mut EffectsDraft)) {
    let settings = ui.chrome.settings.get_untracked();
    ui.preview.look_draft.update(|look| {
        f(&mut look.effects);
        look.effects.settle(&settings);
    });
}

/// Show component `id` with `template`; its params start over.
pub fn set_template(ui: Stage, id: &OverlayId, template: Option<String>) {
    change_overlay(ui, id, |d| {
        d.template = Some(template);
        d.params = None;
        d.raw.clear();
    });
}

/// The components that would keep the skin in use if `skin` became the main
/// one: those following the main skin that `skin` cannot draw.
pub fn kept_by(ui: Ui, skin: &PreparedSkin) -> Vec<OverlayId> {
    let mut s = (*ui.chrome.settings.get()).clone();
    ui.preview.look_draft.with(|look| {
        let mut look = look.clone();
        release(&mut look);
        look.stage(&mut s);
    });
    let external = ui.scene.external_templates.get();
    let in_use = catalogue_skin(ui, &ui.chrome.settings.with(|s| s.skin.id.clone()));
    let draws = |skin: &PreparedSkin, id: &OverlayId| {
        id.template(&s, skin, Some(&external))
            .is_none_or(|t| super::super::scene::check_skin_template(skin, t.spec).compatible)
    };
    OverlayId::all_in(&s)
        .into_iter()
        .filter(|id| id.active_in(&s))
        .filter(|id| skin_of(&s, id) == s.skin.id)
        // Keeping a skin that cannot draw it either helps nobody.
        .filter(|id| !draws(skin, id) && draws(&in_use, id))
        .collect()
}

/// Let go of the skins an earlier pick made components keep.
fn release(look: &mut LookDraft) {
    for id in std::mem::take(&mut look.kept) {
        if let Some(d) = look.overlays.get_mut(&id) {
            d.skin = None;
            if *d == OverlayDraft::default() {
                look.overlays.remove(&id);
            }
        }
    }
}

/// Pick `id` as the main skin. Components it cannot draw keep the one in use.
pub fn pick_skin(ui: Ui, id: &str) {
    untrack(|| {
        let in_use = ui.chrome.settings.with(|s| s.skin.id.clone());
        let kept = if id == in_use {
            Vec::new()
        } else {
            kept_by(ui, &catalogue_skin(ui, id))
        };
        ui.preview.look_draft.update(|look| {
            release(look);
            look.skin = (id != in_use).then(|| id.to_owned());
            for id in &kept {
                look.overlays.entry(id.clone()).or_default().skin = Some(Some(in_use.clone()));
            }
            look.kept = kept;
        });
    });
}

/// One unsaved change: what it changes, for the page's marks and its bar.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Change {
    /// The skin whose profile it is in; `None` for a component's own choice
    /// or the pick of the main skin.
    pub skin: Option<String>,
    /// The component's key; `None` when it reaches the whole skin.
    pub surface: Option<String>,
}

/// Everything unsaved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pending {
    pub changes: Vec<Change>,
    /// A field holds text that is no number, so nothing can be applied.
    pub invalid: bool,
    pub look: LookDraft,
    pub profiles: Vec<(String, SkinPersonalization)>,
}

impl Pending {
    /// Whether component `id`, drawn in `skin`, has unsaved changes.
    pub fn touches(&self, id: &OverlayId, skin: &str) -> bool {
        let key: Cow<'_, str> = id.surface_key();
        self.changes.iter().any(|c| {
            c.surface.as_deref() == Some(&*key) && c.skin.as_deref().is_none_or(|s| s == skin)
        })
    }

    /// Whether the main skin `skin` has unsaved changes of its own.
    pub fn touches_skin(&self, skin: &str) -> bool {
        self.changes
            .iter()
            .any(|c| c.surface.is_none() && c.skin.as_deref().is_none_or(|s| s == skin))
    }
}

/// How many of `a` and `b`'s values under their keys differ.
fn differing<'a, V: PartialEq + 'a>(
    a: &'a BTreeMap<String, V>,
    b: &'a BTreeMap<String, V>,
) -> usize {
    a.iter().filter(|(k, v)| b.get(*k) != Some(v)).count()
        + b.keys().filter(|k| !a.contains_key(*k)).count()
}

/// What `draft` changes of `saved`, both of skin `id`.
fn profile_changes(id: &str, base: &PreparedSkin, draft: &Draft, saved: &Draft) -> Vec<Change> {
    let kept = |d: &Draft| {
        let mut params = d.params.values.clone();
        nanatype_skin::retain_valid_params(base, &mut params);
        params
    };
    let (d, s) = (&draft.palette, &saved.palette);
    let shared = usize::from(draft.font.trim() != saved.font.trim())
        + usize::from(d.text != s.text)
        + usize::from(d.accent != s.accent)
        + usize::from(d.surface != s.surface)
        + usize::from(d.secondary != s.secondary)
        + differing(&kept(draft), &kept(saved));
    let display = usize::from(draft.name_visible != saved.name_visible)
        + usize::from(draft.name_scale != saved.name_scale)
        + usize::from(draft.decor_scale != saved.decor_scale)
        + usize::from(draft.overflow != saved.overflow)
        + usize::from(draft.overflow_auto_ms != saved.overflow_auto_ms);
    let change = |surface: Option<&str>| Change {
        skin: Some(id.to_owned()),
        surface: surface.map(str::to_owned),
    };
    let mut out = vec![change(None); shared];
    out.extend(vec![
        change(Some(nanatype_settings::SURFACE_DISPLAY));
        display
    ]);
    let keys: std::collections::BTreeSet<&String> =
        draft.panes.keys().chain(saved.panes.keys()).collect();
    for key in keys {
        let (d, s) = (draft.pane(key), saved.pane(key));
        let n = usize::from(d.size.trim() != s.size.trim())
            + usize::from(d.line_height.trim() != s.line_height.trim());
        out.extend(vec![change(Some(key)); n]);
    }
    out
}

/// Everything the page has changed and not applied, tracked.
pub fn pending(ui: Ui) -> Pending {
    let mut out = Pending::default();
    let settings = ui.chrome.settings.get();
    out.look = ui.preview.look_draft.with(|look| look.settled(&settings));
    let whole = usize::from(out.look.skin.is_some()) + out.look.effects.changes();
    out.changes.extend(vec![
        Change {
            skin: None,
            surface: None,
        };
        whole
    ]);
    for (id, draft) in &out.look.overlays {
        let change = Change {
            skin: None,
            surface: Some(id.surface_key().into_owned()),
        };
        out.changes.extend(vec![change; draft.changes()]);
    }
    let mut ids: Vec<String> = ui.preview.skin_drafts.with(|m| m.keys().cloned().collect());
    ids.sort();
    for id in ids {
        let Some(base) = ui.media.skins.with(|rows| {
            rows.iter()
                .find(|r| r.id == id)
                .and_then(|r| r.skin.clone())
        }) else {
            continue;
        };
        let draft = draft_in(ui.preview, ui.chrome, &id);
        let saved = ui
            .chrome
            .settings
            .with(|s| Draft::load_with(s, &id, ui.chrome));
        let changes = profile_changes(&id, &base, &draft, &saved);
        if changes.is_empty() {
            continue;
        }
        out.changes.extend(changes);
        match draft.profile(&base) {
            Ok(profile) => out.profiles.push((id, profile)),
            Err(_) => out.invalid = true,
        }
    }
    out
}

/// Forget every unsaved change.
pub fn discard(ui: Stage) {
    ui.preview.look_draft.set(LookDraft::default());
    ui.preview.skin_drafts.set(Default::default());
}
