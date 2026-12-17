//! Unsaved skin-editor personalization drafts and size validation.
use nanatype_model::Rgba8;
use nanatype_settings::{Settings, SkinPersonalization, SurfacePersonalization};
use nanatype_skin::PreparedSkin;
use nanatype_template::ParamSet;

use super::super::{ChromeStage, PreviewStage, Stage};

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

    pub fn profile(&self, base: &PreparedSkin) -> Result<SkinPersonalization, InvalidProfile> {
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
