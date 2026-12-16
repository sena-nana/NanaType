//! The broadcast windows: each one is a scene template rendered over the
//! live data of the window it shows.

use std::sync::Arc;

use nanatype_core::DisplayView;
use nanatype_settings::CaptureBackground;
use nanatype_template::{BindingNamespace, TemplateSpec};

use crate::canvas::Canvas;
use crate::ui::{ChromeStage, SceneStage, Stage, Ui};

/// Paint optional chroma key colour behind an overlay scene.
fn chroma_paint(bg: CaptureBackground) -> Option<nana_ui_core::PaintColor> {
    match bg {
        CaptureBackground::Transparent => None,
        CaptureBackground::Chroma { color } => {
            Some(nana_ui_core::PaintColor::srgb(crate::ui::c(color)))
        }
    }
}

/// Wrap `scene` in a fill container when `bg` asks for a solid chroma backdrop.
fn with_capture_background(
    bg: CaptureBackground,
    scene: impl nana_ui::runtime::view::IntoView,
) -> nana_ui::runtime::view::AnyView {
    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::{IntoView, widget};

    match chroma_paint(bg) {
        Some(paint) => widget(Stack::fill_column(0.0).with_layout(move |l| {
            l.paint_colors.background = Some(paint);
        }))
        .children(scene)
        .into_any(),
        None => scene.into_any(),
    }
}

/// Merge template defaults, the lyrics window's flags, and per-overlay overrides.
fn scene_params(
    spec: &nanatype_template::TemplateSpec,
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

/// The local display window's scene template (the skin's dialogue box unless
/// the overlay picks another) and plugin views.
pub fn display_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::{IntoView, dynamic, signal, watch_effect, widget};

    let display = ui.display_stage();
    let chrome = ui.chrome_stage();
    let scene_stage = ui.scene_stage();
    let log = ui.log_stage();

    let single_line_sig = signal(chrome.settings.with_untracked(|s| s.skin.single_line));
    let vertical_sig = signal(chrome.settings.with_untracked(|s| {
        display
            .skin
            .with_untracked(|sk| Canvas::Display.vertical_text(s, sk))
    }));
    watch_effect(move || {
        let sl = chrome.settings.with(|s| s.skin.single_line);
        let vert = display.skin.with(|sk| {
            chrome
                .settings
                .with(|s| Canvas::Display.vertical_text(s, sk))
        });
        single_line_sig.set_if_changed(sl);
        vertical_sig.set_if_changed(vert);
    });

    widget(Stack::column(0.)).children((dynamic(
        move || {
            let (tmpl, params, force_universal, bg) = chrome.settings.with(|s| {
                (
                    s.overlays.display.template.clone(),
                    s.overlays.display.template_params.clone(),
                    s.overlays.display.force_universal_template,
                    s.overlays.display.background,
                )
            });
            let skin_ptr = display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let ext_ptr = scene_stage
                .external_templates
                .with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = scene_stage
                .external_template_owners
                .with(|ow| Arc::as_ptr(ow) as usize);
            (
                tmpl,
                params,
                force_universal,
                bg,
                skin_ptr,
                ext_ptr,
                owners_ptr,
            )
        },
        move |&(_, ref overlay_params, force_universal, bg, _, _, _)| {
            let skin = display.skin.get_untracked();
            let (_tmpl_id, tmpl, script_package) =
                scene_stage.resolve_canvas_template_with_owner(chrome, Canvas::Display, &skin);
            let params = scene_params(
                &tmpl,
                None,
                Some(single_line_sig.get_untracked()),
                overlay_params,
            );
            let scene = super::render_scene(super::SceneInput {
                stage: *ui,
                skin,
                template: tmpl,
                params,
                urls: display.asset_urls.get_untracked(),
                media: scene_stage.media_scene,
                lyrics: scene_stage.lyrics_scene,
                display: display.display,
                history: log.rows_raw,
                size: display.size,
                single_line: single_line_sig,
                is_vertical: vertical_sig,
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
                force_universal,
            });
            with_capture_background(bg, scene)
        },
    )
    .into_any(),))
}

/// The independent lyrics window's dialogue box or declarative scene template.
pub fn lyrics_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::view::{dynamic, signal, watch_effect};
    use nanatype_settings::LyricsSecondaryLine;

    let lyrics = ui.lyrics_stage();
    let lyrics_disp = lyrics.as_display_stage(ui.portraits);
    let chrome = ui.chrome_stage();
    let scene_stage = ui.scene_stage();
    let log = ui.log_stage();

    let single_line_sig = signal(
        chrome
            .settings
            .with_untracked(|s| s.lyrics.single_line.resolve(s.skin.single_line)),
    );
    let vertical_sig = signal(chrome.settings.with_untracked(|s| {
        lyrics
            .skin
            .with_untracked(|sk| lyrics_disp.canvas.vertical_text(s, sk))
    }));
    watch_effect(move || {
        let sl = chrome
            .settings
            .with(|s| s.lyrics.single_line.resolve(s.skin.single_line));
        let vert = lyrics.skin.with(|sk| {
            chrome
                .settings
                .with(|s| lyrics_disp.canvas.vertical_text(s, sk))
        });
        single_line_sig.set_if_changed(sl);
        vertical_sig.set_if_changed(vert);
    });

    dynamic(
        move || {
            let skin_ptr = lyrics.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let (show_secondary, overlay_template, overlay_params, force_universal, bg) =
                chrome.settings.with(|s| {
                    (
                        s.lyrics.secondary_line != LyricsSecondaryLine::Off,
                        s.overlays.lyrics.template.clone(),
                        s.overlays.lyrics.template_params.clone(),
                        s.overlays.lyrics.force_universal_template,
                        s.overlays.lyrics.background,
                    )
                });
            let ext_ptr = scene_stage
                .external_templates
                .with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = scene_stage
                .external_template_owners
                .with(|ow| Arc::as_ptr(ow) as usize);
            let urls_ptr = lyrics.urls.with(|u| Arc::as_ptr(u) as usize);
            (
                show_secondary,
                overlay_template,
                overlay_params,
                force_universal,
                bg,
                skin_ptr,
                ext_ptr,
                owners_ptr,
                urls_ptr,
            )
        },
        move |&(show_secondary, _, ref overlay_params, force_universal, bg, _, _, _, _)| {
            let skin = lyrics.skin.get_untracked();
            let external = scene_stage.external_templates.get_untracked();
            let owners = scene_stage.external_template_owners.get_untracked();
            let resolved = chrome.settings.with_untracked(|s| {
                lyrics_disp
                    .canvas
                    .template_with_owners(s, &skin, Some(&*external), Some(&*owners))
            });

            // Only the lyrics list reads the window's single-line switch as its mode.
            let mode_opt = (resolved.id == nanatype_template::TEMPLATE_LYRICS)
                .then_some(single_line_sig.get_untracked());
            let params = scene_params(
                resolved.spec,
                Some(show_secondary),
                mode_opt,
                overlay_params,
            );
            let script_package = SceneStage::script_package_for_resolved(&skin, &resolved, &owners);
            let template = Arc::new(resolved.spec.clone());

            let scene = super::render_scene(super::SceneInput {
                stage: ui.lyrics_display(),
                skin,
                template,
                params,
                urls: lyrics.urls.get_untracked(),
                media: scene_stage.media_scene,
                lyrics: scene_stage.lyrics_scene,
                display: lyrics.display,
                history: log.rows_raw,
                size: lyrics.size,
                single_line: single_line_sig,
                is_vertical: vertical_sig,
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
                force_universal,
            });
            with_capture_background(bg, scene)
        },
    )
}

/// A dynamic custom scene overlay window driven by `settings.overlays.custom`.
pub fn custom_overlay_window(ui: Ui, custom_id: String) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::view::{IntoView, dynamic, signal, watch_effect, widget};
    use nana_ui::runtime::{SizeChanged, Stack};

    let size_sig = signal([420.0_f32, 140.0]);
    let mirror_stage = ui.mirror();
    let display = ui.display_stage();
    let chrome = ui.chrome_stage();
    let scene_stage = ui.scene_stage();
    let log = ui.log_stage();
    let cid_key = custom_id.clone();
    let cid_vert = custom_id.clone();
    let cid_build = custom_id;

    let vertical_sig = signal(false);
    watch_effect(move || {
        let vertical_pref = chrome.settings.with(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_vert)
                .is_some_and(|c| c.overlay.vertical_text)
        });
        let supports_vertical = scene_stage
            .custom_overlay_skins
            .with(|m| {
                m.get(&cid_vert)
                    .map(|(sk, _)| sk.dialogue.responsive.is_some())
            })
            .unwrap_or_else(|| display.skin.with(|sk| sk.dialogue.responsive.is_some()));
        vertical_sig.set_if_changed(vertical_pref && supports_vertical);
    });

    dynamic(
        move || {
            let (cfg_template, force_universal) = chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_key)
                    .map(|c| (Some(c.template.clone()), c.overlay.force_universal_template))
                    .unwrap_or((None, false))
            });
            let ext_ptr = scene_stage
                .external_templates
                .with(|et| Arc::as_ptr(et) as usize);
            let skin_ptr = scene_stage.custom_overlay_skins.with(|m| {
                m.get(&cid_key)
                    .map(|(sk, urls)| (Arc::as_ptr(sk) as usize, Arc::as_ptr(urls) as usize))
            });
            let main_ptr = display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let urls_ptr = display.asset_urls.with(|u| Arc::as_ptr(u) as usize);
            (
                cfg_template,
                force_universal,
                ext_ptr,
                skin_ptr,
                main_ptr,
                urls_ptr,
            )
        },
        move |&(ref cfg_template, force_universal, _, _, _, _)| {
            let Some(_) = cfg_template else {
                return widget(Stack::column(0.0)).into_any();
            };
            let Some(cfg) = chrome.settings.with_untracked(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_build)
                    .cloned()
            }) else {
                return widget(Stack::column(0.0)).into_any();
            };
            let (skin, urls) = scene_stage
                .custom_overlay_skins
                .with_untracked(|m| m.get(&cid_build).cloned())
                .unwrap_or_else(|| {
                    (
                        display.skin.get_untracked(),
                        display.asset_urls.get_untracked(),
                    )
                });
            let external = scene_stage.external_templates.get_untracked();
            let owners = scene_stage.external_template_owners.get_untracked();
            let Some(resolved) = crate::canvas::resolve_overlay_template_with_owners(
                &cfg.template,
                &skin,
                Some(&*external),
                Some(&*owners),
                force_universal,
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
                scene_stage
                    .custom_overlay_sizes
                    .with_untracked(|s| s.get(&cid_build).copied())
                    .unwrap_or(initial_size),
            );
            let params = scene_params(resolved.spec, None, None, &cfg.overlay.template_params);
            let tmpl = Arc::new(resolved.spec.clone());
            let bg = chroma_paint(cfg.overlay.background);
            let script_package = SceneStage::script_package_for_resolved(&skin, &resolved, &owners);
            let (scene_stage_ctx, scene_display) =
                custom_overlay_scene_bindings(&ui, mirror_stage, &resolved.id, resolved.spec);
            let cid_bg = cid_build.clone();
            let scene = super::render_scene(super::SceneInput {
                stage: scene_stage_ctx,
                skin,
                template: tmpl,
                params,
                urls,
                media: scene_stage.media_scene,
                lyrics: scene_stage.lyrics_scene,
                display: scene_display,
                history: log.rows_raw,
                size: size_sig,
                single_line: signal(false),
                is_vertical: vertical_sig,
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
                force_universal,
            });
            widget(Stack::fill_column(0.0).with_layout(move |l| {
                l.paint_colors.background = bg;
            }))
            .bind(move |s: &mut Stack| {
                let next_bg = chrome.settings.with(|s| {
                    s.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_bg)
                        .and_then(|c| chroma_paint(c.overlay.background))
                });
                crate::ui::restyle(s, |l| {
                    l.paint_colors.background = next_bg;
                });
            })
            .on(move |e: &SizeChanged| {
                size_sig.set_if_changed([e.width, e.height]);
            })
            .children(scene)
            .into_any()
        },
    )
}

/// The history window's scene template (the skin's message log unless the
/// overlay picks another).
pub fn history_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    log_window(
        ui.scene_stage(),
        ui.chrome_stage(),
        ui.display_stage(),
        *ui,
        Canvas::History,
    )
}

/// The viewer danmaku window's scene template (the skin's danmaku log unless
/// the overlay picks another).
pub fn danmaku_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    log_window(
        ui.scene_stage(),
        ui.chrome_stage(),
        ui.display_stage(),
        ui.danmaku_log(),
        Canvas::Danmaku,
    )
}

/// A log window: `stage` is the log view it shows (history or danmaku), and
/// the scene's `history.*` bindings read that same log.
fn log_window(
    scene_stage: SceneStage,
    chrome: ChromeStage,
    display: crate::ui::DisplayStage,
    stage: Stage,
    canvas: Canvas,
) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::{IntoView, dynamic, signal, watch_effect, widget};

    let log = stage.log_stage();

    dynamic(
        move || {
            let (tmpl, params, force_universal, bg) = chrome.settings.with(|s| {
                let o = canvas.overlay(s);
                (
                    o.template.clone(),
                    o.template_params.clone(),
                    o.force_universal_template,
                    o.background,
                )
            });
            let skin_ptr = display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let ext_ptr = scene_stage
                .external_templates
                .with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = scene_stage
                .external_template_owners
                .with(|ow| Arc::as_ptr(ow) as usize);
            (
                tmpl,
                params,
                force_universal,
                bg,
                skin_ptr,
                ext_ptr,
                owners_ptr,
            )
        },
        move |(_, overlay_params, force_universal, bg, _, _, _)| {
            let skin = display.skin.get();
            let (_tmpl_id, tmpl, script_package) =
                scene_stage.resolve_canvas_template_with_owner(chrome, canvas, &skin);
            let params = scene_params(&tmpl, None, None, overlay_params);
            let external = scene_stage.external_templates.get();
            let size_sig = signal(chrome.settings.with_untracked(|s| {
                let (w, h) =
                    crate::canvas::size_of_with_templates(canvas, &skin, s, Some(&*external));
                [w, h]
            }));
            // The message log reports the window's laid-out size.
            watch_effect(move || {
                let (w, h) = (log.width.get(), log.height.get());
                if w > 0.0 && h > 0.0 {
                    size_sig.set_if_changed([w, h]);
                }
            });
            let paint = chroma_paint(*bg);
            widget(Stack::fill_column(0.0).with_layout(move |l| {
                if let Some(color) = paint {
                    l.paint_colors.background = Some(color);
                }
            }))
            .children(super::render_scene(super::SceneInput {
                stage,
                skin,
                template: tmpl,
                params,
                urls: display.asset_urls.get(),
                media: scene_stage.media_scene,
                lyrics: scene_stage.lyrics_scene,
                display: display.display,
                history: log.rows_raw,
                size: size_sig,
                single_line: signal(false),
                is_vertical: signal(false),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
                force_universal: *force_universal,
            }))
            .into_any()
        },
    )
}

fn uses_lyrics_stream(tmpl_id: &str, spec: &TemplateSpec) -> bool {
    tmpl_id == nanatype_template::TEMPLATE_LYRICS
        || tmpl_id == nanatype_template::TEMPLATE_NOW_PLAYING
        || spec.overrides.as_deref() == Some(nanatype_template::TEMPLATE_LYRICS)
        || spec.overrides.as_deref() == Some(nanatype_template::TEMPLATE_NOW_PLAYING)
        || spec.used_namespaces.contains(&BindingNamespace::Lyrics)
}

fn custom_overlay_scene_bindings(
    ui: &Stage,
    mirror_stage: Stage,
    tmpl_id: &str,
    spec: &TemplateSpec,
) -> (Stage, nana_ui::runtime::view::Signal<Arc<DisplayView>>) {
    if uses_lyrics_stream(tmpl_id, spec) {
        let lyrics = ui.lyrics_stage();
        (
            Stage {
                now: lyrics.now,
                display: lyrics.display,
                track: lyrics.track,
                ..mirror_stage
            },
            lyrics.display,
        )
    } else {
        (mirror_stage, ui.display_stage().display)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::{Document, Entrance, EntranceKind};
    use nanatype_skin::PreparedSkin;

    #[test]
    fn custom_overlay_lyrics_templates_bind_lyrics_display_and_now() {
        let stage = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(PreparedSkin::default()),
            crate::i18n::Locale::EnUs,
        );
        let mirror = stage.mirror();
        let mut lyrics_view = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        lyrics_view.doc = Arc::new(Document::plain("lyrics-line"));
        stage.lyrics_display.set(Arc::new(lyrics_view));
        stage.lyrics_now.set(987_654);
        stage.now.set(111_222);

        let builtin = nanatype_template::builtin_templates();
        let lyrics_spec = builtin.get(nanatype_template::TEMPLATE_LYRICS).unwrap();
        let (bound_stage, bound_display) = custom_overlay_scene_bindings(
            &stage,
            mirror,
            nanatype_template::TEMPLATE_LYRICS,
            lyrics_spec,
        );
        assert_eq!(bound_stage.now.get_untracked(), 987_654);
        assert_eq!(
            bound_display.get_untracked().doc.plain_text(),
            "lyrics-line"
        );

        let dialogue_spec = TemplateSpec {
            id: "custom.dialogue".into(),
            ..TemplateSpec::default()
        };
        let (diag_stage, diag_display) =
            custom_overlay_scene_bindings(&stage, mirror, "custom.dialogue", &dialogue_spec);
        assert_eq!(diag_stage.now.get_untracked(), 111_222);
        assert!(diag_display.get_untracked().doc.plain_text().is_empty());
    }

    #[test]
    fn display_window_vertical_text_toggle_keeps_dialogue_dom_and_track_state() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
        use nanatype_core::Reveal;
        use nanatype_model::Overflow;

        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*registry.load("nanatype.halo").unwrap().skin).clone();
        skin.dialogue.overflow = Overflow::Scroll;
        let ui = Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(skin),
            crate::i18n::Locale::ZhCn,
        );
        let text = nanatype_markup::parse(&format!(
            "[at=42 name=奈奈] {}",
            "中文竖排：你好，世界！Hello 2026。[b]字体[/b]。\n".repeat(12)
        ))
        .doc;

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || display_window(ui))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 760, 220).unwrap();
        session.flush().unwrap();

        ui.display.update(|v| {
            let v = Arc::make_mut(v);
            v.revision = v.revision.wrapping_add(1);
            v.empty = false;
            v.doc = Arc::new(text);
            v.reveal = Reveal::full(600);
        });
        ui.track.see(ui.display.get_untracked(), 1_000);
        let moving_until_before = ui.track.moving_until();
        assert!(
            moving_until_before > 0,
            "transitioning from empty should seed moving_until"
        );
        session.flush().unwrap();

        let original_display = ui.display.get_untracked();
        let node = ui.text_node.get_untracked().expect("text_node mounted");
        let presentation = session
            .document()
            .context()
            .world()
            .glyph_presentation(node)
            .cloned();

        for (w, h, vertical, single_line) in [
            (300, 600, true, false),
            (400, 400, false, true),
            (760, 220, true, true),
            (760, 220, false, false),
        ] {
            ui.settings.update(|s| {
                let s = Arc::make_mut(s);
                s.overlays.display.vertical_text = vertical;
                s.skin.single_line = single_line;
            });
            session.set_viewport(w, h, 1.0).unwrap();
            session.flush().unwrap();

            assert_eq!(
                ui.text_node.get_untracked(),
                Some(node),
                "display_window must not tear down dialogue text node on toggle ({w}x{h}, vertical={vertical}, single_line={single_line})"
            );
            assert_eq!(
                ui.track.moving_until(),
                moving_until_before,
                "display_window must not reset DisplayTrackState on toggle"
            );
            let world = session.document().context().world();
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
            assert!(Arc::ptr_eq(&ui.display.get_untracked(), &original_display));
        }
    }

    #[test]
    fn custom_overlay_window_ignores_non_structural_config_updates() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;
        use nanatype_model::{ParamValue, Rgba8};
        use nanatype_settings::{Lock, SceneOverlayConfig};
        use nanatype_template::{
            NodeLayout, TemplateNode, TemplateNodeKind, TextRole, TextTemplate,
        };

        let mut skin = PreparedSkin::default();
        let tmpl_id = "test.custom_overlay".to_owned();
        let spec = TemplateSpec {
            id: tmpl_id.clone(),
            root: TemplateNode {
                id: Some("custom-label".into()),
                when: None,
                layout: NodeLayout::default(),
                kind: TemplateNodeKind::Text {
                    text: TextTemplate::new("Custom Overlay Node"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
            },
            ..TemplateSpec::default()
        };
        skin.templates.insert(tmpl_id.clone(), spec);

        let mut settings = nanatype_settings::Settings::default();
        settings.overlays.custom.push(SceneOverlayConfig {
            id: "ov-1".into(),
            label: "Initial".into(),
            template: tmpl_id.clone(),
            overlay: Default::default(),
        });
        let ui = Ui::new(
            Arc::new(settings),
            Arc::new(skin),
            crate::i18n::Locale::EnUs,
        );

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || custom_overlay_window(ui, "ov-1".into()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 480, 200).unwrap();
        session.flush().unwrap();

        let initial_id = session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.label.as_deref() == Some("Custom Overlay Node"))
            .map(|n| n.id)
            .expect("custom overlay text node mounted");

        // Mutate non-structural overlay settings (`size`, `lock`, `visible`, `always_on_top`,
        // `label`, `template_params`, `background`, `vertical_text`).
        ui.settings.update(|s| {
            let cfg = &mut Arc::make_mut(s).overlays.custom[0];
            cfg.label = "Updated Label".into();
            cfg.overlay.size = Some([640.0, 240.0]);
            cfg.overlay.lock = Lock::Locked;
            cfg.overlay.visible = false;
            cfg.overlay.always_on_top = true;
            cfg.overlay.vertical_text = true;
            cfg.overlay.background = CaptureBackground::Chroma {
                color: Rgba8::rgba(0, 255, 0, 255),
            };
            cfg.overlay
                .template_params
                .insert("extra".into(), ParamValue::Bool(true));
        });
        session.flush().unwrap();

        let after_id = session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.label.as_deref() == Some("Custom Overlay Node"))
            .map(|n| n.id)
            .expect("custom overlay text node still mounted");
        assert_eq!(
            after_id, initial_id,
            "non-structural custom overlay changes must not tear down or rebuild the scene"
        );
    }
}
