//! Unsaved skin-editor personalization drafts and size validation.
use std::collections::BTreeMap;

use nanatype_model::{Overflow, Rgba8};
use nanatype_settings::{Settings, SkinPersonalization, SurfacePersonalization};
use nanatype_skin::PreparedSkin;
use nanatype_template::ParamSet;

use super::super::{ChromeStage, PreviewStage, Stage};

/// One component's text, as the editor's fields hold it: empty follows
/// the skin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pane {
    pub font: String,
    pub size: String,
    pub line_height: String,
    pub color: String,
}

impl Pane {
    fn from_saved(p: &SurfacePersonalization) -> Self {
        Self {
            font: p.font_family.clone().unwrap_or_default(),
            size: p.text_size.map(|v| v.to_string()).unwrap_or_default(),
            line_height: p.line_height.map(|v| v.to_string()).unwrap_or_default(),
            color: p.text_color.map(|v| v.to_hex()).unwrap_or_default(),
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

/// A skin's unsaved profile: what the skin page and the component pages
/// edit before Save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// Each component's text, by [`crate::windows::OverlayId::surface_key`].
    pub panes: BTreeMap<String, Pane>,
    /// The line the dialogue sample types.
    pub sample: String,
    pub params: ParamDraft,
    /// The name plate and ornament settings, as the profile keeps them.
    pub name_visible: Option<bool>,
    pub name_scale: Option<f32>,
    pub decor_scale: Option<f32>,
    pub name_color: Option<Rgba8>,
    pub box_color: Option<Rgba8>,
    pub accent: Option<Rgba8>,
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
            panes: p
                .surfaces
                .iter()
                .map(|(k, v)| (k.clone(), Pane::from_saved(v)))
                .collect(),
            sample: chrome.now_t("skin-edit-sample"),
            params: ParamDraft {
                values: p.params,
                raw: Default::default(),
            },
            name_visible: p.name_visible,
            name_scale: p.name_scale,
            decor_scale: p.decor_scale,
            name_color: p.name_color,
            box_color: p.box_color,
            accent: p.accent,
            overflow: p.overflow,
            overflow_auto_ms: p.overflow_auto_ms,
        }
    }

    /// Component `key`'s fields; blank ones while it has none.
    pub fn pane(&self, key: &str) -> Pane {
        self.panes.get(key).cloned().unwrap_or_default()
    }

    pub fn pane_mut(&mut self, key: &str) -> &mut Pane {
        self.panes.entry(key.to_owned()).or_default()
    }

    /// Every font the draft names.
    pub fn fonts(&self) -> Vec<&str> {
        self.panes.values().map(|p| p.font.as_str()).collect()
    }

    /// Component `key` back to the skin's own text.
    pub fn clear_pane(&mut self, key: &str) {
        self.panes.remove(key);
    }

    /// The dialogue box's own settings back to the skin's: its parts,
    /// colours and overflow.
    pub fn clear_dialogue(&mut self) {
        self.name_visible = None;
        self.name_scale = None;
        self.decor_scale = None;
        self.name_color = None;
        self.box_color = None;
        self.overflow = None;
        self.overflow_auto_ms = None;
    }

    pub fn profile(&self, base: &PreparedSkin) -> Result<SkinPersonalization, InvalidProfile> {
        let mut surfaces = BTreeMap::new();
        for (key, pane) in &self.panes {
            let p = pane.parse().map_err(|()| InvalidProfile)?;
            if !p.is_empty() {
                surfaces.insert(key.clone(), p);
            }
        }
        Ok(SkinPersonalization {
            surfaces,
            params: {
                let mut values = self.params.values.clone();
                nanatype_skin::retain_valid_params(base, &mut values);
                values
            },
            name_visible: self.name_visible,
            name_scale: self.name_scale,
            decor_scale: self.decor_scale,
            name_color: self.name_color,
            box_color: self.box_color,
            accent: self.accent,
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
        .unwrap_or_else(|| {
            chrome
                .settings
                .with_untracked(|s| Draft::load_with(s, id, chrome))
        })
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
