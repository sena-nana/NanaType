//! Constrained `<style scoped>` compiler.
//!
//! Accepts only single-class selectors (`.foo`), allowed layout properties, and
//! DesignSystem color tokens (`var(--accent | --text | --text-muted | --text-on-accent | --sc-tier-1..6)`).
//! Rejects hardcoded colors and complex selectors with exact source `(line, column)` errors.

use std::collections::BTreeMap;

use nanatype_model::Rgba8;

use crate::design_system::ThemeColor;
use crate::load::SkinDiagnostic;
use crate::manifest::ColorRole;
use crate::template::{AxisAlign, JustifyContent, NodeLayout, PositionMode, SizeSpec};

use super::sfc::{SfcBlock, SourceMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssColorToken {
    Accent,
    Text,
    TextMuted,
    TextOnAccent,
    ScTier(u8),
}

impl CssColorToken {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let inner = trimmed.strip_prefix("var(")?.strip_suffix(')')?.trim();
        match inner {
            "--accent" => Some(Self::Accent),
            "--text" => Some(Self::Text),
            "--text-muted" => Some(Self::TextMuted),
            "--text-on-accent" => Some(Self::TextOnAccent),
            "--sc-tier-1" => Some(Self::ScTier(1)),
            "--sc-tier-2" => Some(Self::ScTier(2)),
            "--sc-tier-3" => Some(Self::ScTier(3)),
            "--sc-tier-4" => Some(Self::ScTier(4)),
            "--sc-tier-5" => Some(Self::ScTier(5)),
            "--sc-tier-6" => Some(Self::ScTier(6)),
            _ => None,
        }
    }

    pub fn to_theme_color(self) -> ThemeColor {
        match self {
            Self::Accent => ThemeColor::Legacy(ColorRole::Accent),
            Self::Text => ThemeColor::Legacy(ColorRole::Text),
            Self::TextMuted => ThemeColor::TextMuted,
            Self::TextOnAccent => ThemeColor::TextOnAccent,
            Self::ScTier(1) => ThemeColor::Rgba(Rgba8::rgb(0x2a, 0x60, 0xb2)),
            Self::ScTier(2) => ThemeColor::Rgba(Rgba8::rgb(0x42, 0x7d, 0x9e)),
            Self::ScTier(3) => ThemeColor::Rgba(Rgba8::rgb(0xe2, 0xb5, 0x2b)),
            Self::ScTier(4) => ThemeColor::Rgba(Rgba8::rgb(0xe0, 0x94, 0x43)),
            Self::ScTier(5) => ThemeColor::Rgba(Rgba8::rgb(0xe5, 0x4d, 0x4d)),
            Self::ScTier(6) => ThemeColor::Rgba(Rgba8::rgb(0xab, 0x1a, 0x32)),
            Self::ScTier(_) => unreachable!(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScopedStyleRule {
    pub width: Option<SizeSpec>,
    pub height: Option<SizeSpec>,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    /// `[left, top, right, bottom]` matching [`NodeLayout::padding`].
    pub padding: Option<[f32; 4]>,
    /// `[left, top, right, bottom]` matching [`NodeLayout::margin`].
    pub margin: Option<[f32; 4]>,
    pub gap: Option<f32>,
    pub flex_grow: Option<f32>,
    pub flex_shrink: Option<f32>,
    pub align_items: Option<AxisAlign>,
    pub justify_content: Option<JustifyContent>,
    pub clip: Option<bool>,
    pub position: Option<PositionMode>,
    /// `[top, right, bottom, left]` matching [`NodeLayout::inset`].
    pub inset: Option<[f32; 4]>,
    pub z_index: Option<i16>,
    pub opacity: Option<f32>,
    pub border_radius: Option<f32>,
    pub color: Option<CssColorToken>,
}

impl ScopedStyleRule {
    pub fn merge_from(&mut self, other: &Self) {
        if other.width.is_some() {
            self.width = other.width;
        }
        if other.height.is_some() {
            self.height = other.height;
        }
        if other.min_width.is_some() {
            self.min_width = other.min_width;
        }
        if other.max_width.is_some() {
            self.max_width = other.max_width;
        }
        if other.min_height.is_some() {
            self.min_height = other.min_height;
        }
        if other.max_height.is_some() {
            self.max_height = other.max_height;
        }
        if let Some(p) = other.padding {
            self.padding = Some(p);
        }
        if let Some(m) = other.margin {
            self.margin = Some(m);
        }
        if other.gap.is_some() {
            self.gap = other.gap;
        }
        if other.flex_grow.is_some() {
            self.flex_grow = other.flex_grow;
        }
        if other.flex_shrink.is_some() {
            self.flex_shrink = other.flex_shrink;
        }
        if other.align_items.is_some() {
            self.align_items = other.align_items;
        }
        if other.justify_content.is_some() {
            self.justify_content = other.justify_content;
        }
        if other.clip.is_some() {
            self.clip = other.clip;
        }
        if other.position.is_some() {
            self.position = other.position;
        }
        if let Some(ins) = other.inset {
            self.inset = Some(ins);
        }
        if other.z_index.is_some() {
            self.z_index = other.z_index;
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.border_radius.is_some() {
            self.border_radius = other.border_radius;
        }
        if other.color.is_some() {
            self.color = other.color;
        }
    }

    pub fn apply_to_layout(&self, layout: &mut NodeLayout) {
        if let Some(w) = self.width {
            layout.width = Some(w);
        }
        if let Some(h) = self.height {
            layout.height = Some(h);
        }
        if let Some(v) = self.min_width {
            layout.min_width = Some(v);
        }
        if let Some(v) = self.max_width {
            layout.max_width = Some(v);
        }
        if let Some(v) = self.min_height {
            layout.min_height = Some(v);
        }
        if let Some(v) = self.max_height {
            layout.max_height = Some(v);
        }
        if let Some(p) = self.padding {
            layout.padding = Some(p);
        }
        if let Some(m) = self.margin {
            layout.margin = Some(m);
        }
        if let Some(g) = self.flex_grow {
            layout.flex_grow = Some(g);
        }
        if let Some(s) = self.flex_shrink {
            layout.flex_shrink = Some(s);
        }
        if let Some(c) = self.clip {
            layout.clip = c;
        }
        if let Some(pos) = self.position {
            layout.position = pos;
        }
        if let Some(ins) = self.inset {
            layout.inset = Some(ins);
        }
        if let Some(z) = self.z_index {
            layout.z_index = z;
        }
        if let Some(op) = self.opacity {
            layout.opacity = op;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StyleSheet {
    pub classes: BTreeMap<String, ScopedStyleRule>,
}

impl StyleSheet {
    pub fn resolve_classes(&self, class_attr: Option<&str>) -> ScopedStyleRule {
        let mut merged = ScopedStyleRule::default();
        if let Some(raw) = class_attr {
            for cls in raw.split_whitespace() {
                if let Some(rule) = self.classes.get(cls) {
                    merged.merge_from(rule);
                }
            }
        }
        merged
    }
}

/// Parse `<style scoped>` CSS into [`StyleSheet`].
pub fn parse_scoped_style(
    source: &str,
    map: &SourceMap,
    block: Option<&SfcBlock>,
) -> Result<StyleSheet, Vec<SkinDiagnostic>> {
    let Some(block) = block else {
        return Ok(StyleSheet::default());
    };
    let mut sheet = StyleSheet::default();
    let mut diags = Vec::new();
    let css = block.content.as_str();
    let bytes = css.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() {
        pos = skip_ws_and_comments(css, pos, &mut diags, map, source, block.content_offset);
        if pos >= bytes.len() {
            break;
        }
        let sel_start = pos;
        let Some(brace_rel) = css[pos..].find('{') else {
            diags.push(map.error(
                source,
                block.content_offset + sel_start,
                "style",
                "expected `{` after CSS selector",
            ));
            break;
        };
        let sel_end = pos + brace_rel;
        let selector_raw = css[sel_start..sel_end].trim();
        let selector_offset = block.content_offset
            + sel_start
            + css[sel_start..sel_end]
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(0);

        let body_start = sel_end + 1;
        let Some(close_rel) = find_rule_close(css, body_start) else {
            diags.push(map.error(
                source,
                block.content_offset + sel_start,
                "style",
                "unclosed `{` in CSS rule",
            ));
            break;
        };
        let body_end = body_start + close_rel;
        pos = body_end + 1;

        let Some(class_name) = validate_single_class_selector(selector_raw) else {
            diags.push(map.error(
                source,
                selector_offset,
                "style.selector",
                format!(
                    "unsupported CSS selector `{selector_raw}`; only single-class selectors (`.foo`) are allowed"
                ),
            ));
            continue;
        };

        let mut rule = ScopedStyleRule::default();
        parse_declarations(
            &css[body_start..body_end],
            block.content_offset + body_start,
            source,
            map,
            &mut rule,
            &mut diags,
        );
        sheet
            .classes
            .entry(class_name.to_owned())
            .and_modify(|existing| existing.merge_from(&rule))
            .or_insert(rule);
    }

    if diags.is_empty() {
        Ok(sheet)
    } else {
        Err(diags)
    }
}

fn skip_ws_and_comments(
    css: &str,
    mut pos: usize,
    diags: &mut Vec<SkinDiagnostic>,
    map: &SourceMap,
    full_source: &str,
    base_offset: usize,
) -> usize {
    let bytes = css.as_bytes();
    loop {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if css[pos..].starts_with("/*") {
            match css[pos + 2..].find("*/") {
                Some(rel) => pos = pos + 2 + rel + 2,
                None => {
                    diags.push(map.error(
                        full_source,
                        base_offset + pos,
                        "style",
                        "unclosed CSS comment",
                    ));
                    return bytes.len();
                }
            }
        } else {
            break;
        }
    }
    pos
}

fn find_rule_close(css: &str, start: usize) -> Option<usize> {
    let bytes = css.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if css[i..].starts_with("/*") {
            let rel = css[i + 2..].find("*/")?;
            i = i + 2 + rel + 2;
            continue;
        }
        if bytes[i] == b'}' {
            return Some(i - start);
        }
        if bytes[i] == b'{' {
            return None;
        }
        i += 1;
    }
    None
}

fn validate_single_class_selector(raw: &str) -> Option<&str> {
    let name = raw.strip_prefix('.')?;
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Some(name)
    } else {
        None
    }
}

fn parse_declarations(
    body: &str,
    body_offset: usize,
    full_source: &str,
    map: &SourceMap,
    rule: &mut ScopedStyleRule,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let mut pos = 0usize;
    let bytes = body.as_bytes();

    while pos < bytes.len() {
        pos = skip_ws_and_comments(body, pos, diags, map, full_source, body_offset);
        if pos >= bytes.len() {
            break;
        }
        let decl_start = pos;
        let semi_rel = find_next_semicolon(body, pos);
        let decl_end = match semi_rel {
            Some(rel) => {
                pos = pos + rel + 1;
                decl_start + rel
            }
            None => {
                pos = bytes.len();
                bytes.len()
            }
        };
        let decl = strip_inline_comments(&body[decl_start..decl_end]);
        let trimmed = decl.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((prop_raw, val_raw)) = trimmed.split_once(':') else {
            diags.push(map.error(
                full_source,
                body_offset + decl_start,
                "style",
                format!("malformed CSS declaration `{trimmed}`"),
            ));
            continue;
        };
        let prop = prop_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        let err_at = |msg: String| {
            map.error(
                full_source,
                body_offset + decl_start,
                format!("style.{prop}"),
                msg,
            )
        };

        match prop.as_str() {
            "width" => match parse_size_spec(val) {
                Some(s) => rule.width = Some(s),
                None => diags.push(err_at(format!("invalid `width` value `{val}`"))),
            },
            "height" => match parse_size_spec(val) {
                Some(s) => rule.height = Some(s),
                None => diags.push(err_at(format!("invalid `height` value `{val}`"))),
            },
            "min-width" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.min_width = Some(v),
                _ => diags.push(err_at(format!("invalid `min-width` value `{val}`"))),
            },
            "max-width" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.max_width = Some(v),
                _ => diags.push(err_at(format!("invalid `max-width` value `{val}`"))),
            },
            "min-height" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.min_height = Some(v),
                _ => diags.push(err_at(format!("invalid `min-height` value `{val}`"))),
            },
            "max-height" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.max_height = Some(v),
                _ => diags.push(err_at(format!("invalid `max-height` value `{val}`"))),
            },
            "padding" => match parse_css_trbl(val, false) {
                Some([top, right, bottom, left]) => rule.padding = Some([left, top, right, bottom]),
                None => diags.push(err_at(format!("invalid `padding` value `{val}`"))),
            },
            "padding-left" | "padding-top" | "padding-right" | "padding-bottom" => {
                match parse_px(val) {
                    Some(v) if v >= 0.0 => {
                        let p = rule.padding.get_or_insert([0.0; 4]);
                        match prop.as_str() {
                            "padding-left" => p[0] = v,
                            "padding-top" => p[1] = v,
                            "padding-right" => p[2] = v,
                            "padding-bottom" => p[3] = v,
                            _ => unreachable!(),
                        }
                    }
                    _ => diags.push(err_at(format!("invalid `{prop}` value `{val}`"))),
                }
            }
            "margin" => match parse_css_trbl(val, true) {
                Some([top, right, bottom, left]) => rule.margin = Some([left, top, right, bottom]),
                None => diags.push(err_at(format!("invalid `margin` value `{val}`"))),
            },
            "margin-left" | "margin-top" | "margin-right" | "margin-bottom" => {
                match parse_px(val) {
                    Some(v) => {
                        let m = rule.margin.get_or_insert([0.0; 4]);
                        match prop.as_str() {
                            "margin-left" => m[0] = v,
                            "margin-top" => m[1] = v,
                            "margin-right" => m[2] = v,
                            "margin-bottom" => m[3] = v,
                            _ => unreachable!(),
                        }
                    }
                    _ => diags.push(err_at(format!("invalid `{prop}` value `{val}`"))),
                }
            }
            "gap" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.gap = Some(v),
                _ => diags.push(err_at(format!("invalid `gap` value `{val}`"))),
            },
            "flex-grow" => match parse_num(val) {
                Some(v) if v >= 0.0 => rule.flex_grow = Some(v),
                _ => diags.push(err_at(format!("invalid `flex-grow` value `{val}`"))),
            },
            "flex-shrink" => match parse_num(val) {
                Some(v) if v >= 0.0 => rule.flex_shrink = Some(v),
                _ => diags.push(err_at(format!("invalid `flex-shrink` value `{val}`"))),
            },
            "align-items" => match val {
                "flex-start" | "start" => rule.align_items = Some(AxisAlign::Start),
                "center" => rule.align_items = Some(AxisAlign::Center),
                "flex-end" | "end" => rule.align_items = Some(AxisAlign::End),
                "stretch" => rule.align_items = Some(AxisAlign::Stretch),
                _ => diags.push(err_at(format!("invalid `align-items` value `{val}`"))),
            },
            "justify-content" => match val {
                "flex-start" | "start" => rule.justify_content = Some(JustifyContent::Start),
                "center" => rule.justify_content = Some(JustifyContent::Center),
                "flex-end" | "end" => rule.justify_content = Some(JustifyContent::End),
                "space-between" => rule.justify_content = Some(JustifyContent::SpaceBetween),
                "space-around" => rule.justify_content = Some(JustifyContent::SpaceAround),
                _ => diags.push(err_at(format!("invalid `justify-content` value `{val}`"))),
            },
            "overflow" => match val {
                "hidden" => rule.clip = Some(true),
                "visible" => rule.clip = Some(false),
                _ => diags.push(err_at(format!(
                    "unsupported `overflow` value `{val}`; expected `hidden` or `visible`"
                ))),
            },
            "position" => match val {
                "static" | "relative" => rule.position = Some(PositionMode::Flow),
                "absolute" => rule.position = Some(PositionMode::Absolute),
                _ => diags.push(err_at(format!(
                    "unsupported `position` value `{val}`; expected `relative`, `static`, or `absolute`"
                ))),
            },
            "inset" => match parse_css_trbl(val, true) {
                Some(trbl) => rule.inset = Some(trbl),
                None => diags.push(err_at(format!("invalid `inset` value `{val}`"))),
            },
            "top" | "right" | "bottom" | "left" => match parse_px(val) {
                Some(v) => {
                    let ins = rule.inset.get_or_insert([0.0; 4]);
                    match prop.as_str() {
                        "top" => ins[0] = v,
                        "right" => ins[1] = v,
                        "bottom" => ins[2] = v,
                        "left" => ins[3] = v,
                        _ => unreachable!(),
                    }
                }
                None => diags.push(err_at(format!("invalid `{prop}` value `{val}`"))),
            },
            "z-index" => match val.parse::<i16>() {
                Ok(z) => rule.z_index = Some(z),
                Err(_) => diags.push(err_at(format!("invalid `z-index` value `{val}`"))),
            },
            "opacity" => match parse_num(val) {
                Some(v) if (0.0..=1.0).contains(&v) => rule.opacity = Some(v),
                _ => diags.push(err_at(format!("invalid `opacity` value `{val}` (must be 0..=1)"))),
            },
            "border-radius" => match parse_px(val) {
                Some(v) if v >= 0.0 => rule.border_radius = Some(v),
                _ => diags.push(err_at(format!("invalid `border-radius` value `{val}`"))),
            },
            "color" => match CssColorToken::parse(val) {
                Some(tok) => rule.color = Some(tok),
                None => diags.push(err_at(format!(
                    "hardcoded or unknown color `{val}`; use a DesignSystem token `var(--accent | --text | --text-muted | --text-on-accent | --sc-tier-1..6)`"
                ))),
            },
            "background"
            | "background-color"
            | "background-image"
            | "border"
            | "border-color"
            | "border-top-color"
            | "border-right-color"
            | "border-bottom-color"
            | "border-left-color"
            | "outline-color"
            | "box-shadow" => {
                diags.push(err_at(format!(
                    "property `{prop}` is forbidden in `<style scoped>`; surfaces and borders are owned by the active skin's DesignSystem / Skin Kit"
                )));
            }
            _ => {
                diags.push(err_at(format!(
                    "unsupported CSS property `{prop}` in constrained `<style scoped>`"
                )));
            }
        }
    }
}

fn find_next_semicolon(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if s[i..].starts_with("/*") {
            if let Some(rel) = s[i + 2..].find("*/") {
                i = i + 2 + rel + 2;
                continue;
            }
            return None;
        }
        if bytes[i] == b';' {
            return Some(i - start);
        }
        i += 1;
    }
    None
}

fn strip_inline_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if s[i..].starts_with("/*")
            && let Some(rel) = s[i + 2..].find("*/")
        {
            i = i + 2 + rel + 2;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_num(raw: &str) -> Option<f32> {
    let v: f32 = raw.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

fn parse_px(raw: &str) -> Option<f32> {
    let t = raw.trim();
    if t == "0" {
        return Some(0.0);
    }
    let num = t.strip_suffix("px").unwrap_or(t).trim();
    parse_num(num)
}

fn parse_size_spec(raw: &str) -> Option<SizeSpec> {
    let t = raw.trim();
    match t {
        "auto" => Some(SizeSpec::Auto),
        "fill" => Some(SizeSpec::Fill),
        _ if t.ends_with('%') => {
            let v = parse_num(t.strip_suffix('%')?.trim())?;
            (0.0..=400.0).contains(&v).then_some(SizeSpec::Percent(v))
        }
        _ => {
            let v = parse_px(t)?;
            (v >= 0.0).then_some(SizeSpec::Px(v))
        }
    }
}

/// Parse 1, 2, or 4 CSS lengths in `[top, right, bottom, left]` order.
fn parse_css_trbl(raw: &str, allow_negative: bool) -> Option<[f32; 4]> {
    let parts: Vec<f32> = raw
        .split_whitespace()
        .map(parse_px)
        .collect::<Option<Vec<_>>>()?;
    if !allow_negative && parts.iter().any(|v| *v < 0.0) {
        return None;
    }
    match parts.as_slice() {
        [a] => Some([*a, *a, *a, *a]),
        [v, h] => Some([*v, *h, *v, *h]),
        [t, r, b, l] => Some([*t, *r, *b, *l]),
        _ => None,
    }
}
