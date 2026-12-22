//! Stage 1 manifest parsing: [`RawSkinManifest`] with `Option` fields and a
//! zero-dependency `serde::Deserializer` unknown-key tracker covering every
//! section (including `[design_system.*]`,
//! and `[dialogue.responsive.*]`).

use std::collections::BTreeMap;
use std::fmt;

use nanatype_model::Overflow;
use nanatype_pkg::{EffectDefaults, Meta, PipelineSpec, ShaderEffect, SkinDiagnostic, Sounds};
use nanatype_template::{
    Anchor, BorderStyleSpec, ContourPreset, DecorLayer, DecorMotionSpec, Edges, FontRole,
    GradientSpec, Len, MotifPreset, MotionTokens, NineSlice, PaletteSpec, ParamCheck, ParamGroup,
    ParamSpec, PresetSpec, ShadowSpec, SpacingTokens, SurfaceRole, ThemeColor, TypographyRoles,
};
use nanatype_wgsl::{MaterialSpec, ShaderSpec};
use serde::Deserialize;
use serde::de::{
    self, DeserializeOwned, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};
use toml::{Table, Value};

use crate::manifest::{
    ContinueSpec, DecorWhen, EventPriceColor, Fonts, HistoryAlign, HistoryAvatar, HistoryChatSpec,
    HistoryEase, HistoryEntrance, HistoryEventLayout, HistoryLayout, HistoryRecede, HistoryTitle,
    MentionSpec, NameplateTypographySpec, PortraitSpec, ReplySpec, RevealSpec, SweepSpec, TailSpec,
};

// ---------------------------------------------------------------------------
// Zero-dependency serde::Deserializer unknown-key tracker over `&toml::Value`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum PathSeg {
    Key(String),
    Index(usize),
}

fn format_path(path: &[PathSeg]) -> String {
    let mut out = String::new();
    for seg in path {
        if !out.is_empty() {
            out.push('.');
        }
        match seg {
            PathSeg::Key(k) => out.push_str(k),
            PathSeg::Index(i) => out.push_str(&i.to_string()),
        }
    }
    out
}

#[derive(Debug)]
pub(crate) struct TrackedError(String);

impl fmt::Display for TrackedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TrackedError {}

impl de::Error for TrackedError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

struct TrackedValue<'a, 'b> {
    value: &'a Value,
    path: &'b mut Vec<PathSeg>,
    ignored: &'b mut Vec<String>,
}

impl<'de, 'a, 'b> de::Deserializer<'de> for TrackedValue<'a, 'b> {
    type Error = TrackedError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.value {
            Value::Boolean(b) => visitor.visit_bool(*b),
            Value::Integer(i) => visitor.visit_i64(*i),
            Value::Float(f) => visitor.visit_f64(*f),
            Value::String(s) => visitor.visit_str(s),
            Value::Datetime(dt) => visitor.visit_str(&dt.to_string()),
            Value::Array(arr) => visitor.visit_seq(TrackedSeq {
                items: arr,
                index: 0,
                path: self.path,
                ignored: self.ignored,
            }),
            Value::Table(tbl) => visitor.visit_map(TrackedMap {
                iter: tbl.iter(),
                pending_value: None,
                pending_key: None,
                path: self.path,
                ignored: self.ignored,
            }),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        match self.value {
            Value::String(s) => visitor.visit_enum(s.as_str().into_deserializer()),
            Value::Table(tbl) => {
                if tbl.len() != 1 {
                    return Err(de::Error::custom(format!(
                        "expected single-key table for enum at `{}`",
                        format_path(self.path)
                    )));
                }
                let (key, val) = tbl.iter().next().unwrap();
                visitor.visit_enum(TrackedEnum {
                    key,
                    val,
                    path: self.path,
                    ignored: self.ignored,
                })
            }
            other => Err(de::Error::custom(format!(
                "expected string or table for enum at `{}`, found {}",
                format_path(self.path),
                other.type_str()
            ))),
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if !self.path.is_empty() {
            self.ignored.push(format_path(self.path));
        }
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct identifier
    }
}

struct TrackedSeq<'a, 'b> {
    items: &'a [Value],
    index: usize,
    path: &'b mut Vec<PathSeg>,
    ignored: &'b mut Vec<String>,
}

impl<'de, 'a, 'b> SeqAccess<'de> for TrackedSeq<'a, 'b> {
    type Error = TrackedError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        let Some(item) = self.items.get(self.index) else {
            return Ok(None);
        };
        let idx = self.index;
        self.index += 1;
        self.path.push(PathSeg::Index(idx));
        let res = seed.deserialize(TrackedValue {
            value: item,
            path: self.path,
            ignored: self.ignored,
        });
        self.path.pop();
        res.map(Some)
    }
}

struct TrackedMap<'a, 'b> {
    iter: toml::map::Iter<'a, String, Value>,
    pending_key: Option<&'a str>,
    pending_value: Option<&'a Value>,
    path: &'b mut Vec<PathSeg>,
    ignored: &'b mut Vec<String>,
}

impl<'de, 'a, 'b> MapAccess<'de> for TrackedMap<'a, 'b> {
    type Error = TrackedError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some((key, val)) = self.iter.next() else {
            return Ok(None);
        };
        self.pending_key = Some(key.as_str());
        self.pending_value = Some(val);
        seed.deserialize(key.as_str().into_deserializer()).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        let key = self.pending_key.take().expect("value without key");
        let val = self.pending_value.take().expect("value without key");
        self.path.push(PathSeg::Key(key.to_owned()));
        let res = seed.deserialize(TrackedValue {
            value: val,
            path: self.path,
            ignored: self.ignored,
        });
        self.path.pop();
        res
    }
}

struct TrackedEnum<'a, 'b> {
    key: &'a str,
    val: &'a Value,
    path: &'b mut Vec<PathSeg>,
    ignored: &'b mut Vec<String>,
}

impl<'de, 'a, 'b> EnumAccess<'de> for TrackedEnum<'a, 'b> {
    type Error = TrackedError;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), Self::Error> {
        let v = seed.deserialize(self.key.into_deserializer())?;
        Ok((v, self))
    }
}

impl<'de, 'a, 'b> VariantAccess<'de> for TrackedEnum<'a, 'b> {
    type Error = TrackedError;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<T::Value, Self::Error> {
        self.path.push(PathSeg::Key(self.key.to_owned()));
        let res = seed.deserialize(TrackedValue {
            value: self.val,
            path: self.path,
            ignored: self.ignored,
        });
        self.path.pop();
        res
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.path.push(PathSeg::Key(self.key.to_owned()));
        let res = de::Deserializer::deserialize_seq(
            TrackedValue {
                value: self.val,
                path: self.path,
                ignored: self.ignored,
            },
            visitor,
        );
        self.path.pop();
        res
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.path.push(PathSeg::Key(self.key.to_owned()));
        let res = de::Deserializer::deserialize_map(
            TrackedValue {
                value: self.val,
                path: self.path,
                ignored: self.ignored,
            },
            visitor,
        );
        self.path.pop();
        res
    }
}

/// Deserialize `table` into `T`, returning every unknown dotted key path ignored
/// during deserialization.
pub(crate) fn deserialize_tracking_unknown<T: DeserializeOwned>(
    table: &Table,
) -> Result<(T, Vec<String>), String> {
    let val = Value::Table(table.clone());
    let mut path = Vec::new();
    let mut ignored = Vec::new();
    let parsed = T::deserialize(TrackedValue {
        value: &val,
        path: &mut path,
        ignored: &mut ignored,
    })
    .map_err(|e| {
        if path.is_empty() {
            e.0
        } else {
            format!("`{}`: {}", format_path(&path), e.0)
        }
    })?;
    Ok((parsed, ignored))
}

/// Tables and fields that said how a skin looks before it had a stylesheet.
const STYLESHEET_KEYS: &[&str] = &[
    "skin",
    "components",
    "dialogue.box",
    "dialogue.decor",
    "dialogue.padding",
    "dialogue.shader_effects",
    "dialogue.text",
    "history.bubble",
    "history.decor",
    "history.gap",
    "history.margin",
    "history.name_color",
    "history.name_plate",
    "history.name_size",
    "history.name_stroke",
    "history.name_weight",
    "history.padding",
    "history.panel",
    "history.row_padding",
    "history.separator",
    "history.text",
    "history.time_color",
    "history.time_size",
];

/// Tables that stayed, with the fields that left them.
const STYLESHEET_FIELDS: &[(&str, &[&str])] = &[
    ("dialogue.continue", &["color", "size"]),
    (
        "dialogue.nameplate",
        &["padding", "size", "stroke", "text_color", "text_shadow"],
    ),
    ("dialogue.portrait", &["offset", "radius", "size"]),
    ("dialogue.reply", &["color", "opacity", "size"]),
    (
        "history.avatar",
        &["color", "radius", "ring_color", "ring_width", "size"],
    ),
    (
        "history.event",
        &["icon_color", "name_color", "padding", "text_color"],
    ),
    ("history.reply", &["color", "opacity", "size"]),
    (
        "history.title",
        &["background", "color", "height", "padding", "size", "weight"],
    ),
];

/// The paint of a surface, which these of the tables above had as well.
const SURFACE_TABLES: &[&str] = &["dialogue.nameplate", "history.event"];
const SURFACE_FIELDS: &[&str] = &[
    "border_color",
    "border_material",
    "border_style",
    "border_width",
    "border_widths",
    "color",
    "contour",
    "frame",
    "gradient",
    "material",
    "radii",
    "radius",
    "shadows",
    "surface",
];

fn is_stylesheet_key(path: &str) -> bool {
    // A responsive layout and a kind of event had the fields of the table they
    // change.
    let parts: Vec<&str> = match path.split('.').collect::<Vec<_>>().as_slice() {
        ["dialogue", "responsive", "rules", _, "layout", rest @ ..]
        | ["dialogue", "responsive", _, rest @ ..] => [&["dialogue"], rest].concat(),
        [
            "history",
            "event",
            "gift" | "super_chat" | "member",
            rest @ ..,
        ] => [&["history", "event"], rest].concat(),
        parts => parts.to_vec(),
    };
    if STYLESHEET_KEYS.iter().any(|key| {
        key.split('.')
            .eq(parts.iter().copied().take(key.split('.').count()))
    }) {
        return true;
    }
    let [section, table, field, ..] = parts.as_slice() else {
        return false;
    };
    let table = format!("{section}.{table}");
    STYLESHEET_FIELDS
        .iter()
        .any(|(name, fields)| *name == table && fields.contains(field))
        || SURFACE_TABLES.contains(&table.as_str()) && SURFACE_FIELDS.contains(field)
}

/// Validate a merged raw `skin.toml` table against [`RawSkinManifest`]. A key
/// nothing reads is a warning; one whose look moved to the stylesheet is an
/// error, since ignoring it would draw another skin than the author's.
pub(crate) fn parse_raw_manifest(
    table: &Table,
    diagnostics: &mut Vec<SkinDiagnostic>,
) -> Result<RawSkinManifest, String> {
    let (raw, unknown) = deserialize_tracking_unknown::<RawSkinManifest>(table)?;
    for path in unknown {
        diagnostics.push(if is_stylesheet_key(&path) {
            SkinDiagnostic::error(
                path,
                format!("this look is written in `{}` now", crate::SKIN_STYLE_FILE),
            )
        } else {
            SkinDiagnostic::warning(path, "unknown field is ignored")
        });
    }
    Ok(raw)
}

// ---------------------------------------------------------------------------
// Stage 1 Option-based RawSkinManifest (flatten-free schema mirror so every
// unknown key is intercepted via `deserialize_ignored_any` — serde's
// `#[serde(flatten)]` buffers fields and bypasses `deserialize_ignored_any`).
// ---------------------------------------------------------------------------

pub use schema::RawSkinManifest;

#[allow(dead_code)]
mod schema {
    use super::*;

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawSkinManifest {
        pub meta: Option<Meta>,
        pub fonts: Option<Fonts>,
        pub dialogue: Option<RawDialogue>,
        pub history: Option<RawHistory>,
        pub sounds: Option<Sounds>,
        pub effects: Option<EffectDefaults>,
        pub mention: Option<MentionSpec>,
        pub pipelines: Option<BTreeMap<String, PipelineSpec>>,
        pub materials: Option<BTreeMap<String, MaterialSpec>>,
        pub shaders: Option<BTreeMap<String, ShaderSpec>>,
        pub params: Option<BTreeMap<String, ParamSpec>>,
        pub param_groups: Option<BTreeMap<String, ParamGroup>>,
        pub presets: Option<BTreeMap<String, PresetSpec>>,
        pub param_checks: Option<Vec<ParamCheck>>,
        pub design_system: Option<RawDesignSystem>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawNameplateSpec {
        pub visible: Option<bool>,
        pub offset: Option<[f32; 2]>,
        pub typography: Option<NameplateTypographySpec>,
        pub anchor: Option<Anchor>,
        pub rotate: Option<f32>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawDecorSpec {
        pub aspect_ratio: Option<f32>,
        pub max_fraction: Option<[f32; 2]>,
        pub min_window: Option<[f32; 2]>,
        pub shader: Option<String>,
        pub image: Option<String>,
        pub motif: Option<MotifPreset>,
        pub layer: Option<DecorLayer>,
        pub anchor: Option<Anchor>,
        pub offset: Option<[f32; 2]>,
        pub size: Option<[Len; 2]>,
        pub inset: Option<Edges>,
        pub color: Option<ThemeColor>,
        pub radius: Option<f32>,
        pub border_color: Option<ThemeColor>,
        pub border_width: Option<f32>,
        pub polygon: Option<Vec<[f32; 2]>>,
        pub rotate: Option<f32>,
        pub opacity: Option<f32>,
        pub text: Option<String>,
        pub text_color: Option<ThemeColor>,
        pub text_size: Option<f32>,
        pub font: Option<FontRole>,
        pub when: Option<DecorWhen>,
        pub motion: Option<DecorMotionSpec>,
        pub material: Option<String>,
        pub border_material: Option<String>,
        pub contour: Option<ContourPreset>,
        pub gradient: Option<GradientSpec>,
        pub radii: Option<[f32; 4]>,
        pub border_widths: Option<[f32; 4]>,
        pub border_style: Option<BorderStyleSpec>,
        pub shadows: Option<Vec<ShadowSpec>>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawDialogueLayout {
        pub nameplate: Option<RawNameplateSpec>,
        pub portrait: Option<PortraitSpec>,
        #[serde(rename = "continue")]
        pub continue_: Option<ContinueSpec>,
        pub unset: Option<Vec<String>>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawDialogueLayoutRule {
        pub max_width: Option<f32>,
        pub max_height: Option<f32>,
        pub portrait: Option<bool>,
        pub layout: Option<RawDialogueLayout>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawResponsiveDialogue {
        pub landscape: Option<RawDialogueLayout>,
        pub portrait: Option<RawDialogueLayout>,
        pub single_line: Option<RawDialogueLayout>,
        pub rules: Option<Vec<RawDialogueLayoutRule>>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawDialogue {
        pub responsive: Option<RawResponsiveDialogue>,
        pub region: Option<[f32; 2]>,
        pub overscan: Option<f32>,
        pub nameplate: Option<RawNameplateSpec>,
        pub portrait: Option<PortraitSpec>,
        #[serde(rename = "continue")]
        pub continue_: Option<ContinueSpec>,
        pub reveal: Option<RevealSpec>,
        pub overflow: Option<Overflow>,
        pub overflow_auto_ms: Option<u32>,
        pub background: Option<String>,
        pub tail: Option<TailSpec>,
        pub reply: Option<ReplySpec>,
        pub sweep: Option<SweepSpec>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawHistoryEventStyle {
        pub layout: Option<HistoryEventLayout>,
        pub icon: Option<String>,
        pub price_color: Option<EventPriceColor>,
        pub opacity: Option<f32>,
        pub text_scale: Option<f32>,
        pub badge: Option<bool>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawHistoryEvents {
        pub gift: Option<Box<RawHistoryEventStyle>>,
        pub super_chat: Option<Box<RawHistoryEventStyle>>,
        pub member: Option<Box<RawHistoryEventStyle>>,
        pub layout: Option<HistoryEventLayout>,
        pub icon: Option<String>,
        pub price_color: Option<EventPriceColor>,
        pub opacity: Option<f32>,
        pub text_scale: Option<f32>,
        pub badge: Option<bool>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawHistory {
        pub group_speakers: Option<bool>,
        pub column_inset: Option<f32>,
        pub width: Option<f32>,
        pub height: Option<f32>,
        pub avatar: Option<HistoryAvatar>,
        pub entrance: Option<HistoryEntrance>,
        pub entrance_ms: Option<u16>,
        pub entrance_ease: Option<HistoryEase>,
        pub layout: Option<HistoryLayout>,
        pub name_width: Option<f32>,
        pub time_seconds: Option<bool>,
        pub title: Option<HistoryTitle>,
        pub hide_latest: Option<bool>,
        pub chat: Option<HistoryChatSpec>,
        pub event: Option<RawHistoryEvents>,
        pub reply: Option<ReplySpec>,
        pub name_format: Option<String>,
        pub align: Option<HistoryAlign>,
        pub recede: Option<HistoryRecede>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawSurfaceSpec {
        pub inherits: Option<SurfaceRole>,
        pub color: Option<ThemeColor>,
        pub border_color: Option<ThemeColor>,
        pub border_width: Option<f32>,
        pub radius: Option<f32>,
        pub padding: Option<Edges>,
        pub frame: Option<NineSlice>,
        pub shader_effects: Option<Vec<ShaderEffect>>,
        pub decor: Option<Vec<RawDecorSpec>>,
        pub material: Option<String>,
        pub border_material: Option<String>,
        pub contour: Option<ContourPreset>,
        pub gradient: Option<GradientSpec>,
        pub radii: Option<[f32; 4]>,
        pub border_widths: Option<[f32; 4]>,
        pub border_style: Option<BorderStyleSpec>,
        pub shadows: Option<Vec<ShadowSpec>>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawSurfaceRoles {
        pub primary: Option<RawSurfaceSpec>,
        pub card: Option<RawSurfaceSpec>,
        pub pill: Option<RawSurfaceSpec>,
        pub panel: Option<RawSurfaceSpec>,
        pub track: Option<RawSurfaceSpec>,
        pub fill: Option<RawSurfaceSpec>,
        pub custom: Option<BTreeMap<String, RawSurfaceSpec>>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    pub struct RawDesignSystem {
        pub palette: Option<PaletteSpec>,
        pub typography: Option<TypographyRoles>,
        pub surfaces: Option<RawSurfaceRoles>,
        pub spacing: Option<SpacingTokens>,
        pub motion: Option<MotionTokens>,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guard against silent schema drift between `Skin` (`manifest.rs`) and
    /// the flatten-free `RawSkinManifest` unknown-key mirror (`raw.rs`).
    #[test]
    fn raw_skin_manifest_covers_every_default_skin_field() {
        let skin = crate::manifest::Skin::default();
        let val = Value::try_from(&skin).expect("serialize default Skin to toml::Value");
        let table = match val {
            Value::Table(t) => t,
            other => panic!("expected toml::Table, got {other:?}"),
        };
        let (_raw, unknown) = deserialize_tracking_unknown::<RawSkinManifest>(&table)
            .expect("RawSkinManifest must deserialize every default Skin field");
        assert!(
            unknown.is_empty(),
            "RawSkinManifest is missing Skin fields (reported as unknown): {unknown:?}"
        );
    }
}
