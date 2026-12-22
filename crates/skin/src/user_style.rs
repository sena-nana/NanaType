//! The user's personalization as the last word of the skin's own cascade.
//!
//! [`user_style`] turns [`SkinLoweringOptions`] into a stylesheet that is
//! compiled together with the package closure. Its rules are `!important`
//! inside an anonymous `@layer` that is declared before every authored sheet:
//! CSS Cascade 5 reverses layer order for important declarations, so the first
//! layer outranks anything a skin can write, and a skin cannot name it.

use std::fmt::Write as _;
use std::sync::Arc;

use nanatype_model::Rgba8;
use nanatype_style::StyleSourceFile;

use crate::lower::{SkinLoweringOptions, SurfaceTextOverrides};

/// Diagnostic file name of the generated sheet. It carries no resources.
pub const USER_STYLE_FILE: &str = "user-overrides.ntcss";

/// Kit parts set in the `body` text role, which follows the dialogue text.
const KIT_BODY: &str = "nana-frame[part=\"content\"], nana-panel[part=\"body\"], \
     nana-card[part=\"body\"], nana-list-item[part=\"body\"], nana-alert[part=\"body\"]";

/// The stylesheet for `options`, or `None` when nothing it can express is set.
///
/// Relative settings (nameplate and ornament scale) are not declarations: the
/// host applies them to the resolved parts.
pub fn user_style(options: &SkinLoweringOptions) -> Option<StyleSourceFile> {
    let mut sheet = Sheet::default();
    let text_color = options.display_text.text_color;
    sheet.rule(
        ":root",
        [
            color("--accent", options.accent),
            color("--text-on-accent", options.accent.map(Rgba8::ink)),
            color("--surface", options.box_color),
            color("--text", text_color),
        ],
    );
    if let Some(fill) = options.box_color {
        // A flat colour replaces everything the skin painted the box with.
        for part in [
            "nana-dialogue[part=\"box\"]",
            "nana-frame[part=\"surface\"]",
        ] {
            sheet.rule(
                part,
                [
                    color("background-color", Some(fill)),
                    Some(("background-image", "none".into())),
                    Some(("-nt-material", "none".into())),
                    Some(("-nt-frame", "none".into())),
                ],
            );
        }
        // The decor part only hosts the live artwork behind the box.
        sheet.rule(
            "nana-dialogue[part=\"decor\"]",
            [Some(("-nt-shader", "none".into()))],
        );
    }
    if let Some(fill) = options.name_color {
        for part in [
            "nana-dialogue[part=\"nameplate-surface\"]",
            "nana-badge[part=\"surface\"]",
        ] {
            sheet.rule(
                part,
                [
                    color("background-color", Some(fill)),
                    Some(("background-image", "none".into())),
                ],
            );
        }
        // Highlighted events keep their own contrasting colours.
        sheet.rule(
            "nana-history[data-event=\"none\"][part=\"name-text\"]",
            [color("color", Some(fill))],
        );
    }
    sheet.rule(
        "nana-dialogue[part=\"continue\"]",
        [color("color", options.accent)],
    );
    sheet.rule(
        "nana-progress[part=\"fill\"]",
        [color("background-color", options.accent)],
    );

    sheet.rule(
        "nana-dialogue[part=\"body\"]",
        text(&options.display_text)
            .into_iter()
            .chain([color("color", text_color)]),
    );
    sheet.rule(
        KIT_BODY,
        [
            px("font-size", options.display_text.text_size),
            number("line-height", options.display_text.line_height),
            color("color", text_color),
        ],
    );
    sheet.rule("nana-history[part=\"body\"]", text(&options.history_text));
    sheet.rule(
        "nana-history[data-event=\"none\"][part=\"body\"]",
        [color("color", options.history_text.text_color)],
    );
    sheet.finish()
}

type Declaration = Option<(&'static str, String)>;

#[derive(Default)]
struct Sheet(String);

impl Sheet {
    fn rule(&mut self, selector: &str, declarations: impl IntoIterator<Item = Declaration>) {
        let mut body = String::new();
        for (name, value) in declarations.into_iter().flatten() {
            let _ = writeln!(body, "  {name}: {value} !important;");
        }
        if !body.is_empty() {
            let _ = write!(self.0, "{selector} {{\n{body}}}\n");
        }
    }

    fn finish(self) -> Option<StyleSourceFile> {
        (!self.0.is_empty()).then(|| StyleSourceFile {
            file: Arc::from(USER_STYLE_FILE),
            css: Arc::from(format!("@layer {{\n{}}}", self.0)),
        })
    }
}

fn text(options: &SurfaceTextOverrides) -> [Declaration; 3] {
    [
        options
            .font_family
            .as_deref()
            .map(|family| ("font-family", css_string(family))),
        px("font-size", options.text_size),
        number("line-height", options.line_height),
    ]
}

fn color(name: &'static str, value: Option<Rgba8>) -> Declaration {
    value.map(|value| (name, value.to_hex()))
}

fn px(name: &'static str, value: Option<f32>) -> Declaration {
    let value = value.filter(|value| value.is_finite() && *value >= 0.0)?;
    Some((name, format!("{value}px")))
}

fn number(name: &'static str, value: Option<f32>) -> Declaration {
    let value = value.filter(|value| value.is_finite() && *value >= 0.0)?;
    Some((name, value.to_string()))
}

/// `value` as a quoted CSS string that cannot end early.
pub(crate) fn css_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use nanatype_model::ParamValue;
    use nanatype_style::{
        NanaStyleOp, PartId, PartNode, PartTree, ResolvedPartStyle, StyleOp, StyleResolveEnv,
        StyleSource,
    };

    use super::*;
    use crate::{PreparedSkin, SkinRegistry, lower_skin};

    const RED: Rgba8 = Rgba8::rgb(200, 10, 20);
    const GREEN: Rgba8 = Rgba8::rgb(10, 200, 30);
    const BLUE: Rgba8 = Rgba8::rgb(20, 40, 220);
    const INK: Rgba8 = Rgba8::rgb(9, 8, 7);

    fn everything() -> SkinLoweringOptions {
        let text = SurfaceTextOverrides {
            font_family: Some("My \"Odd\\ Font".into()),
            text_size: Some(41.0),
            line_height: Some(1.9),
            text_color: Some(INK),
        };
        SkinLoweringOptions {
            box_color: Some(RED),
            name_color: Some(GREEN),
            accent: Some(BLUE),
            display_text: text.clone(),
            history_text: text,
            ..Default::default()
        }
    }

    pub(crate) fn resolve(
        skin: &PreparedSkin,
        tag: &str,
        path: &[&str],
        states: &[(&str, &str)],
        size: [f32; 2],
    ) -> ResolvedPartStyle {
        let contract = skin.part_registry.contract_id_by_tag(tag).unwrap().clone();
        let states: BTreeMap<String, String> = states
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let mut node: Option<PartNode> = None;
        for name in path.iter().rev() {
            let mut parent = PartNode::new(PartId::new(contract.clone(), *name));
            parent.states = states.clone();
            if let Some(child) = node.take() {
                parent.push_child(child);
            }
            node = Some(parent);
        }
        let mut env = StyleResolveEnv::default();
        [env.media.width, env.media.height] = size;
        skin.compiled_style()
            .resolve_path(
                &PartTree::new(node.unwrap()),
                &vec![0; path.len() - 1],
                &env,
            )
            .unwrap()
            .unwrap_or_else(|| panic!("{tag} {path:?} did not resolve"))
    }

    fn hex(color: &Option<nana_ui_core::PaintColor>) -> Option<Rgba8> {
        let Some(nana_ui_core::PaintColor::Srgb {
            rgba: [r, g, b, a], ..
        }) = *color
        else {
            return None;
        };
        let byte = |v: f32| (v * 255.0).round() as u8;
        Some(Rgba8::rgba(byte(r), byte(g), byte(b), byte(a)))
    }

    #[test]
    fn personalization_outranks_every_builtin_skin() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let id = &entry.id;
            let base = &registry.load(id).unwrap().skin;
            let (skin, diagnostics) = lower_skin(base, &everything(), env!("CARGO_PKG_VERSION"));
            assert!(diagnostics.is_empty(), "{id}: {diagnostics:?}");
            for size in [[1280.0, 320.0], [320.0, 900.0], [500.0, 90.0]] {
                for single in ["true", "false"] {
                    let states = &[("single-line", single), ("placement", "anchored")][..];
                    let part = |path: &[&str]| resolve(&skin, "nana-dialogue", path, states, size);
                    let at = format!("{id} {size:?} single-line={single}");
                    let box_ = part(&["root", "box"]);
                    assert_eq!(hex(&box_.layout.paint_colors.background), Some(RED), "{at}");
                    assert!(box_.layout.paint.background_layers.is_empty(), "{at}");
                    for op in &box_.nana_ops {
                        match op {
                            NanaStyleOp::Frame(frame) => assert!(frame.resource.is_none(), "{at}"),
                            NanaStyleOp::Material(m) => assert_eq!(m.source, StyleSource::None),
                            _ => {}
                        }
                    }
                    let body = part(&["root", "box", "content", "body"]);
                    assert_eq!(hex(&body.layout.paint_colors.color), Some(INK), "{at}");
                    assert_eq!(body.layout.font_size, Some(41.0), "{at}");
                    assert_eq!(
                        body.layout.text_ext.font_family.as_deref(),
                        Some("My \"Odd\\ Font"),
                        "{at}"
                    );
                    assert!(
                        body.style_ops.iter().any(|op| matches!(
                            op,
                            StyleOp::LineHeight(Some(nana_ui_core::LineHeightSpec::Relative(v)))
                                if (*v - 1.9).abs() < 0.001
                        )),
                        "{at}"
                    );
                    let plate = part(&["root", "nameplate", "nameplate-surface"]);
                    assert_eq!(
                        hex(&plate.layout.paint_colors.background),
                        Some(GREEN),
                        "{at}"
                    );
                    let mark = part(&["root", "continue"]);
                    assert_eq!(hex(&mark.layout.paint_colors.color), Some(BLUE), "{at}");
                }
            }
            let row = |part, event| {
                resolve(
                    &skin,
                    "nana-history",
                    &["root", "panel", "list", "row", "bubble", part],
                    &[("event", event)],
                    [400.0, 600.0],
                )
            };
            let body = row("body", "none");
            assert_eq!(hex(&body.layout.paint_colors.color), Some(INK), "{id}");
            assert_eq!(body.layout.font_size, Some(41.0), "{id}");
            // An event row keeps the colour that contrasts with its own fill.
            let event = row("body", "member");
            assert_ne!(hex(&event.layout.paint_colors.color), Some(INK), "{id}");
        }
    }

    #[test]
    fn personalization_adds_up_and_changes_equality() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let base = &registry.load("nanatype.sakura").unwrap().skin;
        let lower = |skin: &PreparedSkin, options: &SkinLoweringOptions| {
            lower_skin(skin, options, env!("CARGO_PKG_VERSION")).0
        };
        let red = lower(
            base,
            &SkinLoweringOptions {
                box_color: Some(RED),
                ..Default::default()
            },
        );
        let blue = lower(
            base,
            &SkinLoweringOptions {
                box_color: Some(BLUE),
                ..Default::default()
            },
        );
        assert_ne!(**base, red);
        assert_ne!(red.style, blue.style);
        assert_eq!(red, lower(base, &red.personalization));

        // A window's own text size goes over the profile without losing it.
        let sized = lower(
            &red,
            &SkinLoweringOptions {
                display_text: SurfaceTextOverrides {
                    text_size: Some(50.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        assert_eq!(sized.dialogue.box_.color, RED);
        let box_ = resolve(
            &sized,
            "nana-dialogue",
            &["root", "box"],
            &[],
            [900.0, 300.0],
        );
        assert_eq!(hex(&box_.layout.paint_colors.background), Some(RED));
        // The authored closure, which exports are written from, stays as is.
        assert_eq!(sized.style.sources, base.style.sources);
    }

    #[test]
    fn params_reach_the_stylesheet() {
        let manifest = r##"
[meta]
id = "test.params"
[params.tint]
type = "color"
default = "#102030"
[params.pad]
type = "number"
default = 7
min = 0
max = 40
"##;
        let css = r#"
nana-dialogue[part="box"] {
  background-color: var(--param-tint);
  border-width: calc(var(--param-pad) * 1px);
}
"#;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("test.params");
        crate::tests::write_skin(&dir, manifest, &[("skin.ntcss", css.as_bytes().to_vec())]);
        let base = crate::tests::load_dir(&dir).unwrap().skin;
        let tint = |skin: &PreparedSkin| {
            let part = resolve(skin, "nana-dialogue", &["root", "box"], &[], [900.0, 300.0]);
            (
                hex(&part.layout.paint_colors.background),
                part.layout.border_width,
            )
        };
        assert_eq!(tint(&base), (Some(Rgba8::rgb(16, 32, 48)), Some(7.0)));
        let options = SkinLoweringOptions {
            params: Some(BTreeMap::from([
                ("tint".to_owned(), ParamValue::Text("#0a0b0c".into())),
                ("pad".to_owned(), ParamValue::Number(12.0)),
            ])),
            ..Default::default()
        };
        let (skin, diagnostics) = lower_skin(&base, &options, env!("CARGO_PKG_VERSION"));
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(tint(&skin), (Some(Rgba8::rgb(10, 11, 12)), Some(12.0)));
        assert_ne!(*base, skin);
    }

    /// A layout variant writes only what it changes: everything else, down to
    /// the colour of the name, stays the skin's own. A property no rule
    /// declares follows the manifest in the host and is not compared.
    #[test]
    fn builtin_layout_variants_keep_the_authored_look() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut wrong = std::collections::BTreeSet::new();
        for entry in registry.entries() {
            let id = &entry.id;
            let loaded = registry.load(id).unwrap().skin;
            for ticker in [false, true] {
                let mut skin = (*loaded).clone();
                if ticker {
                    skin.dialogue.overflow = nanatype_model::Overflow::Ticker;
                }
                let single = if skin.dialogue.overflow.unwrapped() {
                    "true"
                } else {
                    "false"
                };
                // No square window: CSS counts one as portrait, a manifest did not.
                for size in [
                    [1920.0, 1080.0],
                    [920.0, 220.0],
                    [500.0, 180.0],
                    [280.0, 600.0],
                    [240.0, 700.0],
                    [400.0, 401.0],
                    [160.0, 96.0],
                    [1200.0, 120.0],
                ] {
                    let d = skin.resolve_dialogue((size[0], size[1])).dialogue;
                    let part = |path: &[&str]| {
                        resolve(
                            &skin,
                            "nana-dialogue",
                            path,
                            &[("single-line", single), ("source", "display")],
                            size,
                        )
                        .layout
                    };
                    let mut check = |what: &str, css: String, toml: String| {
                        if css != "None" && css != toml {
                            wrong.insert(format!(
                                "{id} {what} {}x{} single={single}: css {css}, manifest {toml}",
                                size[0], size[1]
                            ));
                        }
                    };
                    let color = |c: Rgba8| format!("{:?}", Some(c));
                    if d.nameplate.visible && !skin.speaker_decor_hidden {
                        let p = &d.nameplate;
                        let text = part(&["root", "nameplate", "nameplate-text"]);
                        check(
                            "name color",
                            format!("{:?}", hex(&text.paint_colors.color)),
                            color(p.text_color),
                        );
                        check(
                            "name size",
                            format!("{:?}", text.font_size),
                            format!("{:?}", Some(p.size)),
                        );
                        let plate = part(&["root", "nameplate", "nameplate-surface"]);
                        let pad = plate.resolved_padding_against(Some(size[0]));
                        check(
                            "name padding",
                            format!("{:?}", [pad.left, pad.top]),
                            format!("{:?}", p.padding),
                        );
                        if plate.paint.background_layers.is_empty() {
                            check(
                                "name fill",
                                color(
                                    hex(&plate.paint_colors.background)
                                        .unwrap_or(Rgba8::rgba(0, 0, 0, 0)),
                                ),
                                color(p.color),
                            );
                        }
                    }
                    let mark = part(&["root", "continue"]);
                    check(
                        "continue color",
                        format!("{:?}", hex(&mark.paint_colors.color)),
                        color(d.continue_.color),
                    );
                    check(
                        "continue size",
                        format!("{:?}", mark.font_size),
                        format!("{:?}", Some(d.continue_.size)),
                    );
                    let content = part(&["root", "box", "content"]);
                    let pad = content.resolved_padding_against(Some(size[0]));
                    if content.padding_top.is_some() {
                        check(
                            "content padding",
                            format!("{:?}", [pad.top, pad.right, pad.bottom, pad.left]),
                            format!("{:?}", d.padding.to_trbl()),
                        );
                    }
                    let box_ = part(&["root", "box"]);
                    let margin = box_.resolved_margin_against(Some(size[0]));
                    check(
                        "box margin",
                        format!(
                            "{:?}",
                            [margin.top, margin.right, margin.bottom, margin.left]
                        ),
                        format!("{:?}", d.box_.margin.to_trbl()),
                    );
                    if box_.paint.background_layers.is_empty() {
                        check(
                            "box fill",
                            format!("{:?}", hex(&box_.paint_colors.background)),
                            color(d.box_.color),
                        );
                    }
                    let portrait = part(&["root", "portrait"]);
                    // Undeclared, it follows the manifest; `none` hides it either way.
                    if portrait.display.is_none() {
                        continue;
                    }
                    check(
                        "portrait shown",
                        format!(
                            "{}",
                            portrait.display != Some(nana_ui_core::DisplaySpec::None)
                        ),
                        format!("{}", d.portrait.visible),
                    );
                    check(
                        "portrait size",
                        format!("{:?}", [portrait.width, portrait.height]),
                        format!(
                            "{:?}",
                            d.portrait
                                .size
                                .map(|v| Some(nana_ui_core::LengthSpec::Px(v)))
                        ),
                    );
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} mismatches:\n{}",
            wrong.len(),
            wrong.into_iter().collect::<Vec<_>>().join("\n")
        );
    }
}
