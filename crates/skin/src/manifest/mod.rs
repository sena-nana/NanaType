//! `skin.toml`. Pure serializable skin manifest data (Schema 6).
//!
//! Runtime-loaded state (`shader_programs`, `material_programs`, `templates`,
//! `provided_components`, `param_sites`, `param_values`, etc.) lives on
//! [`crate::PreparedSkin`], keeping [`Skin`] free of `#[serde(skip)]` runtime bags.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::{PacingParams, Rgba8};
use serde::{Deserialize, Serialize};

pub mod dialogue;
pub mod history;
pub mod sounds {
    pub use nanatype_pkg::sounds::*;
}

pub use dialogue::*;
pub use history::*;
pub use nanatype_pkg::sounds::{EffectDefaults, KeystrokeSounds, Sounds, TypingSound};
pub use nanatype_pkg::{Localized, Meta, SKIN_SCHEMA, localized};
pub use nanatype_template::style::*;

/// A font role: a packaged file and/or system families, tried in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSpec {
    pub file: Option<String>,
    pub families: Vec<String>,
    pub weight: u16,
}

impl FontSpec {
    /// The system sans stack for a BCP-47 language tag: Japanese text needs
    /// Japanese faces first or Han characters take Chinese glyph shapes.
    pub fn locale_families(tag: &str) -> Vec<String> {
        let names: &[&str] = if tag.get(..2).is_some_and(|l| l.eq_ignore_ascii_case("ja")) {
            &["Yu Gothic UI", "Meiryo UI", "Hiragino Sans", "Noto Sans JP"]
        } else {
            &["Microsoft YaHei UI", "PingFang SC", "Noto Sans SC"]
        };
        names.iter().map(|n| (*n).into()).collect()
    }

    /// Whether this role still has the unmodified default stack, that is,
    /// the skin names no fonts of its own for it.
    pub fn is_default_stack(&self) -> bool {
        self.file.is_none() && self.families == Self::locale_families("zh")
    }
}

impl Default for FontSpec {
    fn default() -> Self {
        Self {
            file: None,
            families: Self::locale_families("zh"),
            weight: 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fonts {
    pub body: FontSpec,
    pub name: FontSpec,
    pub accent: FontSpec,
    /// Optional default Latin face; explicit authored fonts take precedence.
    pub latin: Option<FontSpec>,
}

impl Default for Fonts {
    /// Names are semibold unless a skin says otherwise; the name plate uses
    /// the weight as given, so a skin can ask for a regular name.
    fn default() -> Self {
        Self {
            body: FontSpec::default(),
            name: FontSpec {
                weight: 600,
                ..FontSpec::default()
            },
            accent: FontSpec::default(),
            latin: None,
        }
    }
}

impl Fonts {
    pub fn role(&self, role: FontRole) -> &FontSpec {
        match role {
            FontRole::Body => &self.body,
            FontRole::Name => &self.name,
            FontRole::Accent => &self.accent,
        }
    }

    /// Body, name and accent.
    pub fn roles_mut(&mut self) -> [&mut FontSpec; 3] {
        [&mut self.body, &mut self.name, &mut self.accent]
    }
}

fn is_default_design_system(ds: &Arc<crate::DesignSystem>) -> bool {
    **ds == crate::DesignSystem::default()
}

/// Pure serializable Schema 6 skin manifest data.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Skin {
    pub meta: Meta,
    pub fonts: Fonts,
    pub dialogue: Dialogue,
    pub history: History,
    pub sounds: Sounds,
    pub effects: EffectDefaults,
    pub mention: MentionSpec,
    /// Declarative host processing feeding material inputs.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pipelines: BTreeMap<String, crate::PipelineSpec>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, crate::MaterialSpec>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub shaders: BTreeMap<String, crate::ShaderSpec>,
    /// User-configurable parameters (`[params.<id>]`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, crate::ParamSpec>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub param_groups: BTreeMap<String, crate::ParamGroup>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, crate::PresetSpec>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub param_checks: Vec<crate::ParamCheck>,
    /// Universal visual design system (`[design_system]`).
    #[serde(default, skip_serializing_if = "is_default_design_system")]
    pub design_system: Arc<crate::DesignSystem>,
    /// Skin Kit v1 configuration (`[skin.kit]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin_kit: Option<crate::SkinKitConfig>,
    /// Explicit Skin Kit component overrides (`[components.<snake_case_name>]`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<crate::KitComponent, crate::KitComponentStyle>,
}

impl Skin {
    pub fn effective_design_system(&self) -> &crate::DesignSystem {
        &self.design_system
    }

    pub fn palette(&self) -> &crate::PaletteSpec {
        &self.design_system.palette
    }

    pub fn design_system_mut(&mut self) -> &mut crate::DesignSystem {
        Arc::make_mut(&mut self.design_system)
    }

    pub fn material_references(&self, include_design_system: bool) -> Vec<(&'static str, &str)> {
        let mut refs = Vec::new();
        if include_design_system {
            refs.extend(self.design_system.material_references());
        }
        for style in self.components.values() {
            refs.extend(style.material_references());
        }
        if let Some(name) = &self.dialogue.reveal.entrance.material {
            refs.push(("dialogue.reveal.entrance.material", name.as_str()));
        }
        if let Some(name) = self
            .dialogue
            .reveal
            .exit
            .as_ref()
            .and_then(|e| e.material.as_ref())
        {
            refs.push(("dialogue.reveal.exit.material", name.as_str()));
        }
        for (field, value) in [
            ("dialogue.text.material", &self.dialogue.text.material),
            ("history.text.material", &self.history.text.material),
        ] {
            if let Some(value) = value {
                refs.push((field, value.as_str()));
            }
        }
        let shapes = std::iter::once((
            "dialogue.box.material",
            "dialogue.box.border_material",
            &self.dialogue.box_.shape,
        ))
        .chain(std::iter::once((
            "dialogue.nameplate.material",
            "dialogue.nameplate.border_material",
            &self.dialogue.nameplate.shape,
        )))
        .chain(std::iter::once((
            "history.bubble.material",
            "history.bubble.border_material",
            &self.history.bubble.shape,
        )))
        .chain(self.dialogue.decor.iter().map(|d| {
            (
                "dialogue.decor.material",
                "dialogue.decor.border_material",
                &d.shape,
            )
        }))
        .chain(self.history.decor.iter().map(|d| {
            (
                "history.decor.material",
                "history.decor.border_material",
                &d.shape,
            )
        }))
        .chain(self.history.name_plate.iter().map(|p| {
            (
                "history.name_plate.material",
                "history.name_plate.border_material",
                &p.shape,
            )
        }))
        .chain(self.history.panel.iter().map(|p| {
            (
                "history.panel.material",
                "history.panel.border_material",
                &p.shape,
            )
        }))
        .chain(
            self.history
                .event
                .iter()
                .flat_map(HistoryEvents::styles)
                .map(|(_, style)| {
                    (
                        "history.event.material",
                        "history.event.border_material",
                        &style.shape,
                    )
                }),
        );
        for (fill, border, shape) in shapes {
            if let Some(value) = &shape.material {
                refs.push((fill, value.as_str()));
            }
            if let Some(value) = &shape.border_material {
                refs.push((border, value.as_str()));
            }
        }
        if let Some(responsive) = &self.dialogue.responsive {
            for layout in responsive.layouts() {
                let shapes = layout
                    .box_
                    .iter()
                    .map(|v| &v.shape)
                    .chain(layout.nameplate.iter().map(|v| &v.shape))
                    .chain(layout.decor.iter().flatten().map(|v| &v.shape));
                for shape in shapes {
                    if let Some(v) = &shape.material {
                        refs.push(("dialogue.responsive.material", v.as_str()));
                    }
                    if let Some(v) = &shape.border_material {
                        refs.push(("dialogue.responsive.border_material", v.as_str()));
                    }
                }
            }
        }
        refs
    }

    /// Full authored dialogue artwork, either a static plate or a live effect.
    pub fn has_dialogue_artwork(&self) -> bool {
        self.dialogue.has_artwork()
    }

    pub fn display_name(&self, locale: &str) -> String {
        localized(&self.meta.name, locale, &self.meta.id)
    }

    pub fn description(&self, locale: &str) -> String {
        localized(&self.meta.description, locale, "")
    }

    /// The concrete colour of `c` in this skin.
    pub fn color(&self, c: ThemeColor) -> Rgba8 {
        let d = &self.dialogue;
        match c {
            ThemeColor::Rgba(c) => c,
            ThemeColor::Surface => {
                if d.box_.color.a > 0 {
                    d.box_.color
                } else {
                    self.design_system.palette.surface
                }
            }
            ThemeColor::Border => {
                if d.box_.border_color.a > 0 {
                    d.box_.border_color
                } else {
                    self.design_system.palette.border
                }
            }
            ThemeColor::Accent => self.design_system.palette.accent,
            ThemeColor::Text => d.text.color,
            ThemeColor::Name => d.nameplate.color,
            ThemeColor::NameText => d.nameplate.text_color,
            other => self.design_system.resolve_color_with_dynamic(
                other,
                None,
                Some((d.nameplate.color, d.nameplate.text_color)),
            ),
        }
    }

    /// Pacing from the skin's reveal table and the user's speed settings.
    pub fn pacing(&self, speed_scale: f32, punctuation_pauses: bool, typing: bool) -> PacingParams {
        let r = &self.dialogue.reveal;
        PacingParams {
            base_ms: r.base_ms,
            cjk_factor: r.cjk_factor,
            space_ms: r.space_ms,
            punct: r.punct,
            punctuation_pauses,
            speed_scale,
            typing,
        }
    }

    /// Every packaged file the manifest refers to, with the field that names it.
    pub fn referenced_files(
        &self,
        include_design_system: bool,
    ) -> Vec<(&'static str, &str, FileKind)> {
        let mut out: Vec<(&'static str, &str, FileKind)> = Vec::new();
        for spec in self.materials.values().take(16) {
            out.push(("materials.source", &spec.source, FileKind::Shader));
            for path in spec.textures.iter().take(2).filter_map(|t| t.image()) {
                out.push(("materials.textures", path, FileKind::Image));
            }
        }
        for spec in self.shaders.values().take(16) {
            out.push(("shaders.source", &spec.source, FileKind::Shader));
            for path in spec.textures.iter().take(2) {
                out.push(("shaders.textures", path, FileKind::Image));
            }
        }
        for (field, path) in [
            ("meta.preview", &self.meta.preview),
            ("dialogue.background", &self.dialogue.background),
            ("dialogue.portrait.image", &self.dialogue.portrait.image),
            ("dialogue.continue.image", &self.dialogue.continue_.image),
        ] {
            if let Some(p) = path {
                out.push((field, p.as_str(), FileKind::Image));
            }
        }
        for (field, slice) in [
            ("dialogue.box.frame", &self.dialogue.box_.frame),
            ("dialogue.nameplate.frame", &self.dialogue.nameplate.frame),
            ("history.bubble.frame", &self.history.bubble.frame),
        ] {
            if let Some(s) = slice {
                out.push((field, s.image.as_str(), FileKind::NineSlice(s.slice)));
            }
        }
        for (field, decor) in [
            ("dialogue.decor.image", &self.dialogue.decor),
            ("history.decor.image", &self.history.decor),
        ] {
            for d in decor {
                if let Some(image) = &d.image {
                    out.push((field, image.as_str(), FileKind::Image));
                }
            }
        }
        for path in self.dialogue.portrait.variants.values() {
            out.push(("dialogue.portrait.variants", path.as_str(), FileKind::Image));
        }
        if let Some(responsive) = &self.dialogue.responsive {
            for layout in responsive.layouts() {
                for p in layout.portrait.iter().flat_map(|p| p.variants.values()) {
                    out.push(("dialogue.responsive.portrait.variants", p, FileKind::Image));
                }
                for decor in layout.decor.iter().flatten() {
                    if let Some(image) = &decor.image {
                        out.push(("dialogue.responsive.decor.image", image, FileKind::Image));
                    }
                }
                for frame in [
                    layout.box_.as_ref().and_then(|v| v.frame.as_ref()),
                    layout.nameplate.as_ref().and_then(|v| v.frame.as_ref()),
                ]
                .into_iter()
                .flatten()
                {
                    out.push((
                        "dialogue.responsive.frame",
                        &frame.image,
                        FileKind::NineSlice(frame.slice),
                    ));
                }
                for image in [
                    layout.portrait.as_ref().and_then(|v| v.image.as_ref()),
                    layout.continue_.as_ref().and_then(|v| v.image.as_ref()),
                ]
                .into_iter()
                .flatten()
                {
                    out.push(("dialogue.responsive.image", image, FileKind::Image));
                }
            }
        }
        for (field, font) in [
            ("fonts.body.file", &self.fonts.body),
            ("fonts.name.file", &self.fonts.name),
            ("fonts.accent.file", &self.fonts.accent),
        ] {
            if let Some(f) = &font.file {
                out.push((field, f.as_str(), FileKind::Font));
            }
        }
        if let Some(f) = self.fonts.latin.as_ref().and_then(|f| f.file.as_deref()) {
            out.push(("fonts.latin.file", f, FileKind::Font));
        }
        for f in &self.sounds.typing.files {
            out.push(("sounds.typing.files", f.as_str(), FileKind::Sound));
        }
        for f in &self.sounds.keys.files {
            out.push(("sounds.keys.files", f.as_str(), FileKind::Sound));
        }
        for (field, s) in [
            ("sounds.keys.enter", &self.sounds.keys.enter),
            ("sounds.keys.backspace", &self.sounds.keys.backspace),
            ("sounds.open", &self.sounds.open),
            ("sounds.advance", &self.sounds.advance),
        ] {
            if let Some(s) = s {
                out.push((field, s.as_str(), FileKind::Sound));
            }
        }
        for s in self.sounds.se.values() {
            out.push(("sounds.se", s.as_str(), FileKind::Sound));
        }
        if include_design_system {
            out.extend(self.design_system.referenced_files());
        }
        for style in self.components.values() {
            out.extend(style.referenced_files());
        }
        out
    }
}
