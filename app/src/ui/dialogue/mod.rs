//! The dialogue box.
//!
//! One builder draws the typewriter, the input editor's box and the history
//! bubbles, so they cannot drift apart. The text itself is a single NanaUI
//! rich text node (a `RichTextView`, or the `RichTextEditor` in the input
//! window) built from the document by [`super::rich`]; the typewriter reveal
//! and the per-character effects are glyph presentation evaluated on the GPU,
//! so nothing reshapes while a line plays.

mod chrome;
mod text_node;
mod track;

pub use chrome::{
    BoxCtx, DialogueScope, Source, dialogue_box, dialogue_content, dialogue_continue,
    dialogue_decor, dialogue_frame, dialogue_nameplate, dialogue_portrait, dialogue_reply,
    dialogue_shaders, dialogue_surface, dialogue_sweep, dialogue_tail, dialogue_text, preview_box,
};
pub(crate) use chrome::{canvas_size, decor, empty_placeholder, vertical_text};
pub use text_node::{Base, Timing, document, has_effects, resolve_entrance};
pub(crate) use track::fresh_preview_line;
pub use track::{
    DisplayPresence, DisplayTrackState, display_animating, display_compositor_needs_tick,
    frame_demand,
};

/// Merge template defaults, optional preset / lyrics flags, and per-overlay overrides.
pub(crate) fn build_scene_params(
    spec: &nanatype_theme::TemplateSpec,
    preset: Option<&str>,
    show_secondary: Option<bool>,
    single_line: Option<bool>,
    overrides: &std::collections::BTreeMap<String, nanatype_model::ParamValue>,
) -> std::sync::Arc<std::collections::BTreeMap<String, nanatype_model::ParamValue>> {
    use nanatype_model::ParamValue;

    let mut params: std::collections::BTreeMap<String, ParamValue> = spec
        .params
        .iter()
        .filter_map(|(k, p)| Some((k.clone(), p.default.clone()?)))
        .collect();
    if let Some(preset_name) = preset
        && let Some(preset_spec) = spec.presets.get(preset_name)
    {
        for (k, v) in &preset_spec.values {
            params.insert(k.clone(), v.clone());
        }
    }
    if let Some(sec) = show_secondary
        && spec.params.contains_key("show_secondary")
    {
        params.insert("show_secondary".to_owned(), ParamValue::Bool(sec));
    }
    if let Some(single) = single_line
        && spec.params.contains_key("mode")
    {
        params.insert(
            "mode".to_owned(),
            ParamValue::Text(if single { "single" } else { "scroll" }.to_owned()),
        );
    }
    for (k, v) in overrides {
        params.insert(k.clone(), v.clone());
    }
    std::sync::Arc::new(params)
}

/// The template a broadcast window renders: the overlay's chosen template, or
/// `standard` (the skin's own, lowered from Schema 3 when it declares none)
/// when none is chosen or the chosen one is gone.
pub fn window_template(
    ui: super::Stage,
    skin: &nanatype_theme::Skin,
    chosen: Option<&str>,
    standard: &str,
) -> std::sync::Arc<nanatype_theme::TemplateSpec> {
    window_template_with_policy(ui, skin, chosen, standard, false)
}

/// Like [`window_template`], honoring `force_universal` to bypass skin
/// `overrides` templates in favor of universal built-in or external templates.
pub fn window_template_with_policy(
    ui: super::Stage,
    skin: &nanatype_theme::Skin,
    chosen: Option<&str>,
    standard: &str,
    force_universal: bool,
) -> std::sync::Arc<nanatype_theme::TemplateSpec> {
    let external = ui.external_templates.get();
    let resolved = crate::canvas::resolve_window_template(
        chosen,
        standard,
        skin,
        Some(&*external),
        force_universal,
    );
    std::sync::Arc::new(resolved.spec.clone())
}

/// The local display window's scene template (the skin's dialogue box unless
/// the overlay picks another) and plugin views.
pub fn display_window(ui: super::Ui) -> impl nana_ui::runtime::view::IntoView {
    use std::sync::Arc;

    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::{IntoView, dynamic, signal, widget};
    use nanatype_theme::TEMPLATE_DIALOGUE;

    widget(Stack::column(0.)).children((
        dynamic(
            move || {
                let (tmpl, params, force_universal, single_line, vertical) = ui.settings.with(|s| {
                    let skin_vert = ui
                        .skin
                        .with(|sk| crate::canvas::Canvas::Display.vertical_text(s, &sk));
                    (
                        s.overlays.display.template.clone(),
                        s.overlays.display.template_params.clone(),
                        s.overlays.display.force_universal_template,
                        s.skin.single_line,
                        skin_vert,
                    )
                });
                let skin_ptr = ui.skin.with(|sk| Arc::as_ptr(&sk) as usize);
                let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(&et) as usize);
                (tmpl, params, force_universal, single_line, vertical, skin_ptr, ext_ptr)
            },
            move |&(ref overlay_tmpl, ref overlay_params, force_universal, single_line, vertical, _, _)| {
                let skin = ui.skin.get();
                let tmpl = window_template_with_policy(
                    *ui,
                    &skin,
                    overlay_tmpl.as_deref(),
                    TEMPLATE_DIALOGUE,
                    force_universal,
                );
                let params =
                    build_scene_params(&tmpl, None, None, Some(single_line), overlay_params);
                super::scene::render_scene(super::scene::SceneInput {
                    stage: *ui,
                    skin,
                    template: tmpl,
                    params,
                    urls: ui.asset_urls.get(),
                    media: ui.media_scene,
                    lyrics: ui.lyrics_scene,
                    display: ui.display,
                    history: ui.history,
                    partner: ui.partner_scene,
                    size: ui.display_size,
                    single_line: signal(single_line),
                    is_vertical: signal(vertical),
                    dialogue_source: crate::ui::dialogue::Source::Display,
                    script_package: None,
                })
            },
        )
        .into_any(),
    ))
}

/// The independent lyrics window's dialogue box or declarative scene template.
pub fn lyrics_window(ui: super::Ui) -> impl nana_ui::runtime::view::IntoView {
    use std::sync::Arc;

    use nana_ui::runtime::view::{dynamic, signal};
    use nanatype_settings::{LyricsDisplayMode, LyricsSecondaryLine};

    dynamic(
        move || {
            let skin = ui.lyrics_skin.get();
            let (
                display_mode,
                preset,
                show_secondary,
                single_line,
                vertical,
                overlay_template,
                overlay_params,
                force_universal,
            ) = ui.settings.with(|s| {
                (
                    s.lyrics.display_mode,
                    s.lyrics.now_playing_preset.clone(),
                    s.lyrics.secondary_line != LyricsSecondaryLine::Off,
                    s.lyrics.single_line.resolve(s.skin.single_line),
                    crate::canvas::Canvas::Lyrics.vertical_text(s, &skin),
                    s.overlays.lyrics.template.clone(),
                    s.overlays.lyrics.template_params.clone(),
                    s.overlays.lyrics.force_universal_template,
                )
            });
            let skin_ptr = Arc::as_ptr(&skin) as usize;
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(&et) as usize);
            let urls_ptr = ui.lyrics_urls.with(|u| Arc::as_ptr(&u) as usize);
            (
                display_mode,
                preset,
                show_secondary,
                single_line,
                vertical,
                overlay_template,
                overlay_params,
                force_universal,
                skin_ptr,
                ext_ptr,
                urls_ptr,
            )
        },
        move |&(
            display_mode,
            ref preset,
            show_secondary,
            single_line,
            vertical,
            _,
            ref overlay_params,
            _,
            _,
            _,
            _,
        )| {
            let skin = ui.lyrics_skin.get();
            let external = ui.external_templates.get();
            let resolved = ui.settings.with(|s| {
                crate::canvas::resolve_lyrics_template(s, &skin, Some(&*external))
            });

            let preset_opt = (display_mode == LyricsDisplayMode::NowPlaying).then_some(preset.as_str());
            let mode_opt = (display_mode == LyricsDisplayMode::Lyrics).then_some(single_line);
            let params = build_scene_params(
                &resolved.spec,
                preset_opt,
                Some(show_secondary),
                mode_opt,
                overlay_params,
            );
            let template = Arc::new(resolved.spec.clone());

            super::scene::render_scene(super::scene::SceneInput {
                stage: ui.lyrics_display(),
                skin,
                template,
                params,
                urls: ui.lyrics_urls.get(),
                media: ui.media_scene,
                lyrics: ui.lyrics_scene,
                display: ui.lyrics_display,
                history: ui.history,
                partner: ui.partner_scene,
                size: ui.lyrics_size,
                single_line: signal(single_line),
                is_vertical: signal(vertical),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package: None,
            })
        },
    )
}

/// A dynamic custom scene overlay window driven by `settings.overlays.custom`.
pub fn custom_overlay_window(
    ui: super::Ui,
    custom_id: String,
) -> impl nana_ui::runtime::view::IntoView {
    use std::sync::Arc;

    use nana_ui::runtime::{SizeChanged, Stack};
    use nana_ui::runtime::view::{IntoView, dynamic, signal, widget};
    use nanatype_settings::CaptureBackground;

    let size_sig = signal([420.0_f32, 140.0]);
    let cid_key = custom_id.clone();
    let cid_build = custom_id;

    dynamic(
        move || {
            let cfg = ui
                .settings
                .with(|s| s.overlays.custom.iter().find(|c| c.id == cid_key).cloned());
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(&et) as usize);
            let skin_ptr = ui.custom_overlay_skins.with(|m| {
                m.get(&cid_key)
                    .map(|(sk, urls)| (Arc::as_ptr(sk) as usize, Arc::as_ptr(urls) as usize))
            });
            let main_ptr = ui.skin.with(|sk| Arc::as_ptr(&sk) as usize);
            let urls_ptr = ui.asset_urls.with(|u| Arc::as_ptr(&u) as usize);
            (cfg, ext_ptr, skin_ptr, main_ptr, urls_ptr)
        },
        move |(cfg, _, _, _, _)| {
            let Some(cfg) = cfg.as_ref() else {
                return widget(Stack::column(0.0)).into_any();
            };
            let (skin, urls) = ui
                .custom_overlay_skins
                .with_untracked(|m| m.get(&cid_build).cloned())
                .unwrap_or_else(|| (ui.skin.get(), ui.asset_urls.get()));
            let external = ui.external_templates.get();
            let Some(resolved) = crate::canvas::resolve_overlay_template(
                &cfg.template,
                &skin,
                Some(&*external),
                cfg.overlay.force_universal_template,
            ) else {
                return widget(Stack::column(0.0)).into_any();
            };
            let initial_size = cfg.overlay.size.unwrap_or_else(|| {
                let pad = resolved.spec.overscan * 2.0;
                [
                    resolved.spec.default_size[0] + pad,
                    resolved.spec.default_size[1] + pad,
                ]
            });
            size_sig.set_if_changed(
                ui.custom_overlay_sizes
                    .with_untracked(|s| s.get(&cid_build).copied())
                    .unwrap_or(initial_size),
            );
            let params = build_scene_params(
                &resolved.spec,
                None,
                None,
                None,
                &cfg.overlay.template_params,
            );
            let tmpl = Arc::new(resolved.spec.clone());
            let bg = match cfg.overlay.background {
                CaptureBackground::Transparent => None,
                CaptureBackground::Chroma { color } => Some(color),
            };
            let vertical = cfg.overlay.vertical_text && skin.dialogue.responsive.is_some();
            let script_package = ui
                .external_template_owners
                .with_untracked(|owners| owners.get(&resolved.id).cloned());
            let scene = super::scene::render_scene(super::scene::SceneInput {
                stage: ui.mirror(),
                skin,
                template: tmpl,
                params,
                urls,
                media: ui.media_scene,
                lyrics: ui.lyrics_scene,
                display: ui.display,
                history: ui.history,
                partner: ui.partner_scene,
                size: size_sig,
                single_line: signal(false),
                is_vertical: signal(vertical),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
            });
            widget(Stack::fill_column(0.0).with_layout(move |l| {
                if let Some(color) = bg {
                    l.paint_colors.background =
                        Some(nana_ui_core::PaintColor::srgb(super::c(color)));
                }
            }))
            .on(move |e: &SizeChanged| {
                size_sig.set_if_changed([e.width, e.height]);
            })
            .children(scene)
            .into_any()
        },
    )
}

#[cfg(test)]
mod decor_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::widget;
    use nana_ui_core::{LengthSpec, PositionSpec};
    use nanatype_core::Reveal;
    use nanatype_model::Overflow;
    use nanatype_theme::{DecorLayer, anchor_frac};

    use super::super::Stage;
    use super::super::overflow;
    use super::chrome::nameplate;

    #[test]
    fn below_shader_decor_is_not_duplicated_across_decor_and_shader_art() {
        let mut skin = nanatype_theme::Skin::default();
        skin.dialogue.decor.push(nanatype_theme::DecorSpec {
            layer: DecorLayer::Below,
            shader: Some("glow".into()),
            ..Default::default()
        });
        skin.dialogue.decor.push(nanatype_theme::DecorSpec {
            layer: DecorLayer::Below,
            shader: None,
            ..Default::default()
        });
        let resolved = skin.resolve_dialogue((920.0, 220.0));
        let non_shader_below = resolved
            .dialogue
            .decor
            .iter()
            .filter(|d| d.layer == DecorLayer::Below && d.shader.is_none())
            .count();
        let shader_below = resolved
            .dialogue
            .decor
            .iter()
            .filter(|d| d.layer == DecorLayer::Below && d.shader.is_some())
            .count();
        assert_eq!(non_shader_below, 1);
        assert_eq!(shader_below, 1);
    }

    #[test]
    fn artwork_nameplates_shrink_the_text_before_the_ornament_strip() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for theme in [
            "gothic",
            "celestial",
            "forest",
            "tidal",
            "lantern",
            "citrus",
        ] {
            let skin = registry.load(&format!("nanatype.{theme}")).unwrap().skin;
            let ui = Stage::new(
                Arc::new(nanatype_settings::Settings::default()),
                skin.clone(),
                crate::i18n::Locale::ZhCn,
            );
            for name in ["奈奈", "奈奈与联机伙伴・A Very Long Speaker Name"] {
                let ctx = BoxCtx {
                    skin: skin.clone(),
                    urls: Arc::new(HashMap::new()),
                    source: Source::Preview,
                    preview_name: name.into(),
                };
                let resolved = skin.resolve_dialogue((528.0, 220.0));
                let right_pad = resolved.dialogue.padding[2];
                let plate_size = resolved.dialogue.nameplate.size;
                let id = DocumentId::new(1).unwrap();
                let mut doc = RuntimeDocument::new(id);
                doc.context_mut()
                    .mount_view_root(id, move || {
                        widget(
                            Stack::column(0.)
                                .width(LengthSpec::Px(528.))
                                .height(LengthSpec::Px(220.))
                                .with_layout(|l| l.position = PositionSpec::Relative),
                        )
                        .children(nameplate(ui, &ctx, &resolved))
                    })
                    .unwrap();
                let mut session = RuntimeAgentSession::new(doc, 528, 220).unwrap();
                session.screenshot_rgba().unwrap();
                let label = session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| n.label.as_deref() == Some(name))
                    .expect("nameplate text keeps its accessible name");
                assert!(label.bounds.width > 0., "{theme}: name is visible");
                assert!(
                    label.bounds.x + label.bounds.width <= 528. - right_pad + 2.,
                    "{theme}: name extends into the ornament strip: {:?}",
                    label.bounds
                );
                if name == "奈奈" {
                    assert!(
                        label.bounds.width < plate_size * 3.,
                        "{theme}: short names keep their natural width"
                    );
                }
            }
        }
    }

    /// Vertical-rl text starts at the top right: the name plate heads the
    /// first column there, whole and upright beside the body, and goes back
    /// over the first line when the switch is off. Set to the left, it
    /// closes the last column instead, a plate pinned to the right edge
    /// included.
    #[test]
    fn vertical_text_heads_its_first_column_with_the_name_plate() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;
        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut failures = Vec::new();
        for (entry, portrait) in registry
            .entries()
            .iter()
            .flat_map(|e| [(e, false), (e, true)])
        {
            let skin = registry.load(&entry.id).unwrap().skin;
            // The skin's own size, or a tall window where its portrait
            // layout usually pins the plate to the right edge.
            let [w, h] = if portrait {
                [400, 720]
            } else {
                skin.dialogue
                    .region
                    .map(|v| (v + 2.0 * skin.dialogue.overscan) as u32)
            };
            let ui = Stage::new(
                Arc::new(nanatype_settings::Settings::default()),
                skin.clone(),
                crate::i18n::Locale::ZhCn,
            );
            let text = nanatype_markup::parse("晚上好！今天也谢谢你来～").doc;
            ui.display.update(|v| {
                let v = Arc::make_mut(v);
                v.empty = false;
                v.reveal = Reveal::full(text.unit_count() as u32);
                v.doc = Arc::new(text);
                v.speaker.name = "奈奈".into();
            });
            if portrait {
                ui.display_size.set([w as f32, h as f32]);
            }
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, w, h).unwrap();
            // A pinned plate's gap to the text on the right, which the left
            // side mirrors.
            let mut right_gap = None;
            for (vertical, left) in [(true, false), (false, false), (true, true), (true, false)] {
                ui.settings.update(|s| {
                    let o = &mut Arc::make_mut(s).overlays.display;
                    o.vertical_text = vertical;
                    o.vertical_name_side = if left {
                        nanatype_settings::NameSide::Left
                    } else {
                        nanatype_settings::NameSide::Right
                    };
                });
                session.flush().unwrap();
                let resolved = skin.resolve_dialogue((w as f32, h as f32)).dialogue;
                let p = &resolved.nameplate;
                if !p.visible {
                    continue;
                }
                let plates: Vec<_> = session
                    .accessibility_dump()
                    .into_iter()
                    .filter(|n| n.label.as_deref() == Some("奈奈"))
                    .collect();
                assert_eq!(plates.len(), 1, "{}: one name plate", entry.id);
                let name = plates[0].bounds.clone();
                let port = session
                    .document()
                    .context()
                    .world()
                    .layout_box(ui.text_port.get_untracked().unwrap())
                    .unwrap();
                let mut check = |ok: bool, what: &str| {
                    if !ok {
                        failures.push(format!(
                            "{} {w}x{h} vertical={vertical} left={left}: {what}: name={name:?} body={port:?}",
                            entry.id
                        ));
                    }
                };
                if !vertical {
                    // A portrait layout may pin the plate beside the text.
                    check(
                        portrait || name.y + name.height <= port.y + 2.,
                        "a horizontal plate stays over the first line",
                    );
                    continue;
                }
                if anchor_frac(p.anchor)[0] >= 1.0 {
                    if left {
                        // A one-sided box border stays where it is.
                        let gap = port.x - (name.x + name.width);
                        check(
                            right_gap.is_some_and(|g: f32| (g - gap).abs() <= p.size * 0.5),
                            &format!("a pinned plate mirrors its right gap {right_gap:?}"),
                        );
                    } else {
                        right_gap = Some(name.x - (port.x + port.width));
                    }
                    continue;
                }
                if left {
                    check(
                        name.x + name.width <= port.x + 1.,
                        "the plate closes the columns on the left",
                    );
                }
                check(
                    name.height >= p.size * 1.8 && name.width < p.size * 1.6,
                    "the whole name runs down the plate",
                );
                if !left {
                    check(
                        name.x >= port.x + port.width - 1.,
                        "the plate heads the columns from the right",
                    );
                }
                check(
                    (name.y - port.y).abs() <= p.padding[0] + p.size * 0.5 + 2.,
                    "the name starts level with the columns",
                );
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn responsive_resize_keeps_the_text_node_schedule_and_track_independence() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*registry.load("nanatype.halo").unwrap().skin).clone();
        skin.dialogue.overflow = Overflow::Scroll;
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(skin),
            crate::i18n::Locale::ZhCn,
        );
        let text = nanatype_markup::parse(&format!(
            "[at=42 name=奈奈] [sticker=nana/heart]{}",
            "中文竖排：你好，世界！Hello 2026。[b]字体[/b]与[ruby=かんじ]漢字[/ruby]。\n"
                .repeat(15)
        ))
        .doc;
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.doc = Arc::new(text);
            v.reveal = Reveal::full(600);
            v.reply = Some(nanatype_model::ChatRef::new(
                nanatype_model::ChatUser {
                    name: "这是一位名字非常长的观众 Hello 2026".into(),
                    ..Default::default()
                },
                "这是一条回复引用：中文标点，Hello 2026！需要跟随正文方向变化。",
                nanatype_model::SourceKind::Chat,
            ));
        });
        let original = ui.display.get_untracked();
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || dialogue_box(ui, Source::Display))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 760, 220).unwrap();
        session.flush().unwrap();
        let node = ui.text_node.get_untracked().unwrap();
        let quote_ids: Vec<_> = session
            .accessibility_dump()
            .into_iter()
            .filter(|n| {
                n.agent_path.as_deref().is_some_and(|p| {
                    p.ends_with("reply-quote-name") || p.ends_with("reply-quote-text")
                })
            })
            .map(|n| n.id)
            .collect();
        assert_eq!(quote_ids.len(), 2, "quote name and text are mounted");
        let presentation = session
            .document()
            .context()
            .world()
            .glyph_presentation(node)
            .cloned();
        for (w, h, vertical) in [
            (300, 600, true),
            (400, 400, false),
            (400, 401, true),
            (1200, 120, false),
            (300, 1200, false),
            (760, 220, true),
            (760, 220, false),
        ] {
            ui.settings
                .update(|s| Arc::make_mut(s).overlays.display.vertical_text = vertical);
            session.set_viewport(w, h, 1.0).unwrap();
            session.flush().unwrap();
            assert_eq!(ui.text_node.get_untracked(), Some(node));
            let world = session.document().context().world();
            for &id in &quote_ids {
                let quote_node = nana_ui::runtime::StableNodeId::new(id).unwrap();
                let (_, quote_layout) = world.text_layout(quote_node).unwrap();
                assert_eq!(
                    quote_layout.is_vertical(),
                    vertical,
                    "reply quote follows its display's writing mode"
                );
                if vertical {
                    let q = world.layout_box(quote_node).unwrap();
                    let port = world
                        .layout_box(ui.text_port.get_untracked().unwrap())
                        .unwrap();
                    assert!(
                        q.x >= port.x + port.width - 1.,
                        "vertical reply must sit to the right of the body: quote={q:?}, body={port:?}"
                    );
                    assert!(
                        q.y >= port.y - 1. && q.y + q.height <= port.y + port.height + 1.,
                        "reply remains inside the text viewport"
                    );
                }
            }
            assert_eq!(world.glyph_presentation(node), presentation.as_ref());
            let style = &world.node_style(node).unwrap().layout;
            assert_eq!(
                style.writing_mode,
                Some(if vertical {
                    nana_ui_core::WritingModeSpec::VerticalRl
                } else {
                    nana_ui_core::WritingModeSpec::HorizontalTb
                })
            );
            let (_, layout) = world.text_layout(node).unwrap();
            assert!(layout.lines.len() > 1);
            if vertical {
                assert!(
                    world.layout_box(node).unwrap().width + 0.5 >= layout.physical_size().0,
                    "the full column stack must own the inline-object coordinate space: body={:?}, physical={:?}, viewport={w}x{h}",
                    world.layout_box(node),
                    layout.physical_size()
                );
                let port = world
                    .layout_box(ui.text_port.get_untracked().unwrap())
                    .unwrap();
                let body = world.layout_box(node).unwrap();
                assert!(
                    port.width > w as f32 * 0.3,
                    "reply must leave space for the body: {port:?}"
                );
                assert!(
                    (body.height - port.height).abs() < 1.0,
                    "columns must wrap at the actual text viewport height"
                );
                assert!(
                    (body.x + body.width - port.x - port.width).abs() < 1.0,
                    "column stack must anchor right for {w}x{h}: body={body:?}, port={port:?}, physical={:?}",
                    layout.physical_size()
                );
                let writing = nana_ui_core::WritingContext::new(
                    nana_ui_core::WritingModeSpec::VerticalRl,
                    nana_ui_core::DirSpec::Ltr,
                );
                let physical = |i: usize| {
                    let b = layout.lines[i].bounds;
                    writing.line_rect_to_page((b.x, b.y, b.width, b.height), port.width)
                };
                assert!(physical(0).0 > physical(1).0, "columns must advance left");
                assert!(physical(0).3 > physical(0).2);
            }
            assert!(Arc::ptr_eq(&ui.display.get_untracked(), &original));
            ui.settings
                .update(|s| Arc::make_mut(s).overlays.display.size = Some([w as f32, h as f32]));
            session.flush().unwrap();
            assert_eq!(ui.text_node.get_untracked(), Some(node));
        }
    }

    #[test]
    fn following_the_typing_scrolls_a_mention_label_fully_out_of_view() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;
        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            registry.load("nanatype.bubble").unwrap().skin,
            crate::i18n::Locale::ZhCn,
        );
        let text = nanatype_markup::parse("[at=1001 name=星野ほたる] 晚上好！今天也谢谢你来～").doc;
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.reveal = Reveal::full(text.unit_count() as u32);
            v.doc = Arc::new(text);
            v.reply = Some(nanatype_model::ChatRef::new(
                nanatype_model::ChatUser {
                    name: "星野ほたる".into(),
                    ..Default::default()
                },
                "主播晚上好！今天打什么字呀",
                nanatype_model::SourceKind::Chat,
            ));
        });
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || dialogue_box(ui, Source::Display))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 300, 240).unwrap();
        session.flush().unwrap();
        let world = session.document().context().world();
        let (_, layout) = world
            .text_layout(ui.text_node.get_untracked().unwrap())
            .unwrap();
        let port = world
            .layout_box(ui.text_port.get_untracked().unwrap())
            .unwrap();
        let label = layout.objects.first().expect("the mention is laid out");
        let lines = overflow::line_spans(layout);
        let last = lines.len() - 1;
        let scroll = overflow::scroll_target(&lines, last, port.height);
        assert!(
            scroll > 0.0,
            "the line overflows the box: {lines:?}, {port:?}"
        );
        assert!(
            label.rect.y + label.rect.height <= scroll,
            "the label's bottom edge is still in view: {label:?}, scrolled to {scroll}"
        );
        assert!(lines[last].bottom - scroll <= port.height + 0.5);
    }

    #[test]
    fn single_line_mode_hides_chrome_and_keeps_compact_height_across_all_builtins() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        assert!(registry.entries().len() >= 25);
        for entry in registry.entries() {
            let mut skin = (*registry.load(&entry.id).unwrap().skin).clone();
            skin.dialogue.overflow = Overflow::Ticker;
            let ui = Stage::new(
                Arc::new(nanatype_settings::Settings::default()),
                Arc::new(skin),
                crate::i18n::Locale::ZhCn,
            );
            let text = nanatype_markup::parse("你好，世界！").doc;
            ui.display.update(|v| {
                let v = Arc::make_mut(v);
                v.empty = false;
                v.reveal = Reveal::full(text.unit_count() as u32);
                v.doc = Arc::new(text);
                v.speaker.name = "奈奈".into();
                v.speaker.avatar = Some("blob:avatar-1".into());
                v.reply = Some(nanatype_model::ChatRef::new(
                    nanatype_model::ChatUser {
                        name: "观众".into(),
                        ..Default::default()
                    },
                    "回复内容",
                    nanatype_model::SourceKind::Chat,
                ));
            });
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 920, 230).unwrap();
            session.flush().unwrap();

            let dump = session.accessibility_dump();
            assert!(
                !dump.iter().any(|n| n.label.as_deref() == Some("奈奈")),
                "{}: nameplate text must be absent in single-line mode",
                entry.id
            );
            assert!(
                !dump.iter().any(|n| {
                    n.agent_path.as_deref().is_some_and(|p| {
                        p.ends_with("dialogue-nameplate")
                            || p.ends_with("dialogue-portrait")
                            || p.ends_with("reply-quote-name")
                            || p.ends_with("reply-quote-text")
                    })
                }),
                "{}: nameplate, portrait, and reply quote must be hidden",
                entry.id
            );

            let world = session.document().context().world();
            let port = world
                .layout_box(ui.text_port.get_untracked().unwrap())
                .unwrap();
            let resolved = ui
                .skin
                .with_untracked(|s| s.resolve_dialogue((920.0, 230.0)));
            let line_h = resolved.dialogue.text.size * resolved.dialogue.text.line_height;
            let expected_h = line_h + resolved.dialogue.padding[1] + resolved.dialogue.padding[3];
            assert!(
                port.height <= line_h + 12.0 && expected_h <= 110.0,
                "{}: compact single-line height exceeded (port={port:?}, line_h={line_h}, pad={:?})",
                entry.id,
                resolved.dialogue.padding
            );
        }
    }

    #[test]
    fn single_line_mode_adapts_width_centers_and_scrolls_overflow_on_ticker() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};

        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*registry.load("nanatype.halo").unwrap().skin).clone();
        skin.dialogue.overflow = Overflow::Ticker;
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(skin),
            crate::i18n::Locale::ZhCn,
        );
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || dialogue_box(ui, Source::Display))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 920, 230).unwrap();

        let set_line = |line: &str| {
            let parsed = nanatype_markup::parse(line).doc;
            let units = parsed.unit_count() as u32;
            ui.display.update(|v| {
                let v = Arc::make_mut(v);
                v.empty = false;
                v.line = Some(nanatype_model::LineId(v.revision + 1));
                v.reveal = Reveal::full(units);
                v.doc = Arc::new(parsed);
                v.revision += 1;
            });
        };

        let measure_port = |session: &mut RuntimeAgentSession| {
            session.flush().unwrap();
            let world = session.document().context().world();
            world
                .layout_box(ui.text_port.get_untracked().unwrap())
                .unwrap()
        };

        set_line("嗨");
        let short = measure_port(&mut session);

        set_line("晚上好！今天也谢谢你来直播间～");
        let medium = measure_port(&mut session);

        let long_text = "这是一段非常长非常长的单行字幕测试文本，用来验证当文字超出窗口宽度上限之后会通过横向滚动继续推进显示，不会换行也不会裁切出界，并且可以随时回到短句宽度。";
        set_line(long_text);
        let long = measure_port(&mut session);

        assert!(
            short.width > 0.0 && short.width < medium.width,
            "short={short:?} must be narrower than medium={medium:?}"
        );
        assert!(
            medium.width <= long.width && long.width <= 920.0,
            "medium={medium:?} must not exceed overflowing long={long:?}"
        );

        let resolved = ui
            .skin
            .with_untracked(|s| s.resolve_dialogue((920.0, 230.0)));
        let pad_bias = (resolved.dialogue.padding[0] - resolved.dialogue.padding[2]) * 0.5;
        let short_center = short.x + short.width * 0.5 - pad_bias;
        let medium_center = medium.x + medium.width * 0.5 - pad_bias;
        assert!(
            (short_center - 460.0).abs() < 4.0,
            "short box must be horizontally centered: port={short:?}, center={short_center}"
        );
        assert!(
            (medium_center - 460.0).abs() < 4.0,
            "medium box must be horizontally centered: port={medium:?}, center={medium_center}"
        );
        assert!(
            ((short.y + short.height * 0.5) - 115.0).abs() < 8.0,
            "short box must be vertically centered: port={short:?}"
        );

        // Long overflowing text triggers overflow::inline_measure with target() > 0.0.
        let view = ui.display.get_untracked();
        let at_ms = vec![
            Some(0);
            unicode_segmentation::UnicodeSegmentation::graphemes(long_text, true)
                .count()
        ];
        let page = overflow::PageText {
            key: overflow::PageKey::of(&view),
            text_len: long_text.len(),
            text_trimmed: long_text.trim_end().len(),
            glyphs: overflow::glyphs(long_text, &at_ms),
        };
        let world = session.document().context().world();
        let (_, layout) = world
            .text_layout(ui.text_node.get_untracked().unwrap())
            .unwrap();
        let lines = overflow::line_spans(layout);
        assert_eq!(lines.len(), 1, "ticker text stays on a single line");
        let inline = overflow::inline_measure(layout, &lines, &page, u64::MAX, long.width)
            .expect("inline measure available");
        assert!(
            inline.target() > 0.0,
            "overflowing ticker line must scroll horizontally: {inline:?}"
        );

        // Resizing display viewport and returning from overflowing to short shrinks back cleanly.
        session.set_viewport(640, 200, 1.0).unwrap();
        set_line("嗨");
        let shrunk = measure_port(&mut session);
        assert!(
            (shrunk.width - short.width).abs() < 2.0,
            "returning to short text must shrink back: short={short:?}, shrunk={shrunk:?}"
        );

        // Toggling vertical_text keeps a non-collapsed vertical layout.
        ui.settings
            .update(|s| Arc::make_mut(s).overlays.display.vertical_text = true);
        let vertical_port = measure_port(&mut session);
        assert!(
            vertical_port.height > 100.0 && vertical_port.width > 0.0,
            "vertical_text in ticker mode must not collapse: {vertical_port:?}"
        );
    }

    #[test]
    fn single_line_mode_shrinks_and_centers_text_light_and_scramble_overlays() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for skin_id in ["nanatype.machine_learning", "nanatype.sonnet"] {
            let mut skin = (*registry.load(skin_id).unwrap().skin).clone();
            skin.dialogue.overflow = Overflow::Ticker;
            let mut settings = nanatype_settings::Settings::default();
            settings.skin.advanced_effects = true;
            let ui = Stage::new(
                Arc::new(settings),
                Arc::new(skin),
                crate::i18n::Locale::ZhCn,
            );
            ui.reduced_motion.set(false);
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 920, 230).unwrap();

            let mut measure = |line: &str| {
                let parsed = nanatype_markup::parse(line).doc;
                let units = parsed.unit_count() as u32;
                ui.display.update(|v| {
                    let v = Arc::make_mut(v);
                    v.empty = false;
                    v.line = Some(nanatype_model::LineId(v.revision + 1));
                    v.reveal = Reveal::full(units);
                    v.doc = Arc::new(parsed);
                    v.revision += 1;
                });
                session.flush().unwrap();
                session
                    .document()
                    .context()
                    .world()
                    .layout_box(ui.text_port.get_untracked().unwrap())
                    .unwrap()
            };

            let short = measure("你好");
            let medium = measure("晚上好！今天也谢谢你来直播间～");
            assert!(
                short.width > 0.0 && short.width < medium.width && medium.width < 800.0,
                "{skin_id}: overlay must shrink-wrap text (short={short:?}, medium={medium:?})"
            );

            let resolved = ui
                .skin
                .with_untracked(|s| s.resolve_dialogue((920.0, 230.0)));
            let pad_bias = (resolved.dialogue.padding[0] - resolved.dialogue.padding[2]) * 0.5;
            let short_center = short.x + short.width * 0.5 - pad_bias;
            let medium_center = medium.x + medium.width * 0.5 - pad_bias;
            assert!(
                (short_center - 460.0).abs() < 4.0,
                "{skin_id}: short box must be horizontally centered: port={short:?}, center={short_center}"
            );
            assert!(
                (medium_center - 460.0).abs() < 4.0,
                "{skin_id}: medium box must be horizontally centered: port={medium:?}, center={medium_center}"
            );
        }
    }

    #[test]
    fn artwork_uses_shader_only_and_surfaces_explicit_error_on_failure() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};

        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for name in [
            "celestial",
            "citrus",
            "forest",
            "gothic",
            "lantern",
            "tidal",
            "bubble",
            "livechat",
            "night",
            "pixel",
            "rpg",
            "sakura",
            "terminal",
        ] {
            let skin = registry.load(&format!("nanatype.{name}")).unwrap().skin;
            assert!(
                skin.dialogue.box_.frame.is_none(),
                "{name}: live-artwork skin must not define a static fallback box.frame"
            );
            assert!(
                skin.shaders["artwork"].static_fallback,
                "{name}: live-artwork skin must bake its frozen frame via static_fallback"
            );
            assert_eq!(
                skin.meta.preview.as_deref(),
                Some("preview.png"),
                "{name}: live-artwork skin must publish preview.png via meta.preview"
            );
        }

        let preview_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/theme/builtin/lantern/preview.png");
        let preview_url = crate::assets::file_url(&preview_path);
        let urls = Arc::new(HashMap::from([(
            String::from("skin:preview.png"),
            preview_url,
        )]));

        for skin_id in [
            "nanatype.celestial",
            "nanatype.tidal",
            "nanatype.lantern",
            "nanatype.pixel",
            "nanatype.sakura",
        ] {
            let skin = registry.load(skin_id).unwrap().skin;
            let mut settings = nanatype_settings::Settings::default();
            settings.skin.advanced_effects = true;
            settings.skin.motion = true;
            let ui = Stage::new(Arc::new(settings), skin.clone(), crate::i18n::Locale::ZhCn);
            ui.asset_urls.set(urls.clone());
            ui.reduced_motion.set(false);
            let text = nanatype_markup::parse("测试文本").doc;
            ui.display.update(|v| {
                let v = Arc::make_mut(v);
                v.empty = false;
                v.doc = Arc::new(text);
                v.reveal = Reveal::full(4);
            });
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 920, 230).unwrap();

            for (w, h) in [(920, 230), (700, 230), (300, 240), (1200, 120), (300, 700)] {
                session.set_viewport(w, h, 1.0).unwrap();
                session.flush().unwrap();
                let box_id = session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.ends_with("dialogue-box"))
                    })
                    .map(|n| nana_ui::runtime::StableNodeId::new(n.id).unwrap())
                    .expect("dialogue-box mounted");
                let style = &session
                    .document()
                    .context()
                    .world()
                    .node_style(box_id)
                    .unwrap()
                    .layout;
                assert!(
                    style.paint.border_image.is_none(),
                    "{skin_id} {w}x{h}: artwork box must never paint border_image"
                );
                assert!(
                    style.paint_colors.background.is_none(),
                    "{skin_id} {w}x{h}: artwork box must never paint static background fill"
                );
                assert!(
                    style.paint.background_layers.is_empty(),
                    "{skin_id} {w}x{h}: artwork box must never paint background_layers"
                );
                assert_eq!(
                    [
                        style.border_sides.top_width,
                        style.border_sides.right_width,
                        style.border_sides.bottom_width,
                        style.border_sides.left_width,
                    ],
                    [Some(0.0); 4],
                    "{skin_id} {w}x{h}: artwork box must never paint static border widths"
                );
                assert!(
                    style.paint.background_material.is_none(),
                    "{skin_id} {w}x{h}: artwork box must never paint static background material"
                );
                if skin_id == "nanatype.pixel" && (w, h) == (920, 230) {
                    assert!(
                        !style.paint.box_shadows.is_empty()
                            && style.paint.box_shadows.iter().all(|s| !s.inset),
                        "pixel must keep its external drop shadow"
                    );
                }
            }
        }

        // Sakura now sets static_fallback = true: disabling motion/effects
        // freezes on its WGSL rest frame with no static fallback or error banner.
        let sakura = registry.load("nanatype.sakura").unwrap().skin;
        let mut settings = nanatype_settings::Settings::default();
        settings.skin.advanced_effects = true;
        settings.skin.motion = true;
        let ui = Stage::new(Arc::new(settings), sakura, crate::i18n::Locale::ZhCn);
        ui.asset_urls.set(urls.clone());
        ui.reduced_motion.set(false);
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.doc = Arc::new(nanatype_markup::parse("樱花").doc);
            v.reveal = Reveal::full(2);
        });
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || dialogue_box(ui, Source::Display))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 780, 210).unwrap();
        session.flush().unwrap();
        let find_box = |session: &RuntimeAgentSession| {
            session
                .accessibility_dump()
                .into_iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.ends_with("dialogue-box"))
                })
                .map(|n| nana_ui::runtime::StableNodeId::new(n.id).unwrap())
                .expect("dialogue-box mounted")
        };
        ui.settings
            .update(|s| Arc::make_mut(s).skin.advanced_effects = false);
        session.flush().unwrap();
        let box_id = find_box(&session);
        let style = &session
            .document()
            .context()
            .world()
            .node_style(box_id)
            .unwrap()
            .layout;
        assert!(
            style.paint.border_image.is_none() && style.paint_colors.background.is_none(),
            "disabling effects on sakura must stay shader-only (frozen rest frame)"
        );
        assert!(
            !session.accessibility_dump().into_iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("dialogue-shader-error"))
            }),
            "frozen static_fallback must not raise an error overlay"
        );

        // Policy/compile failure on a unique synthetic hash must NOT fall back
        // to any static image or StyledBox; it must surface the explicit error overlay.
        let mut custom = (*registry.load("nanatype.celestial").unwrap().skin).clone();
        let test_hash = "test-only-artwork-disable-hash-e2c1";
        let program = Arc::make_mut(custom.shader_programs.get_mut("artwork").unwrap());
        program.hash = test_hash.to_owned();
        let mut settings = nanatype_settings::Settings::default();
        settings.skin.advanced_effects = true;
        settings.skin.motion = true;
        let ui = Stage::new(
            Arc::new(settings),
            Arc::new(custom),
            crate::i18n::Locale::ZhCn,
        );
        ui.asset_urls.set(urls);
        ui.reduced_motion.set(false);
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.doc = Arc::new(nanatype_markup::parse("星象").doc);
            v.reveal = Reveal::full(2);
        });
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || dialogue_box(ui, Source::Display))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 920, 230).unwrap();
        session.flush().unwrap();
        assert!(
            !session.accessibility_dump().into_iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("dialogue-shader-error"))
            }),
            "healthy artwork shader must not show error overlay"
        );

        super::super::shader_effects::disable_for_test(test_hash, "forced test compile error");
        ui.shader_epoch
            .set_if_changed(super::super::shader_effects::policy_epoch());
        session.flush().unwrap();
        let box_id = find_box(&session);
        let style = &session
            .document()
            .context()
            .world()
            .node_style(box_id)
            .unwrap()
            .layout;
        assert!(
            style.paint.border_image.is_none() && style.paint_colors.background.is_none(),
            "failed artwork shader must not silently paint a static fallback box"
        );
        let nodes = session.accessibility_dump();
        assert!(
            nodes.iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("dialogue-shader-error"))
            }),
            "failed artwork shader must mount explicit error overlay"
        );
        assert!(
            nodes.iter().any(|n| {
                n.label
                    .as_deref()
                    .is_some_and(|l| l.contains("forced test compile error"))
            }),
            "error overlay must show failure detail"
        );

        super::super::shader_effects::retry_disabled();
        ui.shader_epoch
            .set_if_changed(super::super::shader_effects::policy_epoch());
        session.flush().unwrap();
        assert!(
            !session.accessibility_dump().into_iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("dialogue-shader-error"))
            }),
            "retrying disabled shaders must clear the error overlay"
        );
    }

    #[test]
    fn shrunk_artwork_renders_single_layer_without_static_bleed_through() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};

        let render_skin = |skin_id: &str, w: u32, h: u32, with_preview: bool| -> Vec<u8> {
            let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
            let skin = registry.load(skin_id).unwrap().skin;
            let mut settings = nanatype_settings::Settings::default();
            settings.skin.advanced_effects = true;
            settings.skin.motion = true;
            let ui = Stage::new(Arc::new(settings), skin.clone(), crate::i18n::Locale::ZhCn);
            if with_preview {
                let short = skin_id.strip_prefix("nanatype.").unwrap_or(skin_id);
                let preview_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../crates/theme/builtin/{short}/preview.png"));
                ui.asset_urls.set(Arc::new(HashMap::from([(
                    String::from("skin:preview.png"),
                    crate::assets::file_url(&preview_path),
                )])));
            }
            ui.reduced_motion.set(false);
            let text = nanatype_markup::parse("你好").doc;
            ui.display.update(|v| {
                let v = Arc::make_mut(v);
                v.empty = false;
                v.line = Some(nanatype_model::LineId(1));
                v.doc = Arc::new(text);
                v.reveal = Reveal::full(2);
            });
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, w, h).unwrap();
            session.set_gpu_renderers(super::super::sweep::renderers());
            session.set_clear(Some([0.0; 4]));
            session.flush().unwrap();
            let start = std::time::Instant::now();
            loop {
                let refused = super::super::shader_effects::cache_stats().refused;
                let _ = session.screenshot_rgba().unwrap();
                while super::super::shader_effects::cache_stats().pending > 0 {
                    assert!(start.elapsed().as_secs() < 15, "shader warmup timed out");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                if super::super::shader_effects::cache_stats().refused == refused {
                    break;
                }
            }
            crate::clock::capture_at(0, || session.screenshot_rgba().unwrap().1)
        };

        // 1. Compact tidal (300x240): the headroom above the wavy waterline must
        // stay transparent (no static StyledBox rectangle behind it).
        let tidal = render_skin("nanatype.tidal", 300, 240, true);
        let y = 20usize; // overscan (16) + 4px inside box, well above waterline (~22px)
        for x in 150..250usize {
            let alpha = tidal[(y * 300 + x) * 4 + 3];
            assert_eq!(
                alpha, 0,
                "tidal compact leaked static box pixel at ({x},{y}): alpha={alpha}"
            );
        }

        // 2. Shrunk landscape lantern (700x308): pixels with preview.png URL
        // loaded must match pixels without it (only the live artwork layer renders).
        let with_preview = render_skin("nanatype.lantern", 700, 308, true);
        let without_preview = render_skin("nanatype.lantern", 700, 308, false);
        let max_delta = with_preview
            .iter()
            .zip(&without_preview)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(
            max_delta <= 2,
            "lantern shrunk landscape differed when preview.png URL was present (max_delta={max_delta})"
        );
    }
}

#[cfg(test)]
mod sticker_reveal_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nana_ui_devtools::offscreen::{OffscreenSnapshots, Size};
    use nanatype_core::Reveal;
    use nanatype_model::{Entrance, EntranceKind, Inline};

    use super::super::Stage;

    const SIZE: Size<u32> = Size {
        width: 760,
        height: 220,
    };

    fn red_sticker(painter: &OffscreenSnapshots, slot: &str) -> nana_ui::HostTextureRegistry {
        let texture = painter
            .gpu
            .create_texture(&nana_ui::GpuTextureDescriptor {
                label: Some("sticker"),
                width: 64,
                height: 64,
                format: nana_ui::GpuTextureFormat::RGBA8_UNORM,
                usage: nana_ui::GpuTextureUsages::SAMPLED | nana_ui::GpuTextureUsages::COPY_DST,
            })
            .unwrap();
        painter
            .gpu
            .write_texture(
                &texture,
                nana_ui::GpuTextureRegion {
                    x: 0,
                    y: 0,
                    width: 64,
                    height: 64,
                },
                &[255u8, 0, 0, 255].repeat(64 * 64),
                256,
            )
            .unwrap();
        let registry = nana_ui::HostTextureRegistry::new();
        registry.register(
            slot.to_owned(),
            nana_ui::HostTexture::new(&texture),
            64,
            64,
            nana_ui::HostTextureAlphaMode::Premultiplied,
        );
        registry
    }

    fn sticker_seen(skin: &str, at: &[u64]) -> Vec<(f32, usize)> {
        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            registry.load(skin).unwrap().skin,
            crate::i18n::Locale::ZhCn,
        );
        let text = nanatype_markup::parse("ab[sticker=cats/hello]cd").doc;
        let Inline::Atom(atom) = &text.paragraphs[0].inlines[1] else {
            panic!("not a sticker: {text:?}");
        };
        let url = "file:///stickers/hello.webp".to_owned();
        let slot = format!("sticker-test-{skin}");
        super::super::rich::publish_animated(
            [(
                url.clone(),
                super::super::rich::AnimatedPicture {
                    slot: slot.clone(),
                    width: 64,
                    height: 64,
                },
            )]
            .into_iter()
            .collect(),
        );
        ui.asset_urls.set(Arc::new(
            [(atom.asset.to_string(), url)].into_iter().collect(),
        ));
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(1));
            v.doc = Arc::new(text);
            v.entrance = Entrance {
                kind: EntranceKind::Fade,
                ms: 100,
            };
            v.reveal = Reveal {
                visible_from: 0,
                shown: 0,
                segment: Some(nanatype_core::SegmentReveal {
                    origin_ms: 1000,
                    start: 0,
                    reveal_ms: Arc::from([0, 100, 200, 300, 400]),
                }),
                unit_times: None,
                hidden_from: 5,
            };
        });
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let clock = |doc: &mut RuntimeDocument, ms: u64| {
            let t = std::time::Duration::from_millis(ms);
            doc.context_mut().advance_animations(t);
            doc.sync_presentation_clock(t);
        };
        clock(&mut doc, 1000);
        crate::clock::capture_at(1000, || {
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap()
        });
        let mut session = RuntimeAgentSession::new(doc, SIZE.width, SIZE.height).unwrap();
        crate::clock::capture_at(1000, || session.flush().unwrap());
        let mut painter = OffscreenSnapshots::new().unwrap();
        let renderers = super::super::sweep::renderers();
        let textures = red_sticker(&painter, &slot);
        let seen = at
            .iter()
            .map(|&ms| {
                clock(session.document_mut(), ms);
                crate::clock::capture_at(ms, || session.flush().unwrap());
                let node = ui.text_node.get_untracked().unwrap();
                let scene = session.document().scene();
                let opacity = scene
                    .primitives()
                    .find(|p| p.node == node && format!("{:?}", p.kind).starts_with("Custom"))
                    .map(|p| p.opacity)
                    .expect("the sticker is laid out");
                let pixels = painter
                    .paint(scene, SIZE, [0.0; 4], Some(&textures), Some(&renderers))
                    .unwrap();
                let red = pixels
                    .chunks(4)
                    .filter(|p| p[0] > 120 && p[1] < 60 && p[2] < 60 && p[3] > 100)
                    .count();
                (opacity, red)
            })
            .collect();
        super::super::rich::publish_animated(HashMap::new());
        seen
    }

    #[test]
    fn a_sticker_appears_when_typing_reaches_it() {
        let seen = sticker_seen("nanatype.halo", &[1050, 1150, 1250, 1450]);
        assert_eq!(seen[0], (0.0, 0), "not reached yet: {seen:?}");
        assert_eq!(seen[1], (0.0, 0), "not reached yet: {seen:?}");
        assert!(
            seen[2].0 > 0.0 && seen[2].0 < 1.0,
            "fading in with the text: {seen:?}"
        );
        assert!(seen[3].0 == 1.0 && seen[3].1 > 0, "in: {seen:?}");
        let seen = sticker_seen("nanatype.crayon", &[1150, 1250, 1450]);
        assert_eq!(seen[0], (0.0, 0), "not reached yet: {seen:?}");
        assert!(
            seen[1].0 > 0.0 && seen[1].0 < 1.0,
            "fading in with the material: {seen:?}"
        );
        assert!(seen[2].0 == 1.0 && seen[2].1 > 0, "in: {seen:?}");
    }
}

#[cfg(test)]
mod reveal_end_tests {
    use super::*;
    use std::sync::Arc;

    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nana_ui_devtools::offscreen::{OffscreenSnapshots, Size};
    use nanatype_core::Reveal;
    use nanatype_model::{Entrance, EntranceKind};

    use super::super::Stage;

    const SIZE: Size<u32> = Size {
        width: 760,
        height: 220,
    };

    fn left_on_screen(typed: bool, reduced: bool) -> Vec<u8> {
        let registry = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            registry.load("nanatype.subtitle").unwrap().skin,
            crate::i18n::Locale::ZhCn,
        );
        ui.reduced_motion.set(reduced);
        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(1));
            v.doc = Arc::new(nanatype_markup::parse("字幕皮肤").doc);
            v.entrance = Entrance {
                kind: EntranceKind::Fade,
                ms: 120,
            };
            v.reveal = if typed {
                Reveal {
                    visible_from: 0,
                    shown: 0,
                    segment: Some(nanatype_core::SegmentReveal {
                        origin_ms: 1000,
                        start: 0,
                        reveal_ms: Arc::from([0, 100, 200, 300]),
                    }),
                    unit_times: None,
                    hidden_from: 4,
                }
            } else {
                Reveal::full(4)
            };
        });
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let clock = |doc: &mut RuntimeDocument, ms: u64| {
            let t = std::time::Duration::from_millis(ms);
            doc.context_mut().advance_animations(t);
            doc.sync_presentation_clock(t);
        };
        clock(&mut doc, 1000);
        crate::clock::capture_at(1000, || {
            doc.context_mut()
                .mount_view_root(id, move || dialogue_box(ui, Source::Display))
                .unwrap()
        });
        let mut session = RuntimeAgentSession::new(doc, SIZE.width, SIZE.height).unwrap();
        let mut painter = OffscreenSnapshots::new().unwrap();
        let renderers = super::super::sweep::renderers();
        let mut left = Vec::new();
        for ms in (1000..=1600).step_by(16) {
            session
                .document_mut()
                .sync_presentation_clock(std::time::Duration::from_millis(ms));
            crate::clock::capture_at(ms, || session.flush().unwrap());
            let scene = session.document().scene();
            left = painter
                .paint(scene, SIZE, [0.0; 4], None, Some(&renderers))
                .unwrap();
        }
        left
    }

    fn the_typed_line_ends_as_the_whole_line(reduced: bool) {
        let white = |pixels: &[u8]| {
            pixels
                .chunks(4)
                .filter(|p| p[0] > 235 && p[1] > 235 && p[2] > 235 && p[3] > 235)
                .count()
        };
        let whole = left_on_screen(false, reduced);
        let typed = left_on_screen(true, reduced);
        assert!(white(&whole) > 0, "the line is drawn in white");
        assert_eq!(
            white(&typed),
            white(&whole),
            "reduced motion {reduced}: the last character is not fully in"
        );
        assert!(typed == whole);
    }

    #[test]
    fn a_typed_line_s_last_character_is_left_fully_drawn() {
        the_typed_line_ends_as_the_whole_line(false);
    }

    #[test]
    fn with_reduced_motion_too() {
        the_typed_line_ends_as_the_whole_line(true);
    }
}

#[cfg(test)]
mod transition_override_tests {
    use super::*;
    use std::sync::Arc;

    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nanatype_core::Reveal;
    use nanatype_model::{Entrance, EntranceKind};

    use super::super::Stage;

    #[test]
    fn explicit_entrance_overrides_the_skin_mask_in_history_too() {
        let skin = nanatype_theme::SkinRegistry::new(None, "1.0.0")
            .load("nanatype.crayon")
            .unwrap()
            .skin;
        let mut settings = nanatype_settings::Settings::default();
        settings.playback.entrance = Some(EntranceKind::Pop);
        let ui = Stage::new(Arc::new(settings), skin.clone(), crate::i18n::Locale::ZhCn);
        let base = Base::history(
            &skin,
            Entrance {
                kind: EntranceKind::Fade,
                ms: 180,
            },
            false,
        );
        let text = nanatype_markup::parse("测试").doc;
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let root = doc
            .context_mut()
            .mount_view_root(id, move || {
                document(ui, &text, &base, Timing::Reveal(Reveal::full(2)))
            })
            .unwrap();
        let p = doc
            .context()
            .world()
            .glyph_presentation(root.roots()[0])
            .unwrap();
        assert!(p.reveal.as_ref().unwrap().intro.pop);
        assert!(p.transitions.entrance.is_none());
    }

    fn intro_of(
        markup: &str,
        setting: Option<EntranceKind>,
        base_ms: u16,
    ) -> (nana_ui_core::GlyphIntro, bool) {
        let skin = nanatype_theme::SkinRegistry::new(None, "1.0.0")
            .load("nanatype.crayon")
            .unwrap()
            .skin;
        let mut settings = nanatype_settings::Settings::default();
        settings.playback.entrance = setting;
        let ui = Stage::new(Arc::new(settings), skin.clone(), crate::i18n::Locale::ZhCn);
        let base = Base::dialogue(
            &skin,
            Entrance {
                kind: if base_ms == 0 {
                    EntranceKind::None
                } else {
                    EntranceKind::Fade
                },
                ms: base_ms,
            },
            false,
        );
        let text = nanatype_markup::parse(markup).doc;
        let units = text.unit_count() as u32;
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let root = doc
            .context_mut()
            .mount_view_root(id, move || {
                document(ui, &text, &base, Timing::Reveal(Reveal::full(units)))
            })
            .unwrap();
        let p = doc
            .context()
            .world()
            .glyph_presentation(root.roots()[0])
            .unwrap()
            .clone();
        (p.reveal.unwrap().intro, p.transitions.entrance.is_some())
    }

    #[test]
    fn entrance_tags_set_the_line_s_intro() {
        let (intro, mask) = intro_of("测试", None, 180);
        assert!(intro.fade && !intro.pop, "untagged text keeps the skin's");
        assert!(mask, "and the skin's entrance mask");

        let (intro, mask) = intro_of("[pop=90]测试[/pop]", None, 180);
        assert!(intro.pop);
        assert!((intro.duration_s - 0.09).abs() < 1e-6);
        assert!(!mask, "a tag replaces the skin's entrance mask");

        let (intro, _) = intro_of("[slide]测[/slide]试", Some(EntranceKind::Pop), 180);
        assert!(intro.rise_px > 0.0, "a tag wins over the setting");

        let (intro, _) = intro_of("[noentrance]测试[/noentrance]", None, 180);
        assert_eq!(intro.duration_s, 0.0);

        let (intro, _) = intro_of("[pop]测试[/pop]", None, 0);
        assert_eq!(intro.duration_s, 0.0, "a skipped line still shows at once");
    }
}
