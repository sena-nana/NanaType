//! Unsaved skin-editor personalization drafts and size validation.
use std::collections::BTreeMap;

use nanatype_model::Overflow;
use nanatype_settings::{Settings, SkinPalette, SkinPersonalization, SurfacePersonalization};
use nanatype_skin::PreparedSkin;
use nanatype_template::ParamSet;

use super::super::{ChromeStage, PreviewStage, Stage};

/// One component's typography, as the editor's fields hold it: empty follows
/// the skin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pane {
    pub size: String,
    pub line_height: String,
}

impl Pane {
    fn from_saved(p: &SurfacePersonalization) -> Self {
        Self {
            size: p.text_size.map(|v| v.to_string()).unwrap_or_default(),
            line_height: p.line_height.map(|v| v.to_string()).unwrap_or_default(),
        }
    }

    fn parse(&self) -> Result<SurfacePersonalization, ()> {
        let number = |s: &str| -> Result<Option<f32>, ()> {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                s.trim().parse().map(Some).map_err(|_| ())
            }
        };
        let p = SurfacePersonalization {
            text_size: number(&self.size)?,
            line_height: number(&self.line_height)?,
        };
        p.valid().then_some(p).ok_or(())
    }
}

/// A skin's unsaved profile, edited in the outer skin card before Save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// Body font family shared by every component.
    pub font: String,
    /// Base colours shared by every component of the skin.
    pub palette: SkinPalette,
    /// Each component's size and line height.
    pub panes: BTreeMap<String, Pane>,
    /// The line the dialogue sample types.
    pub sample: String,
    pub params: ParamDraft,
    /// The name plate and ornament settings, as the profile keeps them.
    pub name_visible: Option<bool>,
    pub name_scale: Option<f32>,
    pub decor_scale: Option<f32>,
    pub overflow: Option<Overflow>,
    pub overflow_auto_ms: Option<u32>,
}

/// Unsaved param values. `values` holds the last valid value of each param
/// the user touched; `raw` the text of fields that do not parse yet, which
/// the page shows with an error while the sample keeps the valid value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamDraft {
    pub values: BTreeMap<String, nanatype_model::ParamValue>,
    pub raw: BTreeMap<String, String>,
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
        f.write_str("invalid preview font, size or color")
    }
}
impl std::error::Error for InvalidProfile {}

impl Draft {
    /// The saved personalization of skin `id`, as fields.
    pub fn load(settings: &Settings, id: &str, ui: Stage) -> Self {
        Self::load_with(settings, id, ui.chrome)
    }

    pub(crate) fn load_with(settings: &Settings, id: &str, chrome: ChromeStage) -> Self {
        let p = settings
            .skin
            .personalizations
            .get(id)
            .cloned()
            .unwrap_or_default();
        Self {
            font: p.font_family.unwrap_or_default(),
            palette: p.palette,
            panes: p
                .surfaces
                .iter()
                .map(|(key, surface)| (key.clone(), Pane::from_saved(surface)))
                .collect(),
            sample: chrome.now_t("skin-edit-sample"),
            params: ParamDraft {
                values: p.params,
                raw: Default::default(),
            },
            name_visible: p.name_visible,
            name_scale: p.name_scale,
            decor_scale: p.decor_scale,
            overflow: p.overflow,
            overflow_auto_ms: p.overflow_auto_ms,
        }
    }

    /// Component `key`'s typography; blank while it has none.
    pub fn pane(&self, key: &str) -> Pane {
        self.panes.get(key).cloned().unwrap_or_default()
    }

    pub fn pane_mut(&mut self, key: &str) -> &mut Pane {
        self.panes.entry(key.to_owned()).or_default()
    }

    /// The shared font the draft names.
    pub fn fonts(&self) -> Vec<&str> {
        vec![self.font.as_str()]
    }

    /// Component `key` back to the skin's own typography.
    pub fn clear_pane(&mut self, key: &str) {
        self.panes.remove(key);
    }

    /// The shared font back to the skin's own.
    pub fn clear_font(&mut self) {
        self.font.clear();
    }

    /// The dialogue box's own settings back to the skin's: its parts and
    /// overflow.
    pub fn clear_dialogue(&mut self) {
        self.name_visible = None;
        self.name_scale = None;
        self.decor_scale = None;
        self.overflow = None;
        self.overflow_auto_ms = None;
    }

    /// The skin's shared visual style back to its defaults. Component
    /// typography and display overflow are intentionally left alone.
    pub fn clear_visual_style(&mut self) {
        self.font.clear();
        self.palette = SkinPalette::default();
    }

    /// What the dialogue shows, and does with a long line, back to the
    /// skin's defaults.
    pub fn clear_display_layout(&mut self) {
        self.name_visible = None;
        self.overflow = None;
        self.overflow_auto_ms = None;
    }

    /// The sizes of the dialogue's parts back to the skin's defaults.
    pub fn clear_display_parts(&mut self) {
        self.name_scale = None;
        self.decor_scale = None;
    }

    pub fn profile(&self, base: &PreparedSkin) -> Result<SkinPersonalization, InvalidProfile> {
        let mut surfaces = BTreeMap::new();
        for (key, pane) in &self.panes {
            let surface = pane.parse().map_err(|()| InvalidProfile)?;
            if !surface.is_empty() {
                surfaces.insert(key.clone(), surface);
            }
        }
        Ok(SkinPersonalization {
            font_family: (!self.font.trim().is_empty()).then(|| self.font.trim().to_owned()),
            palette: self.palette.clone(),
            surfaces,
            params: {
                let mut values = self.params.values.clone();
                nanatype_skin::retain_valid_params(base, &mut values);
                values
            },
            name_visible: self.name_visible,
            name_scale: self.name_scale,
            decor_scale: self.decor_scale,
            overflow: self.overflow,
            overflow_auto_ms: self.overflow_auto_ms,
        })
    }
}

pub fn default_size(skin: &PreparedSkin, history: bool) -> [f32; 2] {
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
    draft_in(ui.preview, ui.chrome, id)
}

pub(super) fn draft_in(preview: PreviewStage, chrome: ChromeStage, id: &str) -> Draft {
    preview
        .skin_drafts
        .with(|map| map.get(id).cloned())
        .unwrap_or_else(|| chrome.settings.with(|s| Draft::load_with(s, id, chrome)))
}

pub fn change(ui: Stage, id: &str, f: impl FnOnce(&mut Draft)) {
    change_in(ui.preview, ui.chrome, id, f);
}

fn change_in(preview: PreviewStage, chrome: ChromeStage, id: &str, f: impl FnOnce(&mut Draft)) {
    let mut value = draft_in(preview, chrome, id);
    f(&mut value);
    preview.skin_drafts.update(|map| {
        map.insert(id.to_owned(), value);
    });
}
