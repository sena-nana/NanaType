//! The canvas's layout target, the layers a preview size hits, and the
//! selection/guides/anchor overlay drawn over the stage.
use super::{Ui, kit, shell};
use crate::canvas;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{Activate, Button, IconButton, Select, SelectChanged, SelectOption, Stack, Text};
use nana_ui::{ButtonKind, icons_tabler as _};
use nana_ui_core::{
    AlignSpec, BorderStyle, ControlSize, LengthSpec, PaintTransform, PointerEventsSpec,
    PositionSpec, RadiusTier, SemanticColorMix, SemanticColorRole, TransformOrigin,
};
use nanatype_theme::{Anchor, anchor_frac, editor};
use std::sync::Arc;

fn tr(ui: Ui, key: &str) -> String {
    let v = ui.now_t(key);
    if v == key {
        super::schema::fallback_t(key).unwrap_or(key).to_owned()
    } else {
        v
    }
}

fn affine(dx: f32, dy: f32, deg: f32, scale: f32) -> PaintTransform {
    let (s, c) = deg.to_radians().sin_cos();
    PaintTransform {
        a: c * scale,
        b: s * scale,
        c: -s * scale,
        d: c * scale,
        e: dx,
        f: dy,
    }
}

/// The base, orientation and breakpoint layers the open skin declares.
fn target_options(ui: Ui) -> Vec<SelectOption> {
    let mut options = vec![
        SelectOption::new("base", ui.now_t("pkgedit-layout-base")),
        SelectOption::new("landscape", ui.now_t("pkgedit-landscape")),
        SelectOption::new("portrait", ui.now_t("pkgedit-portrait")),
    ];
    ui.proj().package_editor.with(|v| {
        if let Some(view) = v
            && let Some(skin) = &view.report.skin
            && let Some(spec) = &skin.dialogue.responsive
        {
            for (i, rule) in spec.rules.iter().enumerate() {
                options.push(SelectOption::new(
                    i.to_string(),
                    format!(
                        "{} {}: ≤{}×{}",
                        ui.now_t("pkgedit-layout-rule"),
                        i + 1,
                        rule.max_width,
                        rule.max_height
                    ),
                ));
            }
        }
    });
    options
}

pub(crate) fn layer_name(ui: Ui, target: &[String]) -> String {
    if target.len() <= 1 {
        ui.now_t("pkgedit-layout-base")
    } else if target.len() == 3 {
        match target[2].as_str() {
            "portrait" => ui.now_t("pkgedit-portrait"),
            "landscape" => ui.now_t("pkgedit-landscape"),
            other => other.to_owned(),
        }
    } else if let Some(idx) = target.get(3).and_then(|s| s.parse::<usize>().ok()) {
        format!("{} {}", ui.now_t("pkgedit-layout-rule"), idx + 1)
    } else {
        ui.now_t("pkgedit-layout-base")
    }
}

/// Logical preview size parsed from `proj.preview_size` with skin default fallback.
pub(crate) fn current_preview_size(ui: Ui, skin: &nanatype_theme::Skin) -> [f32; 2] {
    let size = ui.proj().preview_size.get();
    let default = super::preview::default_size(skin, false);
    [0, 1].map(|i| {
        size[i]
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(default[i])
    })
}

/// Rank of a responsive layer path (`0` = base, `1` = orientation, `2 + i` = rule i).
fn layer_precedence(path: &[String]) -> usize {
    if path.len() <= 1 {
        0
    } else if path.len() == 3 {
        1
    } else if let Some(idx) = path.get(3).and_then(|s| s.parse::<usize>().ok()) {
        2 + idx
    } else {
        0
    }
}

/// Which declaration layer canvas gestures write: base, an orientation or a
/// breakpoint rule, plus auto-match lock toggle and override warning banner.
pub fn target(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let select = widget(Select::new(Some("base")).size(ControlSize::Small))
        .key("editor-layout-target")
        .bind(move |s: &mut Select| {
            let options = target_options(ui);
            if s.options != options {
                s.options = options;
            }
            let target = proj.canvas_target.get();
            let key = if target.len() == 1 {
                "base"
            } else if target.len() == 3 {
                target[2].as_str()
            } else {
                target.get(3).map(String::as_str).unwrap_or("base")
            };
            let value = Some(Arc::from(key));
            if s.value != value {
                s.value = value;
            }
        })
        .on(move |e: &SelectChanged| {
            proj.canvas_auto_target.set(false);
            let target = match e.value.as_ref() {
                "base" => vec!["dialogue".into()],
                "landscape" | "portrait" => {
                    vec!["dialogue".into(), "responsive".into(), e.value.to_string()]
                }
                _ => vec![
                    "dialogue".into(),
                    "responsive".into(),
                    "rules".into(),
                    e.value.to_string(),
                    "layout".into(),
                ],
            };
            proj.canvas_target.set(target);
            if e.value.as_ref() == "portrait" {
                proj.preview_size.set(["300".into(), "600".into()]);
            } else if e.value.as_ref() == "landscape" {
                proj.preview_size.set(["800".into(), "240".into()]);
            }
        });

    let auto_btn = widget(shell::tool(ti::LOCK_OPEN, tr(ui, "pkgedit-layout-auto")))
        .key("editor-layout-auto")
        .bind(move |b: &mut IconButton| {
            let auto = proj.canvas_auto_target.get();
            b.selected = auto;
            let icon = if auto { ti::LOCK_OPEN } else { ti::LOCK };
            if b.icon != icon {
                b.icon = icon;
            }
        })
        .on(move |_: &Activate| {
            let next = !proj.canvas_auto_target.get_untracked();
            proj.canvas_auto_target.set(next);
            if next
                && let Some(view) = proj.package_editor.get_untracked()
                && let Some(skin) = &view.report.skin
            {
                let size = current_preview_size(ui, skin);
                let local = view
                    .documents
                    .get(nanatype_theme::MANIFEST)
                    .and_then(|t| editor::parse_document(t).ok());
                let auto_path = canvas::auto_target_layer(skin, size, local.as_ref());
                proj.canvas_target.set_if_changed(auto_path);
            }
        });

    let banner = dynamic(
        move || {
            (
                proj.canvas_auto_target.get(),
                proj.canvas_target.get(),
                proj.preview_size.get(),
                proj.package_editor
                    .with(|v| v.as_ref().map(|v| Arc::as_ptr(&v.report) as usize)),
            )
        },
        move |(auto, target, _, _)| {
            if *auto {
                return widget(Stack::column(0.)).into_any();
            }
            let Some(view) = proj.package_editor.get_untracked() else {
                return widget(Stack::column(0.)).into_any();
            };
            let Some(skin) = &view.report.skin else {
                return widget(Stack::column(0.)).into_any();
            };
            let size = current_preview_size(ui, skin);
            let local = view
                .documents
                .get(nanatype_theme::MANIFEST)
                .and_then(|t| editor::parse_document(t).ok());
            let deeper = canvas::deepest_matching_layer(skin, size, local.as_ref())
                .map(|(p, _, _)| p)
                .filter(|p| p != target && layer_precedence(p) > layer_precedence(target));
            let Some(deeper_path) = deeper else {
                return widget(Stack::column(0.)).into_any();
            };
            let deeper_label = layer_name(ui, &deeper_path);
            let msg = ui.tr(
                "pkgedit-layout-overridden",
                &[("layer", deeper_label.clone().into())],
            );
            let switch_label = ui.tr(
                "pkgedit-layout-switch-to",
                &[("layer", deeper_label.into())],
            );
            widget(
                Stack::column(0.)
                    .gap_step(kit::gap::step::HAIR)
                    .padding_xy(kit::gap::TIGHT, kit::gap::HAIR)
                    .radius(RadiusTier::Sm)
                    .surface_mix(SemanticColorMix::alpha(
                        SemanticColorRole::Warning,
                        kit::wash::TINT,
                    ))
                    .width(LengthSpec::Fill),
            )
            .key("editor-layout-override-banner")
            .children((
                widget(
                    kit::Type::Caption
                        .text(msg)
                        .color(SemanticColorRole::Warning),
                ),
                widget(
                    Button::new(switch_label)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("editor-layout-switch-btn")
                .on(move |_: &Activate| {
                    proj.canvas_target.set(deeper_path.clone());
                }),
            ))
            .into_any()
        },
    );

    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::HAIR)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::HAIR)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(
                Stack::row(0.)
                    .grow(1.)
                    .shrink(1.)
                    .min_width(LengthSpec::Px(0.)),
            )
            .children(select),
            auto_btn,
        )),
        banner,
    ))
    .into_any()
}

/// The layers the current preview size applies, later ones on top.
fn matched_text(ui: Ui) -> String {
    let proj = ui.proj();
    let Some(skin) = proj
        .package_editor
        .with(|v| v.as_ref().and_then(|v| v.report.skin.clone()))
    else {
        return String::new();
    };
    let [w, h] = current_preview_size(ui, &skin);
    let mut layers = vec![ui.now_t("pkgedit-layout-base")];
    if let Some(spec) = &skin.dialogue.responsive {
        let portrait = nanatype_theme::dialogue_is_portrait(&skin, [w, h]);
        layers.push(ui.now_t(if portrait {
            "pkgedit-portrait"
        } else {
            "pkgedit-landscape"
        }));
        for (i, rule) in spec.rules.iter().enumerate() {
            if w <= rule.max_width
                && h <= rule.max_height
                && rule.portrait.is_none_or(|p| p == portrait)
            {
                layers.push(format!("{} {}", ui.now_t("pkgedit-layout-rule"), i + 1));
            }
        }
    }
    format!(
        "{}: {}",
        ui.now_t("pkgedit-layout-matched"),
        layers.join(" → ")
    )
}

pub fn matched(ui: Ui) -> AnyView {
    widget(
        // One line that gives way: at its natural width it ran on under the
        // inspector.
        kit::Type::Caption
            .text(String::new())
            .style(kit::Type::Caption.one_line())
            .color(SemanticColorRole::Muted)
            .truncating(),
    )
    .key("editor-layout-matched")
    .bind(move |t: &mut Text| {
        let value = matched_text(ui);
        if t.value != value {
            t.value = value;
        }
    })
    .into_any()
}

fn abs_box(x: f32, y: f32, w: f32, h: f32) -> Stack {
    Stack::column(0.)
        .width(LengthSpec::Px(w))
        .height(LengthSpec::Px(h))
        .with_layout(move |l| {
            l.position = PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px(x));
            l.offset_top = Some(LengthSpec::Px(y));
            l.pointer_events = Some(PointerEventsSpec::None);
        })
}

fn square_handle(x: f32, y: f32, size: f32, role: SemanticColorRole) -> AnyView {
    widget(
        abs_box(x - size * 0.5, y - size * 0.5, size, size)
            .surface(role)
            .border(SemanticColorRole::Surface, 1.),
    )
    .into_any()
}

fn circle_handle(x: f32, y: f32, size: f32, role: SemanticColorRole) -> AnyView {
    widget(
        abs_box(x - size * 0.5, y - size * 0.5, size, size)
            .surface(role)
            .border(SemanticColorRole::Surface, 1.)
            .with_layout(move |l| {
                l.border_radius = Some(size * 0.5);
            }),
    )
    .into_any()
}

fn dashed_line(x1: f32, y1: f32, x2: f32, y2: f32, role: SemanticColorRole) -> Option<AnyView> {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 2.0 {
        return None;
    }
    let angle = dy.atan2(dx).to_degrees();
    Some(
        widget(
            Stack::column(0.)
                .width(LengthSpec::Px(len))
                .height(LengthSpec::Px(2.))
                .with_layout(move |l| {
                    l.position = PositionSpec::Absolute;
                    l.offset_left = Some(LengthSpec::Px(x1));
                    l.offset_top = Some(LengthSpec::Px(y1));
                    l.pointer_events = Some(PointerEventsSpec::None);
                    l.border_sides.top_width = Some(1.5);
                    l.border_style = Some(BorderStyle::Dashed);
                    l.paint_colors.border = Some(nana_ui_core::PaintColor::ThemeRole { role });
                    l.transforms.origin = Some(TransformOrigin {
                        x: LengthSpec::Px(0.),
                        y: LengthSpec::Px(0.),
                    });
                    l.transforms.transform = Some(affine(0., 0., angle, 1.));
                }),
        )
        .into_any(),
    )
}

fn element_anchor(skin: &nanatype_theme::Skin, size: [f32; 2], key: &str) -> Option<Anchor> {
    let resolved = nanatype_theme::layout_dialogue(skin, size);
    if let Some(index) = key
        .strip_prefix("decor.")
        .and_then(|s| s.parse::<usize>().ok())
    {
        let dec = resolved.dialogue.decor.get(index)?;
        return dec.inset.is_none().then_some(dec.anchor);
    }
    match key {
        "nameplate" => Some(resolved.dialogue.nameplate.anchor),
        "continue" => Some(resolved.dialogue.continue_.anchor),
        _ => None,
    }
}

pub fn overlay(ui: Ui) -> AnyView {
    dynamic(
        move || {
            let proj = ui.project.get();
            (
                proj.canvas_enabled.get(),
                proj.canvas_selection.get(),
                proj.canvas_geometry.get(),
                proj.canvas_preview
                    .with(|s| s.as_ref().map(|s| Arc::as_ptr(s) as usize)),
                proj.package_editor
                    .with(|v| v.as_ref().map(|v| Arc::as_ptr(&v.report) as usize)),
                proj.preview_size.get(),
            )
        },
        move |(enabled, key, parts, _, _, _)| {
            if !*enabled {
                return widget(Stack::column(0.)).into_any();
            }
            let proj = ui.proj();
            let skin = proj.canvas_preview.get_untracked().or_else(|| {
                proj.package_editor
                    .with_untracked(|v| v.as_ref().and_then(|v| v.report.skin.clone()))
            });
            let canvas_part = parts.iter().find(|p| p.key == "canvas").map(|p| p.rect);
            let mut items: Vec<AnyView> = Vec::new();

            if let (Some(skin), Some(crect)) = (skin.as_ref(), canvas_part) {
                let lsize = canvas::logical_canvas_size(proj, skin);
                let scale = (crect[2] / lsize[0]).max(0.001);
                let [bx, by, bw, bh] = canvas::dialogue_box_logical_rect(skin, lsize);
                let box_s = [
                    crect[0] + bx * scale,
                    crect[1] + by * scale,
                    bw * scale,
                    bh * scale,
                ];

                // 1. 4px snap alignment guides during active drag
                if let Some(guides) = canvas::active_guides() {
                    if let Some(gx) = guides.x {
                        let sx = crect[0] + gx * scale;
                        items.push(
                            widget(
                                abs_box(sx, crect[1], 1.5, crect[3])
                                    .surface(SemanticColorRole::Warning),
                            )
                            .into_any(),
                        );
                    }
                    if let Some(gy) = guides.y {
                        let sy = crect[1] + gy * scale;
                        items.push(
                            widget(
                                abs_box(crect[0], sy, crect[2], 1.5)
                                    .surface(SemanticColorRole::Warning),
                            )
                            .into_any(),
                        );
                    }
                }

                if let Some(sel_key) = key.as_deref() {
                    // 2. Special geometry parts: dialogue root padding guides, tail tip/box
                    if sel_key == "dialogue" {
                        let resolved = nanatype_theme::layout_dialogue(skin, lsize);
                        let pad = resolved.dialogue.padding;
                        let pl = (pad[0].min(bw * 0.25)) * scale;
                        let pt = (pad[1].min(bh * 0.20)) * scale;
                        let pr = (pad[2].min(bw * 0.25)) * scale;
                        let pb = (pad[3].min(bh * 0.20)) * scale;
                        // Outer box highlight
                        items.push(
                            widget(
                                abs_box(box_s[0], box_s[1], box_s[2], box_s[3])
                                    .border(SemanticColorRole::Accent, 1.),
                            )
                            .into_any(),
                        );
                        // 4 dashed padding inset guide lines + drag pills
                        let inner_w = (box_s[2] - pl - pr).max(1.);
                        let inner_h = (box_s[3] - pt - pb).max(1.);
                        let mid_x = box_s[0] + box_s[2] * 0.5;
                        let mid_y = box_s[1] + box_s[3] * 0.5;
                        items.push(
                            widget(
                                abs_box(box_s[0] + pl, box_s[1] + pt, inner_w, inner_h)
                                    .with_layout(|l| {
                                        l.border_sides.top_width = Some(1.);
                                        l.border_sides.right_width = Some(1.);
                                        l.border_sides.bottom_width = Some(1.);
                                        l.border_sides.left_width = Some(1.);
                                        l.border_style = Some(BorderStyle::Dashed);
                                        l.paint_colors.border =
                                            Some(nana_ui_core::PaintColor::ThemeRole {
                                                role: SemanticColorRole::Accent,
                                            });
                                    }),
                            )
                            .into_any(),
                        );
                        items.push(square_handle(box_s[0] + pl, mid_y, 7., SemanticColorRole::Accent));
                        items.push(square_handle(mid_x, box_s[1] + pt, 7., SemanticColorRole::Accent));
                        items.push(square_handle(
                            box_s[0] + box_s[2] - pr,
                            mid_y,
                            7.,
                            SemanticColorRole::Accent,
                        ));
                        items.push(square_handle(
                            mid_x,
                            box_s[1] + box_s[3] - pb,
                            7.,
                            SemanticColorRole::Accent,
                        ));
                    } else if sel_key == "tail" {
                        if let Some((trect, ttip)) = canvas::tail_logical_geometry(skin, lsize) {
                            let sx = crect[0] + trect[0] * scale;
                            let sy = crect[1] + trect[1] * scale;
                            let sw = trect[2] * scale;
                            let sh = trect[3] * scale;
                            items.push(
                                widget(
                                    abs_box(sx, sy, sw, sh).border(SemanticColorRole::Accent, 1.),
                                )
                                .into_any(),
                            );
                            let tip_sx = crect[0] + ttip[0] * scale;
                            let tip_sy = crect[1] + ttip[1] * scale;
                            items.push(circle_handle(
                                tip_sx,
                                tip_sy,
                                9.,
                                SemanticColorRole::AccentStrong,
                            ));
                        }
                    } else if let Some(part) = parts.iter().find(|p| p.key == sel_key) {
                        let [x, y, w, h] = part.rect;
                        // Selection outline
                        items.push(
                            widget(abs_box(x, y, w, h).border(SemanticColorRole::Accent, 1.))
                                .into_any(),
                        );
                        if sel_key.starts_with("decor.") {
                            // 8-way resize handles
                            items.push(square_handle(x, y, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x + w, y, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x, y + h, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x + w, y + h, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x + w * 0.5, y, 6., SemanticColorRole::Accent));
                            items.push(square_handle(x + w * 0.5, y + h, 6., SemanticColorRole::Accent));
                            items.push(square_handle(x, y + h * 0.5, 6., SemanticColorRole::Accent));
                            items.push(square_handle(x + w, y + h * 0.5, 6., SemanticColorRole::Accent));
                            // Top rotation stem + knob
                            items.push(
                                widget(
                                    abs_box(x + w * 0.5 - 0.5, y - 18., 1., 18.)
                                        .surface(SemanticColorRole::Accent),
                                )
                                .into_any(),
                            );
                            items.push(circle_handle(
                                x + w * 0.5,
                                y - 18.,
                                9.,
                                SemanticColorRole::AccentStrong,
                            ));
                        } else if sel_key == "portrait" {
                            items.push(square_handle(x, y, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x + w, y, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x, y + h, 7., SemanticColorRole::Accent));
                            items.push(square_handle(x + w, y + h, 7., SemanticColorRole::Accent));
                        } else {
                            items.push(square_handle(x + w, y + h, 8., SemanticColorRole::Accent));
                        }

                        // 3. Visual Anchor Diamond + Dashed Tether Line
                        if let Some(anchor) = element_anchor(skin, lsize, sel_key) {
                            let [fx, fy] = anchor_frac(anchor);
                            let ax = box_s[0] + fx * box_s[2];
                            let ay = box_s[1] + fy * box_s[3];
                            let ex = x + fx * w;
                            let ey = y + fy * h;
                            if let Some(tether) =
                                dashed_line(ax, ay, ex, ey, SemanticColorRole::Accent)
                            {
                                items.push(tether);
                            }
                            items.push(
                                widget(
                                    abs_box(ax - 4., ay - 4., 8., 8.)
                                        .surface(SemanticColorRole::AccentStrong)
                                        .border(SemanticColorRole::Surface, 1.)
                                        .with_layout(|l| {
                                            l.transforms.transform = Some(affine(0., 0., 45., 1.));
                                        }),
                                )
                                .into_any(),
                            );
                        }
                    }
                }
            } else if let Some([x, y, w, h]) = key
                .as_ref()
                .and_then(|key| parts.iter().find(|p| &p.key == key))
                .map(|p| p.rect)
            {
                items.push(
                    widget(abs_box(x, y, w, h).border(SemanticColorRole::Accent, 1.))
                        .children(widget(
                            Stack::column(0.)
                                .width(LengthSpec::Px(8.))
                                .height(LengthSpec::Px(8.))
                                .surface(SemanticColorRole::Accent)
                                .with_layout(|l| {
                                    l.position = PositionSpec::Absolute;
                                    l.offset_right = Some(LengthSpec::Px(-4.));
                                    l.offset_bottom = Some(LengthSpec::Px(-4.));
                                }),
                        ))
                        .into_any(),
                );
            }

            if items.is_empty() {
                return widget(Stack::column(0.)).into_any();
            }
            widget(Stack::column(0.).with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_left = Some(LengthSpec::Px(0.));
                l.offset_top = Some(LengthSpec::Px(0.));
                l.offset_right = Some(LengthSpec::Px(0.));
                l.offset_bottom = Some(LengthSpec::Px(0.));
                l.pointer_events = Some(PointerEventsSpec::None);
            }))
            .children(items)
            .into_any()
        },
    )
    .into_any()
}
