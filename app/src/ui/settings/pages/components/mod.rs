//! Appearance & Playback → Skins & components: the active skin inline,
//! then every window a skin draws (the dialogue, history, danmaku, lyrics
//! and each custom scene) as an expandable row. Expanding shows its window
//! and Spout/Syphon switches; its gear opens the full component page.

use super::*;
use crate::windows::OverlayId;
use nana_ui::runtime::view::{collapse, disclosure_toggle, keyed};

mod custom;
mod look;
mod window;

use custom::scene_templates;

/// The components in use, in list order: the dialogue and history always,
/// danmaku while it has a window of its own, lyrics while lyrics are on,
/// then every custom scene.
fn in_use(s: &Settings) -> Vec<OverlayId> {
    let mut ids = vec![OverlayId::Display, OverlayId::History];
    if s.history.chat.separate {
        ids.push(OverlayId::Danmaku);
    }
    if s.lyrics.enabled {
        ids.push(OverlayId::Lyrics);
    }
    ids.extend(
        s.overlays
            .custom
            .iter()
            .map(|c| OverlayId::Custom(c.id.clone())),
    );
    ids
}

/// Whether `id` is a component in use, so its page can show.
pub(super) fn in_use_now(s: &Settings, id: &OverlayId) -> bool {
    in_use(s).contains(id)
}

/// A component's name: the built-ins' own, a scene's label or else its
/// template's name. A new scene is labelled with its id (`scene-1`), which
/// names nothing to the user, so that counts as none.
pub(crate) fn component_name(ui: Ui, id: &OverlayId) -> String {
    let key = match id {
        OverlayId::Display => "windows-display",
        OverlayId::History => "windows-history",
        OverlayId::Danmaku => "windows-danmaku",
        OverlayId::Lyrics => "windows-lyrics",
        OverlayId::Custom(cid) => {
            let (label, template) = ui.chrome.settings.with_untracked(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| &c.id == cid)
                    .map(|c| {
                        (
                            c.label.trim().to_owned(),
                            c.overlay.template.clone().unwrap_or_default(),
                        )
                    })
                    .unwrap_or_default()
            });
            if !label.is_empty() && label != *cid {
                return label;
            }
            let tag = ui.chrome.locale.get_untracked().tag();
            let skin = ui.display.skin.get_untracked();
            let external = ui.scene.external_templates.get_untracked();
            return crate::canvas::resolve_overlay_template(
                &template,
                &skin,
                Some(&*external),
                false,
            )
            .map(|r| nanatype_pkg::localized(&r.spec.name, tag, ""))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| cid.clone());
        }
    };
    ui.now_t(key)
}

/// Open component `id`'s full settings page.
fn open_button(ui: Ui, id: OverlayId, name: &str) -> AnyView {
    let label = ui.tr("components-open", &[("name", name.to_owned().into())]);
    widget(crate::ui::kit::icon_button_small(ti::SETTINGS, label, true))
        .key(format!("component-open-{}", component_key(&id)))
        .on(move |_: &Activate| ui.settings_ui.component.set(Some(id.clone())))
        .into_any()
}

/// A stable node-key fragment for `id`.
fn component_key(id: &OverlayId) -> String {
    match id {
        OverlayId::Display => "display".into(),
        OverlayId::History => "history".into(),
        OverlayId::Danmaku => "danmaku".into(),
        OverlayId::Lyrics => "lyrics".into(),
        OverlayId::Custom(cid) => format!("custom-{cid}"),
    }
}

/// One collapsed component row; expanding shows its two direct output
/// switches without navigating away.
fn component_row(ui: Ui, id: OverlayId) -> AnyView {
    let name = component_name(ui, &id);
    let key = component_key(&id);
    let toggle_key = key.clone();
    let toggle_open = move || {
        ui.settings_ui
            .component_expanded
            .with(|open| open.as_deref() == Some(toggle_key.as_str()))
    };
    let body_key = key.clone();
    let body_open = move || {
        ui.settings_ui
            .component_expanded
            .with(|open| open.as_deref() == Some(body_key.as_str()))
    };
    let set_key = key.clone();
    let header = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_xy(inset::CARD, 0.0),
    )
    .children(keyed(
        format!("component-toggle-{key}"),
        disclosure_toggle(name.clone(), toggle_open)
            .size(ControlSize::Small)
            .trailing(open_button(ui, id.clone(), &name))
            .on_toggle(move |next| {
                if next {
                    ui.settings_ui.component_expanded.set(Some(set_key.clone()));
                } else if ui
                    .settings_ui
                    .component_expanded
                    .with_untracked(|open| open.as_deref() == Some(set_key.as_str()))
                {
                    ui.settings_ui.component_expanded.set(None);
                }
            }),
    ))
    .into_any();
    let switches = window::switch_rows(ui, &id)
        .into_iter()
        .map(|(row, _)| row)
        .collect::<Vec<_>>();
    let body = widget(Stack::column(0.0).width(LengthSpec::Fill))
        .key(format!("component-switches-{key}"))
        .children(switches)
        .into_any();
    widget(Stack::column(0.0).width(LengthSpec::Fill))
        .key(format!("component-row-{key}"))
        .children((header, collapse(body_open, body)))
        .into_any()
}

/// The merged skins-and-components page: the active skin, then every
/// component in use.
pub(super) fn components(ui: Ui) -> AnyView {
    let list = dynamic(
        move || {
            // What names and orders the rows: which components there are,
            // and the scenes' labels and templates.
            let ids = ui.chrome.settings.with(|s| {
                let names: Vec<(String, String)> = s
                    .overlays
                    .custom
                    .iter()
                    .map(|c| {
                        (
                            c.label.clone(),
                            c.overlay.template.clone().unwrap_or_default(),
                        )
                    })
                    .collect();
                (in_use(s), names)
            });
            let skin_ptr = ui.display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let ext_ptr = ui
                .scene
                .external_templates
                .with(|e| Arc::as_ptr(e) as usize);
            (ids, skin_ptr, ext_ptr, ui.chrome.locale.get())
        },
        move |((ids, _), _, _, _)| {
            // The anchor sits on the card: a switch over views lays out no
            // box of its own to scroll to.
            anchor(
                "components",
                section_tools(
                    ui,
                    "components-in-use",
                    vec![add_menu(ui)],
                    ids.iter()
                        .cloned()
                        .map(|id| (component_row(ui, id), None))
                        .collect::<Vec<_>>(),
                ),
            )
        },
    );
    crate::ui::kit::sections((skins::card(ui), list))
}

/// Under Advanced: the live counts the scene templates read.
pub(super) fn components_advanced(ui: Ui) -> AnyView {
    let reset_btn = widget(
        Button::new(ui.now_t("windows-custom-stats-reset"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::ResetChatStats);
    })
    .into_any();
    section(
        ui,
        "",
        vec![row(
            ui,
            "windows-custom-stats-row",
            Some("windows-custom-stats-hint"),
            reset_btn,
        )],
    )
}

/// "Add component" in the in-use heading: the built-ins not in use, then a
/// scene per template, each refused with the reason when the main skin
/// cannot draw it.
pub(super) fn add_menu(ui: Ui) -> AnyView {
    let open = signal(false);
    dynamic(
        move || {
            let (lyrics, danmaku, scenes) = ui.chrome.settings.with(|s| {
                (
                    !s.lyrics.enabled,
                    !s.history.chat.separate,
                    s.overlays.custom.len() < nanatype_settings::MAX_CUSTOM_OVERLAYS,
                )
            });
            (
                ui.chrome.locale.get(),
                (lyrics, danmaku, scenes),
                ui.display.skin.with(|sk| Arc::as_ptr(sk) as usize),
                ui.scene
                    .external_templates
                    .with(|e| Arc::as_ptr(e) as usize),
            )
        },
        move |&(locale, (lyrics, danmaku, scenes), _, _)| {
            let mut items: Vec<AnyView> = Vec::new();
            let mut item = |key: String,
                            glyph: nana_ui::runtime::Icon,
                            text: String,
                            unusable: Option<String>,
                            msg: Box<dyn Fn() -> Msg + Send + Sync>| {
                let mut entry = ActionMenuItem::new(text).leading(glyph);
                if let Some(reason) = unusable {
                    entry = entry.hint(reason);
                    entry.disabled = true;
                }
                items.push(
                    widget(entry)
                        .key(key)
                        .on_cx(move |_, _: &Activate, cx| {
                            open.set(false);
                            cx.dispatch_program_all(msg());
                        })
                        .into_any(),
                );
            };
            if danmaku {
                item(
                    "component-add-danmaku".into(),
                    ti::MESSAGES,
                    ui.now_t("windows-danmaku"),
                    None,
                    Box::new(|| Msg::Settings(SettingsMsg::SetDanmakuSeparateAndVisible(true))),
                );
            }
            if lyrics {
                item(
                    "component-add-lyrics".into(),
                    ti::MUSIC,
                    ui.now_t("windows-lyrics"),
                    None,
                    Box::new(|| Msg::Lyrics(crate::msg::LyricsMsg::ToggleEnabled)),
                );
            }
            if scenes {
                // A new scene follows the main skin, so that skin decides
                // which templates it can draw.
                let skin = ui.display.skin.get_untracked();
                for t in scene_templates(ui, &skin, false, locale) {
                    item(
                        format!("component-add-scene-{}", t.id),
                        ti::LAYOUT_BOARD,
                        t.name,
                        t.unusable,
                        Box::new(move || {
                            Msg::Settings(SettingsMsg::AddCustomOverlay {
                                template: t.id.clone(),
                            })
                        }),
                    );
                }
            }
            let label = ui.now_t("components-add");
            let mut b = Button::new(label.clone())
                .icon(ti::PLUS)
                .size(ControlSize::Small);
            b.disabled = items.is_empty();
            let trigger = widget(b)
                .key("components-add")
                .on(move |_: &Activate| open.set(!open.get_untracked()));
            let mut menu = ActionMenu::new().trigger(label).bare_trigger(true);
            menu.popover.compact_trigger = true;
            menu.popover.alignment = nana_ui::runtime::PopoverAlignment::End;
            widget(menu)
                .trigger(trigger)
                .bind(move |m: &mut ActionMenu| m.popover.open = open.get())
                .on(move |e: &PopoverToggled| open.set(e.open))
                .on(move |_: &PopoverClosed| open.set(false))
                .children(items)
                .into_any()
        },
    )
    .into_any()
}

/// Take component `id` out of use: a scene goes, danmaku folds back into
/// the history, lyrics turn off. Asked twice; the list shows again after.
fn remove_row(ui: Ui, id: &OverlayId) -> Row {
    let target = id.clone();
    let label = ui.now_t("components-remove");
    let control = crate::ui::kit::confirm(
        *ui,
        ui.now_t("components-remove-confirm"),
        ui.now_t("windows-custom-remove"),
        move |armed| {
            widget(
                Button::new(label)
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("component-remove")
            .on(move |_: &Activate| armed.set(true))
            .into_any()
        },
        move || {
            ui.settings_ui.component.set(None);
            match &target {
                OverlayId::Custom(cid) => {
                    Msg::Settings(SettingsMsg::RemoveCustomOverlay(cid.clone()))
                }
                OverlayId::Danmaku => {
                    Msg::Settings(SettingsMsg::SetDanmakuSeparateAndVisible(false))
                }
                _ => Msg::Lyrics(crate::msg::LyricsMsg::ToggleEnabled),
            }
        },
    );
    row(
        ui,
        "components-remove",
        Some("components-remove-hint"),
        control,
    )
}

/// Component `id`'s own page: for a scene its template, skin and the
/// template's params; its sample and look; then its window; under Advanced
/// the rest.
pub(super) fn detail(ui: Ui, id: OverlayId) -> AnyView {
    let locale = ui.chrome.locale.get_untracked();
    let content = match &id {
        OverlayId::Custom(cid) => Some(crate::ui::kit::sections((
            custom::compat_banner(ui, cid.clone(), locale),
            section(
                ui,
                "components-content",
                vec![
                    row(
                        ui,
                        "windows-custom-template",
                        None,
                        widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
                            .children(custom::template_select(ui, cid.clone(), locale))
                            .into_any(),
                    ),
                    row(
                        ui,
                        "windows-custom-skin",
                        None,
                        widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
                            .children(custom::skin_select(ui, cid.clone(), locale))
                            .into_any(),
                    ),
                    Row::inset(custom::custom_overlay_params(ui, cid.clone())),
                ],
            ),
        ))),
        _ => None,
    };
    let mut window_rows = window::window_rows(ui, &id);
    if id == OverlayId::Display {
        window_rows.insert(0, (window::single_line_row(ui), None));
    }
    let switches = section_with(ui, "components-switches", window::switch_rows(ui, &id));
    let window = section_with(ui, "components-window", window_rows);
    let mut advanced: Vec<(Row, Shown)> = Vec::new();
    if matches!(id, OverlayId::Display | OverlayId::Lyrics) {
        advanced.extend(window::text_rows(ui, &id));
    }
    if id != OverlayId::Lyrics {
        advanced.push((window::force_universal_row(ui, &id), None));
    }
    if !matches!(id, OverlayId::Display | OverlayId::History) {
        advanced.push((remove_row(ui, &id), None));
    }
    crate::ui::kit::sections((
        content,
        switches,
        look::look(ui, id.clone()),
        window,
        collapsible_advanced(
            ui,
            "settings-advanced-title",
            section_with(ui, "", advanced),
        ),
    ))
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
            overlay: nanatype_settings::OverlaySettings {
                window: Default::default(),
                template: Some("ext.strict_kit".into()),
            },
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

        // The list and the incompatible scene's own page both mount cleanly.
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                crate::ui::kit::sections((
                    components(ui),
                    detail(ui, OverlayId::Custom("scene-1".into())),
                ))
            })
            .unwrap();
    }

    #[test]
    fn the_list_holds_what_is_in_use() {
        let mut s = Settings::default();
        assert_eq!(in_use(&s), vec![OverlayId::Display, OverlayId::History]);
        s.history.chat.separate = true;
        s.lyrics.enabled = true;
        s.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            ..Default::default()
        });
        assert_eq!(
            in_use(&s),
            vec![
                OverlayId::Display,
                OverlayId::History,
                OverlayId::Danmaku,
                OverlayId::Lyrics,
                OverlayId::Custom("scene-1".into()),
            ]
        );
        assert!(!in_use_now(&s, &OverlayId::Custom("scene-2".into())));
    }

    /// Component `id`'s page over a prepared preview of halo, with danmaku
    /// in a window of its own.
    fn page(id: OverlayId) -> (Ui, nana_ui_devtools::agent::RuntimeAgentSession) {
        use nana_ui_devtools::agent::RuntimeAgentSession;
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut settings = Settings::default();
        settings.skin.id = "nanatype.halo".into();
        settings.history.chat.separate = true;
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let ui = Ui::new(Arc::new(settings), skin, crate::i18n::Locale::ZhCn);
        ui.media.skins.set(Arc::new(crate::ui::skin_rows(
            &registry,
            crate::i18n::Locale::ZhCn,
        )));
        crate::ui::prepare_skin_preview(ui, &registry, "nanatype.halo", false).unwrap();
        let doc_id = DocumentId::new(31).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || detail(ui, id.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 720, 2400).unwrap();
        session.flush().unwrap();
        (ui, session)
    }

    fn keyed(session: &mut nana_ui_devtools::agent::RuntimeAgentSession, key: &str) -> bool {
        session
            .accessibility_dump()
            .iter()
            .any(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key)))
    }

    #[test]
    fn the_dialogues_page_owns_layout_but_not_skin_visual_style() {
        let (_, mut session) = page(OverlayId::Display);
        assert!(keyed(&mut session, "component-preview"));
        for key in [
            "skin-edit-size-display",
            "skin-edit-line-display",
            "skin-overflow",
            "skin-part-name-visible",
            "skin-part-name-scale",
            "skin-part-decor-scale",
            "skin-edit-save",
        ] {
            assert!(keyed(&mut session, key), "{key} belongs to the display");
        }
        for key in [
            "skin-edit-font",
            "skin-palette-text",
            "skin-palette-accent",
            "skin-palette-surface",
            "skin-palette-secondary",
        ] {
            assert!(!keyed(&mut session, key), "{key} belongs to the skin card");
        }
    }

    #[test]
    fn a_scene_page_owns_typography_but_not_font_color_or_skin_style() {
        let (_, mut session) = page(OverlayId::Danmaku);
        assert!(keyed(&mut session, "component-preview"));
        assert!(keyed(&mut session, "skin-edit-size-danmaku"));
        assert!(keyed(&mut session, "skin-edit-line-danmaku"));
        assert!(keyed(&mut session, "skin-edit-save"));
        assert!(!keyed(&mut session, "skin-edit-font"));
        assert!(!keyed(&mut session, "skin-palette-text"));
        assert!(!keyed(&mut session, "skin-overflow"));
    }
}
