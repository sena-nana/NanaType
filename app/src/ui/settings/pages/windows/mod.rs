use super::*;

mod custom;
mod standard;

pub(crate) use custom::{custom_overlay_params as scene_template_params, scene_templates};

pub(super) fn windows(ui: Ui) -> AnyView {
    let mut groups: Vec<AnyView> = standard::OVERLAYS
        .iter()
        .cloned()
        .map(|kind| {
            let is_display =
                kind == crate::windows::AppWindow::Overlay(crate::windows::OverlayId::Display);
            let is_danmaku =
                kind == crate::windows::AppWindow::Overlay(crate::windows::OverlayId::Danmaku);
            let group = standard::window_group(ui, kind);
            if is_display {
                anchor("windows", group)
            } else if is_danmaku {
                widget(Stack::column(0.0))
                    .visible(move || ui.chrome.settings.with(|s| s.history.chat.separate))
                    .children(group)
                    .into_any()
            } else {
                group
            }
        })
        .collect();
    groups.push(custom::custom_overlays_section(ui));
    crate::ui::kit::sections(groups)
}

pub(super) fn windows_advanced(ui: Ui) -> AnyView {
    standard::windows_advanced(ui)
}

/// A select bound to one field of an overlay window's shared config;
/// options are `(value, message key)`.
pub(super) fn overlay_window_select(
    ui: Ui,
    target: crate::windows::OverlayId,
    accessible_name: String,
    options: &[(&'static str, &'static str)],
    get: fn(&nanatype_settings::OverlayWindowConfig) -> &'static str,
    on_change: impl Fn(&str) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let target_init = target.clone();
    let target_bind = target;
    let opts: Vec<SelectOption> = select_keys(ui, options)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(
                    ui.chrome
                        .settings
                        .with_untracked(|s| target_init.window_config(s).map_or("", get))
                        .to_owned(),
                ))
                .options(opts)
                .accessible_name(accessible_name)
                .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .chrome
                    .settings
                    .with(|x| target_bind.window_config(x).map_or("", get))
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(on_change(e.value.as_ref())));
            }),
        )
        .into_any()
}

pub(super) fn background_rows_for(
    ui: Ui,
    target: crate::windows::OverlayId,
    bg_name: String,
    chroma_name: String,
) -> [(Row, Shown); 2] {
    let target_vis = target.clone();
    let target_bg = target.clone();
    let target_chroma = target.clone();
    let bg_row = row(
        ui,
        "windows-background",
        Some("windows-background-tip"),
        overlay_window_select(
            ui,
            target.clone(),
            bg_name,
            &[
                ("transparent", "windows-background-transparent"),
                ("chroma", "windows-background-chroma"),
            ],
            |o| match o.background {
                CaptureBackground::Transparent => "transparent",
                CaptureBackground::Chroma { .. } => "chroma",
            },
            move |v| SettingsMsg::SetOverlayBackground {
                target: target_bg.clone(),
                background: if v == "chroma" {
                    CaptureBackground::Chroma {
                        color: nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                    }
                } else {
                    CaptureBackground::Transparent
                },
            },
        ),
    );
    [
        (
            if target == crate::windows::OverlayId::Display {
                anchor_row("windows-background", bg_row)
            } else {
                bg_row
            },
            None,
        ),
        shown_if(
            row(
                ui,
                "windows-chroma-color",
                None,
                overlay_window_select(
                    ui,
                    target,
                    chroma_name,
                    &[
                        ("green", "windows-chroma-green"),
                        ("blue", "windows-chroma-blue"),
                        ("magenta", "windows-chroma-magenta"),
                    ],
                    |o| match o.background {
                        CaptureBackground::Chroma { color } if color.g == 0 && color.r == 0 => {
                            "blue"
                        }
                        CaptureBackground::Chroma { color } if color.g == 0 && color.r > 0 => {
                            "magenta"
                        }
                        _ => "green",
                    },
                    move |v| SettingsMsg::SetOverlayChromaColor {
                        target: target_chroma.clone(),
                        color: match v {
                            "blue" => nanatype_model::Rgba8::rgb(0, 0, 255), // design-tokens: data
                            "magenta" => nanatype_model::Rgba8::rgb(255, 0, 255), // design-tokens: data
                            _ => nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                        },
                    },
                ),
            ),
            move || {
                ui.chrome.settings.with(|s| {
                    target_vis
                        .window_config(s)
                        .is_some_and(|o| matches!(o.background, CaptureBackground::Chroma { .. }))
                })
            },
        ),
    ]
}

pub(super) fn size_control_inner(
    ui: Ui,
    read_size: impl Fn(&Settings) -> Option<[f32; 2]> + Send + Sync + Clone + 'static,
    default_key: &'static str,
    reset_msg: impl Fn() -> Msg + Send + Sync + 'static,
) -> AnyView {
    let text = move || {
        let size = ui.chrome.settings.with(|s| read_size(s));
        match size {
            Some([w, h]) => format!("{}×{}", w.round(), h.round()),
            None => I18N.t_in(ui.chrome.locale.get(), default_key),
        }
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Text::new(text())
                .style({
                    let mut st = Type::Small.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                    crate::ui::tnum(l);
                    st
                })
                .color(SemanticColorRole::Muted),
        )
        .bind(move |t: &mut Text| {
            let s = text();
            if t.value != s {
                t.value = s;
            }
        }),
        {
            let mut btn = IconButton::new(ti::RESTORE, ui.now_t("windows-reset"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("windows-reset"));
            Arc::make_mut(&mut btn.style.layout).flex_shrink = Some(0.0);
            widget(btn).on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(reset_msg());
            })
        },
    ))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::custom::{custom_overlay_skin_options, custom_overlay_template_options};
    use super::*;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nanatype_settings::SceneOverlayConfig;
    use nanatype_skin::SkinRegistry;
    use nanatype_template::compile_sfc;
    use std::collections::BTreeMap;

    #[test]
    fn custom_overlay_selectors_badge_and_disable_incompatible_kit_pairs() {
        let sfc = r#"
<script setup>
defineMeta({
  name: "Strict Kit Card",
  default_size: [360, 140]
})
</script>
<template>
  <NanaCard>
    <NanaProgress :value="0.5" />
  </NanaCard>
</template>
"#;
        let compiled = compile_sfc("strict_kit.vue", sfc).unwrap();
        let mut ext = BTreeMap::new();
        ext.insert("ext.strict_kit".to_owned(), compiled.spec);

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let subtitle = registry.load("nanatype.subtitle").unwrap().skin;

        let mut settings = Settings::default();
        settings.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            label: "Strict".into(),
            template: "ext.strict_kit".into(),
            ..Default::default()
        });

        let ui = Ui::new(Arc::new(settings), subtitle.clone(), Locale::EnUs);
        ui.scene.external_templates.set(Arc::new(ext));
        ui.media
            .skins
            .set(Arc::new(crate::ui::skin_rows(&registry, Locale::EnUs)));

        let tmpl_opts = custom_overlay_template_options(ui, &subtitle, false, Locale::EnUs);
        let strict_opt = tmpl_opts
            .iter()
            .find(|o| &*o.value == "ext.strict_kit")
            .expect("external template option present");
        assert!(strict_opt.disabled);
        let hint = strict_opt.hint.as_deref().unwrap_or("");
        assert!(hint.contains("NanaCard"));
        assert!(hint.contains("NanaProgress"));

        let skin_opts = custom_overlay_skin_options(ui, "ext.strict_kit", false, Locale::EnUs);
        let follow_opt = skin_opts.first().expect("follow global skin option");
        assert!(follow_opt.disabled);
        assert!(
            follow_opt
                .hint
                .as_deref()
                .is_some_and(|h| h.contains("NanaCard"))
        );

        // Verify the windows settings page mounts cleanly with the incompatible custom overlay & toggle.
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || windows(ui))
            .unwrap();
    }
}
