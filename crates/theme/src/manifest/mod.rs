//! `skin.toml`. Every table and field has a default, so a skin only states
//! what differs from its `base`. Inheritance is a deep merge of TOML tables
//! before this schema is applied (see [`crate::load`]).

use std::collections::BTreeMap;

use nanatype_model::{PacingParams, Rgba8};
use serde::{Deserialize, Serialize};

/// The one skin schema this app reads.
pub const SKIN_SCHEMA: u32 = 5;

/// Localized display strings keyed by BCP-47 tag (`zh-CN`, `en-US`, `ja-JP`).
pub type Localized = BTreeMap<String, String>;

pub fn localized(map: &Localized, locale: &str, fallback: &str) -> String {
    map.get(locale)
        .or_else(|| {
            let lang = locale.split('-').next().unwrap_or(locale);
            map.iter()
                .find(|(k, _)| k.split('-').next() == Some(lang))
                .map(|(_, v)| v)
        })
        .or_else(|| map.get("en-US"))
        .or_else(|| map.values().next())
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}


pub mod dialogue;
pub mod history;
pub mod sounds;
mod style;

pub use dialogue::*;
pub use history::*;
pub use sounds::*;
pub use style::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub schema: u32,
    pub id: String,
    pub version: String,
    /// Oldest NanaType version that understands this skin.
    pub min_app: String,
    /// Id of the skin this one extends.
    pub base: Option<String>,
    pub name: Localized,
    pub description: Localized,
    pub author: String,
    pub license: String,
    pub preview: Option<String>,
    /// Picker categories: classic, streaming, game, retro, cute, elegant, minimal.
    pub tags: Vec<String>,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            schema: SKIN_SCHEMA,
            id: String::new(),
            version: "1.0.0".into(),
            min_app: "0.1.0".into(),
            base: None,
            name: Localized::new(),
            description: Localized::new(),
            author: String::new(),
            license: String::new(),
            preview: None,
            tags: Vec::new(),
        }
    }
}

/// Content colours and the appearance used to classify skins in the picker.
/// Operator controls use an independent application theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chrome {
    pub appearance: Appearance,
    pub accent: Rgba8,
    pub surface: Rgba8,
    pub text: Rgba8,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            appearance: Appearance::Light,
            accent: Rgba8::rgb(0, 0, 0),
            surface: Rgba8::rgb(255, 255, 255),
            text: Rgba8::rgb(0, 0, 0),
        }
    }
}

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

/// Tracks which fields of a surface-aligned section were explicitly authored in the
/// manifest so `finalize_skin` keeps inherited fields synced with `DesignSystem`
/// across param/personalization updates without clobbering explicit overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoxSurfaceAuthored {
    pub color: bool,
    pub border_color: bool,
    pub border_width: bool,
    pub inner_border_color: bool,
    pub inner_border_width: bool,
    pub radius: bool,
    pub glow: bool,
    pub glow_blur: bool,
    pub shadow: bool,
    pub frame: bool,
    pub shape_material: bool,
    pub shape_border_material: bool,
    pub shape_contour: bool,
    pub shape_gradient: bool,
    pub shape_radii: bool,
    pub shape_border_widths: bool,
    pub shape_border_style: bool,
    pub shape_shadows: bool,
    pub padding: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryPanelAuthored {
    pub color: bool,
    pub border_color: bool,
    pub border_width: bool,
    pub radius: bool,
    pub padding: bool,
    pub shape_material: bool,
    pub shape_border_material: bool,
    pub shape_contour: bool,
    pub shape_gradient: bool,
    pub shape_radii: bool,
    pub shape_border_widths: bool,
    pub shape_border_style: bool,
    pub shape_shadows: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryBubbleAuthored {
    pub color: bool,
    pub border: bool,
    pub border_width: bool,
    pub radius: bool,
    pub padding: bool,
    pub frame: bool,
    pub material: bool,
    pub contour: bool,
    pub gradient: bool,
    pub radii: bool,
    pub shadows: bool,
}

#[derive(Debug, Clone, Default, Eq)]
pub struct SurfaceAlignment {
    pub dialogue_box: BoxSurfaceAuthored,
    pub responsive_boxes: BTreeMap<String, BoxSurfaceAuthored>,
    pub history_panel: HistoryPanelAuthored,
    pub history_bubble: HistoryBubbleAuthored,
}

impl PartialEq for SurfaceAlignment {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

fn is_default_design_system(ds: &std::sync::Arc<crate::DesignSystem>) -> bool {
    **ds == crate::DesignSystem::default()
}

/// A complete, resolved skin description.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Skin {
    /// Original declaration indices after responsive visibility filtering.
    #[serde(skip)]
    pub decor_indices: Vec<usize>,
    /// The user's ornament scale, for ornaments the responsive layout sizes
    /// from the window; `None` is 1.
    #[serde(skip)]
    pub decor_scale: Option<f32>,
    /// The user's name plate scale, for a name plate the responsive layout
    /// replaces; `None` is 1.
    #[serde(skip)]
    pub name_scale: Option<f32>,
    /// The user hid the name plate: ornaments shown only with a speaker
    /// ([`DecorWhen::Speaker`]) go with it.
    #[serde(skip)]
    pub speaker_decor_hidden: bool,
    /// Declarative host processing feeding material inputs.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pipelines: BTreeMap<String, crate::PipelineSpec>,
    /// Data-bound processors per material, prepared with the GPU payload.
    #[serde(skip)]
    pub material_bindings: BTreeMap<String, std::sync::Arc<crate::MaterialBinding>>,
    pub materials: BTreeMap<String, crate::MaterialSpec>,
    #[serde(skip)]
    pub material_programs: BTreeMap<String, std::sync::Arc<crate::ShaderProgram>>,
    pub shaders: BTreeMap<String, crate::ShaderSpec>,
    #[serde(skip)]
    pub shader_programs: BTreeMap<String, std::sync::Arc<crate::ShaderProgram>>,
    pub meta: Meta,
    pub chrome: Chrome,
    pub fonts: Fonts,
    pub dialogue: Dialogue,
    pub history: History,
    pub sounds: Sounds,
    pub effects: EffectDefaults,
    pub mention: MentionSpec,
    /// User-configurable parameters (`[params.<id>]`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, crate::ParamSpec>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub param_groups: BTreeMap<String, crate::ParamGroup>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, crate::PresetSpec>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub param_checks: Vec<crate::ParamCheck>,
    /// Where `{ param = … }` placeholders stood, compiled at load.
    #[serde(skip)]
    pub param_sites: std::sync::Arc<[crate::ParamSite]>,
    /// Universal visual design system (`[design_system]`, Schema 5).
    #[serde(default, skip_serializing_if = "is_default_design_system")]
    pub design_system: std::sync::Arc<crate::DesignSystem>,
    /// True when `[design_system]` was explicitly authored by this skin (vs derived).
    #[serde(skip)]
    pub has_explicit_design_system: bool,
    /// Surface-role alignment metadata for `dialogue.box`, `history.panel`, `history.bubble`.
    #[serde(skip)]
    pub surface_alignment: SurfaceAlignment,
    /// Scene templates declared or overridden by this skin (`templates/*.vue`).
    #[serde(skip)]
    pub templates: BTreeMap<String, crate::TemplateSpec>,
    /// The param values this skin currently shows (defaults after load).
    #[serde(skip)]
    pub param_values: std::sync::Arc<BTreeMap<String, crate::Resolved>>,
    /// Skin Kit v1 configuration (`[skin.kit]`).
    #[serde(skip)]
    pub skin_kit: Option<crate::SkinKitConfig>,
    /// Parsed Skin Kit overlay spec (`[skin.kit]` imports + explicit `[components.*]` overrides).
    #[serde(skip)]
    pub kit_overlay: crate::skin_kit::SkinKitOverlay,
    /// Explicit Skin Kit component overrides (`[components.<snake_case_name>]`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<crate::KitComponent, crate::KitComponentStyle>,
    /// Resolved Skin Kit components (only explicitly imported, overridden, or inherited).
    #[serde(skip)]
    pub provided_components:
        std::sync::Arc<BTreeMap<crate::KitComponent, crate::KitComponentStyle>>,
}

impl Skin {
    pub fn effective_design_system(&self) -> &crate::DesignSystem {
        &self.design_system
    }

    pub fn has_explicit_design_system(&self) -> bool {
        self.has_explicit_design_system
    }

    pub fn design_system_mut(&mut self) -> &mut crate::DesignSystem {
        std::sync::Arc::make_mut(&mut self.design_system)
    }

    pub fn kit_component(
        &self,
        component: crate::KitComponent,
    ) -> Option<&crate::KitComponentStyle> {
        self.provided_components.get(&component)
    }

    pub fn has_kit_component(&self, component: crate::KitComponent) -> bool {
        self.provided_components.contains_key(&component)
    }

    pub fn provided_kit_components(
        &self,
    ) -> &BTreeMap<crate::KitComponent, crate::KitComponentStyle> {
        &self.provided_components
    }

    pub fn template_override(&self, template_id: &str) -> Option<&crate::TemplateSpec> {
        self.templates.get(template_id).or_else(|| {
            self.templates
                .values()
                .find(|t| t.overrides.as_deref() == Some(template_id))
        })
    }

    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut refs = Vec::new();
        if self.has_explicit_design_system {
            refs.extend(self.design_system.material_references());
        }
        for style in self.provided_components.values() {
            refs.extend(style.material_references());
        }
        for (comp, style) in &self.components {
            if !self.provided_components.contains_key(comp) {
                refs.extend(style.material_references());
            }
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

        if let Some(value) = self.history.bubble.as_ref().and_then(|b| b.material.as_deref()) {
            refs.push(("history.bubble.material", value));
        }
        for (field, value) in [
            ("dialogue.text.material", &self.dialogue.text.material),
            ("history.text.material", &self.history.text.material),
            ("history.bubble_material", &self.history.bubble_material),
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
    pub fn color(&self, c: ColorRef) -> Rgba8 {
        let d = &self.dialogue;
        match c {
            ColorRef::Rgba(c) => c,
            ColorRef::Role(ColorRole::Box) => d.box_.color,
            ColorRef::Role(ColorRole::Border) => d.box_.border_color,
            ColorRef::Role(ColorRole::Accent) => self.chrome.accent,
            ColorRef::Role(ColorRole::Text) => d.text.color,
            ColorRef::Role(ColorRole::Name) => d.nameplate.color,
            ColorRef::Role(ColorRole::NameText) => d.nameplate.text_color,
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
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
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
            ("history.bubble_frame", &self.history.bubble_frame),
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
        if self.has_explicit_design_system {
            out.extend(self.design_system.referenced_files());
        }
        if let Some(frame) = self.history.bubble.as_ref().and_then(|b| b.frame.as_ref()) {
            out.push((
                "history.bubble.frame",
                frame.image.as_str(),
                FileKind::NineSlice(frame.slice),
            ));
        }
        for tmpl in self.templates.values() {
            out.extend(tmpl.referenced_files());
        }
        for style in self.provided_components.values() {
            out.extend(style.referenced_files());
        }
        for (comp, style) in &self.components {
            if !self.provided_components.contains_key(comp) {
                out.extend(style.referenced_files());
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Shader,
    Image,
    NineSlice([u32; 4]),
    Font,
    Sound,
}
