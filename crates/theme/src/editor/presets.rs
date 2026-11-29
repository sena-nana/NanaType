//! Curated, sandbox-validated WGSL shader effect and material filter templates.

use super::{
    PropertyValue, error, literal, manifest_doc_of_skin, parse_document, set_declaration, set_kept,
    upsert_entry_table,
};
use crate::{FileError, MANIFEST, PackageProject, ShaderTarget};
use toml_edit::{Array, InlineTable, Item, Table, Value};

/// A curated WGSL box effect template under `effects/<id>.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetEffectSpec {
    pub id: &'static str,
    pub default_target: ShaderTarget,
    pub animated: bool,
    pub static_fallback: bool,
    pub period_s: f32,
    pub intensity: f32,
    pub wgsl: &'static str,
}

/// Target surface category for a curated WGSL material template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetMaterialKind {
    Surface,
    Text,
    Reveal,
}

/// A curated WGSL material template under `materials/<id>.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetMaterialSpec {
    pub id: &'static str,
    pub kind: PresetMaterialKind,
    pub params: &'static [f32],
    pub wgsl: &'static str,
}

pub const PRESET_EFFECTS: &[PresetEffectSpec] = &[
    PresetEffectSpec {
        id: "sparkle_particles",
        default_target: ShaderTarget::Background,
        animated: true,
        static_fallback: true,
        period_s: 10.0,
        intensity: 0.25,
        wgsl: r#"// Soft drifting starlight particles tinted by the skin accent.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = particles(i.uv, i.phase, i.seed);
    let edge = smoothstep(0.0, 0.14, min(min(i.uv.x, 1.0 - i.uv.x), min(i.uv.y, 1.0 - i.uv.y)));
    let col = mix(i.accent.rgb, vec3<f32>(1.0), 0.35);
    return vec4<f32>(col, p * edge * 0.75);
}
"#,
    },
    PresetEffectSpec {
        id: "breathing_glow",
        default_target: ShaderTarget::Border,
        animated: true,
        static_fallback: true,
        period_s: 4.5,
        intensity: 0.35,
        wgsl: r#"// Gentle breathing perimeter glow following the skin accent colour.
fn effect(i: EffectInput) -> vec4<f32> {
    let edge_dist = min(min(i.uv.x, 1.0 - i.uv.x), min(i.uv.y, 1.0 - i.uv.y));
    let rim = 1.0 - smoothstep(0.0, 0.12, edge_dist);
    let pulse = 0.55 + 0.45 * sin(i.phase * 6.2831853);
    let col = mix(i.accent.rgb, i.border.rgb, 0.25);
    return vec4<f32>(col, rim * pulse * 0.7);
}
"#,
    },
    PresetEffectSpec {
        id: "scanline_crt",
        default_target: ShaderTarget::Background,
        animated: true,
        static_fallback: true,
        period_s: 6.0,
        intensity: 0.22,
        wgsl: r#"// Subtle CRT horizontal scanlines with a slow rolling phosphor band.
fn effect(i: EffectInput) -> vec4<f32> {
    let px_y = i.uv.y * i.size.y;
    let lines = 0.5 + 0.5 * sin(px_y * 1.5707963);
    let band_dist = abs(fract(i.uv.y - i.phase) - 0.5);
    let band = 1.0 - smoothstep(0.0, 0.18, band_dist);
    let col = mix(i.accent.rgb, vec3<f32>(0.9, 1.0, 0.95), 0.2);
    let alpha = (0.18 * (1.0 - lines) + 0.22 * band) * 0.8;
    return vec4<f32>(col, alpha);
}
"#,
    },
    PresetEffectSpec {
        id: "hologram_shimmer",
        default_target: ShaderTarget::Background,
        animated: true,
        static_fallback: true,
        period_s: 6.0,
        intensity: 0.22,
        wgsl: r#"// Diagonal iridescent prism sweep across the dialogue surface.
fn effect(i: EffectInput) -> vec4<f32> {
    let diag = i.uv.x * 0.75 + i.uv.y * 0.45;
    let wave = 0.5 + 0.5 * sin((diag - i.phase) * 6.2831853 * 2.0);
    let band = pow(wave, 3.0);
    let tint_a = i.accent.rgb;
    let tint_b = vec3<f32>(0.65, 0.88, 1.0);
    let col = mix(tint_a, tint_b, 0.5 + 0.5 * sin((diag + i.phase) * 6.2831853));
    return vec4<f32>(col, band * 0.45);
}
"#,
    },
    PresetEffectSpec {
        id: "sakura_drift",
        default_target: ShaderTarget::Background,
        animated: true,
        static_fallback: true,
        period_s: 9.0,
        intensity: 0.25,
        wgsl: r#"// Soft drifting petal bokeh highlights in warm spring tones.
fn effect(i: EffectInput) -> vec4<f32> {
    let shift = vec2<f32>(i.phase, i.phase * 0.5);
    let u = fract(i.uv * vec2<f32>(3.0, 2.0) - shift);
    let d1 = length(u - vec2<f32>(0.32, 0.42));
    let d2 = length(u - vec2<f32>(0.74, 0.72));
    let b1 = 1.0 - smoothstep(0.06, 0.20, d1);
    let b2 = 1.0 - smoothstep(0.05, 0.17, d2);
    let petal = mix(vec3<f32>(0.98, 0.74, 0.83), i.accent.rgb, 0.25);
    return vec4<f32>(petal, clamp(b1 * 0.45 + b2 * 0.35, 0.0, 0.65));
}
"#,
    },
    PresetEffectSpec {
        id: "soft_vignette",
        default_target: ShaderTarget::Background,
        animated: false,
        static_fallback: true,
        period_s: 8.0,
        intensity: 0.28,
        wgsl: r#"// Static soft corner vignette and subtle inner sheen.
fn effect(i: EffectInput) -> vec4<f32> {
    let centered = (i.uv - vec2<f32>(0.5)) * 2.0;
    let radial = clamp(dot(centered, centered) * 0.55, 0.0, 1.0);
    let col = mix(i.base.rgb, i.accent.rgb, 0.2);
    return vec4<f32>(col, radial * 0.42);
}
"#,
    },
    PresetEffectSpec {
        id: "neon_pulse",
        default_target: ShaderTarget::Border,
        animated: true,
        static_fallback: true,
        period_s: 3.2,
        intensity: 0.45,
        wgsl: r#"// Travelling neon highlight along the perimeter border.
fn effect(i: EffectInput) -> vec4<f32> {
    let edge = min(min(i.uv.x, 1.0 - i.uv.x), min(i.uv.y, 1.0 - i.uv.y));
    let border = 1.0 - smoothstep(0.0, 0.05, edge);
    let sweep = 0.5 + 0.5 * sin((i.uv.x - i.uv.y + i.phase * 2.0) * 6.2831853);
    let col = mix(i.accent.rgb, vec3<f32>(1.0), sweep * 0.45);
    return vec4<f32>(col, border * (0.4 + 0.6 * sweep));
}
"#,
    },
];

pub const PRESET_MATERIALS: &[PresetMaterialSpec] = &[
    PresetMaterialSpec {
        id: "paper_grain",
        kind: PresetMaterialKind::Surface,
        params: &[],
        wgsl: r#"// Warm paper grain and subtle horizontal fibre texture.
fn grain(p: vec2<f32>) -> f32 {
    return fract(sin(dot(floor(p), vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn material(i: MaterialInput) -> vec4<f32> {
    let tooth = grain(i.position * 1.35);
    let fibre = grain(vec2<f32>(i.position.x * 0.35, i.position.y * 2.5));
    let shade = 0.94 + 0.06 * (tooth * 0.65 + fibre * 0.35);
    return vec4<f32>(i.color.rgb * shade, i.color.a);
}
"#,
    },
    PresetMaterialSpec {
        id: "frosted_grain",
        kind: PresetMaterialKind::Surface,
        params: &[],
        wgsl: r#"// Fine frosted-glass micro-dither with a soft top highlight.
fn dither(p: vec2<f32>) -> f32 {
    return fract(sin(dot(floor(p), vec2<f32>(91.7, 263.3))) * 29431.71);
}
fn material(i: MaterialInput) -> vec4<f32> {
    let v = i.position.y / max(i.size.y, 1.0);
    let top_sheen = 1.0 + 0.06 * (1.0 - smoothstep(0.0, 0.45, v));
    let micro = 0.97 + 0.03 * dither(i.position * 1.5);
    return vec4<f32>(clamp(i.color.rgb * top_sheen * micro, vec3<f32>(0.0), vec3<f32>(1.0)), i.color.a);
}
"#,
    },
    PresetMaterialSpec {
        id: "foil_sheen",
        kind: PresetMaterialKind::Surface,
        params: &[],
        wgsl: r#"// Diagonal metallic foil sheen over the surface fill.
fn material(i: MaterialInput) -> vec4<f32> {
    let uv = i.position / max(i.size, vec2<f32>(1.0));
    let band = 0.5 + 0.5 * sin((uv.x * 1.4 + uv.y * 0.9) * 6.2831853);
    let lift = 0.92 + 0.14 * pow(band, 2.0);
    return vec4<f32>(clamp(i.color.rgb * lift, vec3<f32>(0.0), vec3<f32>(1.0)), i.color.a);
}
"#,
    },
    PresetMaterialSpec {
        id: "pencil_tooth",
        kind: PresetMaterialKind::Text,
        params: &[],
        wgsl: r#"// Coloured-pencil tooth texture following each glyph.
fn material(i: MaterialInput) -> vec4<f32> {
    let p = i.position;
    let tooth = fract(sin(dot(floor(p * 2.1), vec2<f32>(127.1, 311.7))) * 43758.5453);
    let hatch = 0.5 + 0.5 * sin((p.x * 0.8 + p.y * 0.55) * 10.5);
    let density = 0.78 + 0.15 * smoothstep(0.08, 0.88, tooth) + 0.07 * hatch;
    let pigment = i.color.rgb * (0.92 + 0.08 * tooth);
    return vec4<f32>(pigment, i.color.a * density);
}
"#,
    },
    PresetMaterialSpec {
        id: "metallic_ink",
        kind: PresetMaterialKind::Text,
        params: &[],
        wgsl: r#"// Subtle vertical specular highlight across text strokes.
fn material(i: MaterialInput) -> vec4<f32> {
    let v = clamp(i.position.y / max(i.size.y, 1.0), 0.0, 1.0);
    let shine = 1.0 - abs(v - 0.35) * 1.6;
    let boost = clamp(shine, 0.0, 1.0) * 0.18;
    let rgb = mix(i.color.rgb, vec3<f32>(1.0), boost);
    return vec4<f32>(rgb, i.color.a);
}
"#,
    },
    PresetMaterialSpec {
        id: "ink_dissolve",
        kind: PresetMaterialKind::Reveal,
        params: &[],
        wgsl: r#"// Organic paper-grain ink reveal transition.
fn grain(p: vec2<f32>) -> f32 {
    return fract(sin(dot(floor(p), vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn material(i: MaterialInput) -> vec4<f32> {
    let p = clamp(i.progress, 0.0, 1.0);
    let fine = grain(i.target_position * 0.65);
    let coarse = grain(i.target_position * 0.18);
    let threshold = fine * 0.55 + coarse * 0.45;
    let alpha = smoothstep(threshold - 0.1, threshold + 0.1, p * 1.2 - 0.1);
    let final_a = select(select(alpha, 1.0, p >= 1.0), 0.0, p <= 0.0);
    return vec4<f32>(i.color.rgb, final_a);
}
"#,
    },
    PresetMaterialSpec {
        id: "soft_wipe",
        kind: PresetMaterialKind::Reveal,
        params: &[],
        wgsl: r#"// Smooth 45-degree diagonal soft wipe reveal transition.
fn material(i: MaterialInput) -> vec4<f32> {
    let p = clamp(i.progress, 0.0, 1.0);
    let span = max(i.size.x + i.size.y, 1.0);
    let coord = (i.position.x + i.position.y) / span;
    let front = p * 1.2 - 0.1;
    let cover = 1.0 - smoothstep(front - 0.12, front + 0.12, coord);
    let final_a = select(select(cover, 1.0, p >= 1.0), 0.0, p <= 0.0);
    return vec4<f32>(i.color.rgb, final_a);
}
"#,
    },
];

pub fn preset_effect(id: &str) -> Option<&'static PresetEffectSpec> {
    PRESET_EFFECTS.iter().find(|p| p.id == id)
}

pub fn preset_material(id: &str) -> Option<&'static PresetMaterialSpec> {
    PRESET_MATERIALS.iter().find(|p| p.id == id)
}

fn target_str(target: ShaderTarget) -> &'static str {
    match target {
        ShaderTarget::Background => "background",
        ShaderTarget::Border => "border",
        ShaderTarget::Artwork => "artwork",
    }
}

fn float_array(values: &[f32]) -> Value {
    let mut array = Array::new();
    for v in values {
        array.push(f64::from(*v));
    }
    Value::Array(array)
}

/// Copy `preset_id`'s WGSL into `effects/<preset_id>.wgsl`, declare
/// `[shaders.<preset_id>]`, and attach it to `[[dialogue.shader_effects]]`
/// on `target` in `skin.toml` without clobbering comments or other entries.
pub fn apply_preset_effect(
    project: &mut PackageProject,
    preset_id: &str,
    target: ShaderTarget,
) -> Result<(), FileError> {
    let preset = preset_effect(preset_id)
        .ok_or_else(|| error(format!("unknown preset effect `{preset_id}`")))?;
    let wgsl_path = format!("effects/{preset_id}.wgsl");

    let mut next = project.clone();
    next.set(&wgsl_path, preset.wgsl.as_bytes().to_vec())?;

    let mut doc = manifest_doc_of_skin(&next)?;
    let existing_shaders = doc
        .get("shaders")
        .and_then(Item::as_table_like)
        .map(|t| t.len())
        .unwrap_or(0);
    let has_shader = doc
        .get("shaders")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.contains_key(preset_id));
    if !has_shader && existing_shaders >= 16 {
        return Err(error("at most sixteen shader definitions"));
    }

    let shader_table = upsert_entry_table(&mut doc, "shaders", preset_id)?;
    set_kept(shader_table, "source", wgsl_path.as_str().into());
    set_kept(
        shader_table,
        "period_s",
        f64::from(preset.period_s).into(),
    );
    set_kept(
        shader_table,
        "intensity",
        f64::from(preset.intensity).into(),
    );
    set_kept(shader_table, "animated", preset.animated.into());
    set_kept(
        shader_table,
        "static_fallback",
        preset.static_fallback.into(),
    );

    if !doc.contains_key("dialogue") {
        let mut table = Table::new();
        table.set_implicit(true);
        doc["dialogue"] = Item::Table(table);
    }
    let dialogue = doc["dialogue"]
        .as_table_mut()
        .ok_or_else(|| error("`dialogue` must be a table"))?;
    let decor_shaders = dialogue
        .get("decor")
        .and_then(|d| {
            parse_document(&format!("decor = {d}"))
                .ok()
                .and_then(|t| t.get("decor").and_then(PropertyValue::as_array).cloned())
        })
        .map(|arr| {
            arr.iter()
                .filter(|item| item.get("shader").is_some())
                .count()
        })
        .unwrap_or(0);

    let want_target = target_str(target);
    match dialogue.get_mut("shader_effects") {
        Some(Item::ArrayOfTables(arr)) => {
            let already = arr.iter().any(|t| {
                t.get("shader").and_then(Item::as_str) == Some(preset_id)
                    && t.get("target")
                        .and_then(Item::as_str)
                        .unwrap_or("background")
                        == want_target
            });
            if !already {
                if arr.len() + decor_shaders >= 4 {
                    return Err(error("at most four shader instances per box"));
                }
                let mut entry = Table::new();
                entry["shader"] = toml_edit::value(preset_id);
                entry["target"] = toml_edit::value(want_target);
                arr.push(entry);
            }
        }
        Some(Item::Value(Value::Array(arr))) => {
            let already = arr.iter().any(|v| {
                v.as_inline_table().is_some_and(|t| {
                    t.get("shader").and_then(Value::as_str) == Some(preset_id)
                        && t.get("target")
                            .and_then(Value::as_str)
                            .unwrap_or("background")
                            == want_target
                })
            });
            if !already {
                if arr.len() + decor_shaders >= 4 {
                    return Err(error("at most four shader instances per box"));
                }
                let mut entry = InlineTable::new();
                entry.insert("shader", preset_id.into());
                entry.insert("target", want_target.into());
                arr.push(Value::InlineTable(entry));
            }
        }
        Some(_) => {
            return Err(error("`dialogue.shader_effects` must be an array of tables"));
        }
        None => {
            if decor_shaders >= 4 {
                return Err(error("at most four shader instances per box"));
            }
            let mut arr = toml_edit::ArrayOfTables::new();
            let mut entry = Table::new();
            entry["shader"] = toml_edit::value(preset_id);
            entry["target"] = toml_edit::value(want_target);
            arr.push(entry);
            dialogue.insert("shader_effects", Item::ArrayOfTables(arr));
        }
    }

    next.set(MANIFEST, doc.to_string().into_bytes())?;
    *project = next;
    Ok(())
}

/// Copy `preset_id`'s WGSL into `materials/<preset_id>.wgsl`, declare
/// `[materials.<preset_id>]`, and bind `apply_to_path` in `skin.toml` to
/// `preset_id` while preserving comments and surrounding fields.
pub fn apply_preset_material(
    project: &mut PackageProject,
    preset_id: &str,
    apply_to_path: &[String],
) -> Result<(), FileError> {
    if apply_to_path.is_empty() || apply_to_path.len() > 32 {
        return Err(error("select a declaration field"));
    }
    let preset = preset_material(preset_id)
        .ok_or_else(|| error(format!("unknown preset material `{preset_id}`")))?;
    let wgsl_path = format!("materials/{preset_id}.wgsl");

    let mut next = project.clone();
    next.set(&wgsl_path, preset.wgsl.as_bytes().to_vec())?;

    let mut doc = manifest_doc_of_skin(&next)?;
    let existing_materials = doc
        .get("materials")
        .and_then(Item::as_table_like)
        .map(|t| t.len())
        .unwrap_or(0);
    let has_material = doc
        .get("materials")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.contains_key(preset_id));
    if !has_material && existing_materials >= 16 {
        return Err(error("materials allow at most sixteen definitions"));
    }

    let mat_table = upsert_entry_table(&mut doc, "materials", preset_id)?;
    set_kept(mat_table, "source", wgsl_path.as_str().into());
    if preset.params.is_empty() {
        mat_table.remove("params");
    } else {
        set_kept(mat_table, "params", float_array(preset.params));
    }

    next.set(MANIFEST, doc.to_string().into_bytes())?;
    set_declaration(
        &mut next,
        MANIFEST,
        apply_to_path,
        Some(&literal(&PropertyValue::String(preset_id.to_owned()))),
        None,
        true,
    )?;
    *project = next;
    Ok(())
}
