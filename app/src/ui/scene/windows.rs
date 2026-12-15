//! The broadcast windows: each one is a scene template rendered over the
//! live data of the window it shows.

use std::sync::Arc;

use nanatype_settings::CaptureBackground;
use nanatype_theme::{Skin, TemplateSpec};

use crate::canvas::Canvas;
use crate::ui::{Stage, Ui};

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

/// The resolved template `canvas` renders for `skin` (see [`Canvas::template`]).
fn resolve_canvas_template(ui: Ui, canvas: Canvas, skin: &Skin) -> (String, Arc<TemplateSpec>) {
    let external = ui.external_templates.get();
    ui.settings.with_untracked(|s| {
        let resolved = canvas.template(s, skin, Some(&*external));
        (resolved.id, Arc::new(resolved.spec.clone()))
    })
}

fn script_package_for(ui: Ui, template_id: &str) -> Option<String> {
    ui.external_template_owners
        .with_untracked(|owners| owners.get(template_id).cloned())
}

/// Merge template defaults, the lyrics window's flags, and per-overlay overrides.
fn scene_params(
    spec: &nanatype_theme::TemplateSpec,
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
    use nana_ui::runtime::view::{IntoView, dynamic, signal, widget};

    widget(Stack::column(0.)).children((dynamic(
        move || {
            let (tmpl, params, force_universal, bg, single_line, vertical) =
                ui.settings.with(|s| {
                    let skin_vert = ui.skin.with(|sk| Canvas::Display.vertical_text(s, sk));
                    (
                        s.overlays.display.template.clone(),
                        s.overlays.display.template_params.clone(),
                        s.overlays.display.force_universal_template,
                        s.overlays.display.background,
                        s.skin.single_line,
                        skin_vert,
                    )
                });
            let skin_ptr = ui.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = ui
                .external_template_owners
                .with(|ow| Arc::as_ptr(ow) as usize);
            (
                tmpl,
                params,
                force_universal,
                bg,
                single_line,
                vertical,
                skin_ptr,
                ext_ptr,
                owners_ptr,
            )
        },
        move |&(_, ref overlay_params, _, bg, single_line, vertical, _, _, _)| {
            let skin = ui.skin.get();
            let (tmpl_id, tmpl) = resolve_canvas_template(ui, Canvas::Display, &skin);
            let params = scene_params(&tmpl, None, Some(single_line), overlay_params);
            let script_package = script_package_for(ui, &tmpl_id);
            let scene = super::render_scene(super::SceneInput {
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
                script_package,
            });
            with_capture_background(bg, scene)
        },
    )
    .into_any(),))
}

/// The independent lyrics window's dialogue box or declarative scene template.
pub fn lyrics_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::view::{dynamic, signal};
    use nanatype_settings::LyricsSecondaryLine;

    dynamic(
        move || {
            let skin = ui.lyrics_skin.get();
            let (
                show_secondary,
                single_line,
                vertical,
                overlay_template,
                overlay_params,
                force_universal,
                bg,
            ) = ui.settings.with(|s| {
                (
                    s.lyrics.secondary_line != LyricsSecondaryLine::Off,
                    s.lyrics.single_line.resolve(s.skin.single_line),
                    Canvas::Lyrics.vertical_text(s, &skin),
                    s.overlays.lyrics.template.clone(),
                    s.overlays.lyrics.template_params.clone(),
                    s.overlays.lyrics.force_universal_template,
                    s.overlays.lyrics.background,
                )
            });
            let skin_ptr = Arc::as_ptr(&skin) as usize;
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = ui
                .external_template_owners
                .with(|ow| Arc::as_ptr(ow) as usize);
            let urls_ptr = ui.lyrics_urls.with(|u| Arc::as_ptr(u) as usize);
            (
                show_secondary,
                single_line,
                vertical,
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
        move |&(
            show_secondary,
            single_line,
            vertical,
            _,
            ref overlay_params,
            _,
            bg,
            _,
            _,
            _,
            _,
        )| {
            let skin = ui.lyrics_skin.get();
            let external = ui.external_templates.get();
            let resolved = ui
                .settings
                .with(|s| Canvas::Lyrics.template(s, &skin, Some(&*external)));

            // Only the lyrics list reads the window's single-line switch as its mode.
            let mode_opt = (resolved.id == nanatype_theme::TEMPLATE_LYRICS).then_some(single_line);
            let params = scene_params(
                resolved.spec,
                Some(show_secondary),
                mode_opt,
                overlay_params,
            );
            let script_package = script_package_for(ui, &resolved.id);
            let template = Arc::new(resolved.spec.clone());

            let scene = super::render_scene(super::SceneInput {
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
                script_package,
            });
            with_capture_background(bg, scene)
        },
    )
}

/// A dynamic custom scene overlay window driven by `settings.overlays.custom`.
pub fn custom_overlay_window(ui: Ui, custom_id: String) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::view::{IntoView, dynamic, signal, widget};
    use nana_ui::runtime::{SizeChanged, Stack};

    let size_sig = signal([420.0_f32, 140.0]);
    let mirror_stage = ui.mirror();
    let cid_key = custom_id.clone();
    let cid_build = custom_id;

    dynamic(
        move || {
            let cfg = ui
                .settings
                .with(|s| s.overlays.custom.iter().find(|c| c.id == cid_key).cloned());
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(et) as usize);
            let skin_ptr = ui.custom_overlay_skins.with(|m| {
                m.get(&cid_key)
                    .map(|(sk, urls)| (Arc::as_ptr(sk) as usize, Arc::as_ptr(urls) as usize))
            });
            let main_ptr = ui.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let urls_ptr = ui.asset_urls.with(|u| Arc::as_ptr(u) as usize);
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
            let params = scene_params(resolved.spec, None, None, &cfg.overlay.template_params);
            let tmpl = Arc::new(resolved.spec.clone());
            let bg = chroma_paint(cfg.overlay.background);
            let vertical = cfg.overlay.vertical_text && skin.dialogue.responsive.is_some();
            let script_package = ui
                .external_template_owners
                .with_untracked(|owners| owners.get(&resolved.id).cloned());
            let scene = super::render_scene(super::SceneInput {
                stage: mirror_stage,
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
                    l.paint_colors.background = Some(color);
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

/// The history window's scene template (the skin's message log unless the
/// overlay picks another).
pub fn history_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    log_window(ui, *ui, Canvas::History)
}

/// The viewer danmaku window's scene template (the skin's danmaku log unless
/// the overlay picks another).
pub fn danmaku_window(ui: Ui) -> impl nana_ui::runtime::view::IntoView {
    log_window(ui, ui.danmaku_log(), Canvas::Danmaku)
}

/// A log window: `stage` is the log view it shows (history or danmaku), and
/// the scene's `history.*` bindings read that same log.
fn log_window(ui: Ui, stage: Stage, canvas: Canvas) -> impl nana_ui::runtime::view::IntoView {
    use nana_ui::runtime::Stack;
    use nana_ui::runtime::view::{IntoView, dynamic, signal, watch_effect, widget};

    dynamic(
        move || {
            let (tmpl, params, force_universal, bg) = ui.settings.with(|s| {
                let o = canvas.overlay(s);
                (
                    o.template.clone(),
                    o.template_params.clone(),
                    o.force_universal_template,
                    o.background,
                )
            });
            let skin_ptr = ui.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let ext_ptr = ui.external_templates.with(|et| Arc::as_ptr(et) as usize);
            let owners_ptr = ui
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
        move |(_, overlay_params, _, bg, _, _, _)| {
            let skin = ui.skin.get();
            let (tmpl_id, tmpl) = resolve_canvas_template(ui, canvas, &skin);
            let params = scene_params(&tmpl, None, None, overlay_params);
            let script_package = script_package_for(ui, &tmpl_id);
            let external = ui.external_templates.get();
            let size_sig = signal(ui.settings.with_untracked(|s| {
                let (w, h) =
                    crate::canvas::size_of_with_templates(canvas, &skin, s, Some(&*external));
                [w, h]
            }));
            // The message log reports the window's laid-out size.
            watch_effect(move || {
                let (w, h) = (stage.history_width.get(), stage.history_height.get());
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
                urls: ui.asset_urls.get(),
                media: ui.media_scene,
                lyrics: ui.lyrics_scene,
                display: ui.display,
                history: stage.history,
                partner: ui.partner_scene,
                size: size_sig,
                single_line: signal(false),
                is_vertical: signal(false),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package,
            }))
            .into_any()
        },
    )
}
