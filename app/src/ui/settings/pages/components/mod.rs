//! Appearance & Playback → Skins & components: on the left the whole skin
//! and every component in use (the dialogue, history, danmaku, lyrics and
//! each custom scene), on the right the settings of the one selected over a
//! single preview. A component is a template, a look and a window; what
//! changes the picture stays in the preview until it is applied.

use super::*;
use crate::windows::OverlayId;

pub(super) mod add;
mod choices;
mod editor;
mod list;
mod window;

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
/// Read from `s`, tracking the skin and the templates that name it.
pub(crate) fn name_in(ui: Ui, s: &Settings, id: &OverlayId) -> String {
    let key = match id {
        OverlayId::Display => "windows-display",
        OverlayId::History => "windows-history",
        OverlayId::Danmaku => "windows-danmaku",
        OverlayId::Lyrics => "windows-lyrics",
        OverlayId::Custom(cid) => {
            let Some(scene) = s.overlays.custom.iter().find(|c| &c.id == cid) else {
                return cid.clone();
            };
            let label = scene.label.trim();
            if !label.is_empty() && label != cid {
                return label.to_owned();
            }
            let tag = ui.chrome.locale.get().tag();
            let skin = ui.display.skin.get();
            let external = ui.scene.external_templates.get();
            return crate::canvas::resolve_overlay_template(
                scene.overlay.template.as_deref().unwrap_or_default(),
                &skin,
                Some(&*external),
                false,
            )
            .map(|r| nanatype_pkg::localized(&r.spec.name, tag, "").to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| cid.clone());
        }
    };
    ui.now_t(key)
}

/// A stable node-key fragment for `id`.
fn component_key(id: &OverlayId) -> String {
    match id {
        OverlayId::Custom(cid) => format!("custom-{cid}"),
        _ => id.key().into_owned(),
    }
}

/// The narrowest the list and the editor get side by side; the page stacks
/// them below that.
const LIST_MIN_W: f32 = 208.0;
const EDITOR_MIN_W: f32 = 380.0;

/// The list beside the editor of what is selected in it.
pub(super) fn page(ui: Ui) -> AnyView {
    let column = |basis: f32, grow: f32, view: AnyView| {
        widget(
            Stack::column(0.0)
                .grow(grow)
                .shrink(1.0)
                .with_layout(move |l| {
                    l.flex_basis = Some(LengthSpec::Px(basis));
                    // Without a floor the editor's grow squeezes the list.
                    l.min_width = Some(LengthSpec::Px(basis));
                }),
        )
        .children(view)
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::SECTION)
            .wrap(true)
            .align(AlignSpec::Start)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::SECTION))),
    )
    .key("components-page")
    .children((
        column(LIST_MIN_W, 1.0, list::list(ui)),
        // All the room beyond the list's own goes here.
        column(EDITOR_MIN_W, 999.0, editor::editor(ui)),
    ))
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

#[cfg(test)]
mod tests {
    use super::choices::{skin_options, template_options};
    use super::*;
    use crate::ui::settings::EditTab;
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
        settings.skin.id = "nanatype.subtitle".into();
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

        let scene = OverlayId::Custom("scene-1".into());
        let tmpl_opts = template_options(ui, &scene);
        let strict_opt = tmpl_opts
            .iter()
            .find(|o| &*o.value == "ext.strict_kit")
            .expect("external template option present");
        assert!(strict_opt.disabled);
        let hint = strict_opt.hint.as_deref().unwrap_or("");
        assert!(hint.contains("NanaCard"));
        assert!(hint.contains("NanaProgress"));

        let skin_opts = skin_options(ui, &scene);
        let follow_opt = skin_opts.first().expect("follow global skin option");
        assert!(follow_opt.disabled);
        assert!(
            follow_opt
                .hint
                .as_deref()
                .is_some_and(|h| h.contains("NanaCard"))
        );

        // The page mounts cleanly with the incompatible scene selected.
        ui.settings_ui.component.set(Some(scene));
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || page(ui))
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

    /// The page over a prepared preview of halo, with danmaku in a window of
    /// its own and `id` selected.
    fn mounted(
        id: Option<OverlayId>,
        tab: EditTab,
    ) -> (Ui, nana_ui_devtools::agent::RuntimeAgentSession) {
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
        ui.settings_ui.component.set(id);
        ui.settings_ui.edit_tab.set(tab);
        let doc_id = DocumentId::new(31).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || page(ui))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 720, 2400).unwrap();
        session.flush().unwrap();
        (ui, session)
    }

    fn keyed(session: &mut nana_ui_devtools::agent::RuntimeAgentSession, key: &str) -> bool {
        session.flush().unwrap();
        session.accessibility_dump().iter().any(|n| {
            n.bounds.height > 0.0 && n.agent_path.as_deref().is_some_and(|p| p.ends_with(key))
        })
    }

    #[test]
    fn a_components_settings_are_split_by_what_they_change() {
        let groups = [
            (
                EditTab::Template,
                &[
                    "skin-overflow",
                    "skin-part-name-visible",
                    "component-template",
                ][..],
            ),
            (
                EditTab::Look,
                &[
                    "skin-edit-size-display",
                    "skin-edit-line-display",
                    "skin-part-name-scale",
                    "skin-part-decor-scale",
                    "component-skin",
                ][..],
            ),
        ];
        let (ui, mut session) = mounted(Some(OverlayId::Display), EditTab::Template);
        for (tab, _) in &groups {
            ui.settings_ui.edit_tab.set(*tab);
            for (owner, keys) in &groups {
                for key in *keys {
                    assert_eq!(keyed(&mut session, key), owner == tab, "{key} in {tab:?}");
                }
            }
            for key in ["skin-edit-font", "skin-palette-text"] {
                assert!(!keyed(&mut session, key), "{key} belongs to the skin");
            }
        }
        // A single line has no box to overflow and no name plate.
        ui.settings_ui.edit_tab.set(EditTab::Template);
        crate::ui::preview::set_template(
            *ui,
            &OverlayId::Display,
            Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.into()),
        );
        assert!(!keyed(&mut session, "skin-overflow"));
        assert!(!keyed(&mut session, "skin-part-name-visible"));
    }

    #[test]
    fn a_skin_only_one_component_wears_is_edited_with_it() {
        let (ui, mut session) = mounted(Some(OverlayId::Danmaku), EditTab::Look);
        assert!(keyed(&mut session, "skin-edit-size-danmaku"));
        assert!(keyed(&mut session, "component-open-skin"));
        assert!(!keyed(&mut session, "skin-palette-text"));
        crate::ui::preview::change_overlay(*ui, &OverlayId::Danmaku, |d| {
            d.skin = Some(Some("nanatype.night".into()));
        });
        assert!(keyed(&mut session, "skin-palette-text"));
        assert!(!keyed(&mut session, "component-open-skin"));
        // Until it is applied the settings keep the main skin.
        assert_eq!(
            ui.chrome
                .settings
                .with_untracked(|s| s.overlays.danmaku.skin.clone()),
            None
        );
    }

    #[test]
    fn a_group_the_selection_lacks_falls_back_to_its_first() {
        let (ui, mut session) = mounted(None, EditTab::Window);
        assert!(keyed(&mut session, "skin-palette-text"));
        ui.settings_ui.edit_tab.set(EditTab::Effects);
        assert!(keyed(&mut session, "skins-motion"));
        ui.settings_ui.component.set(Some(OverlayId::History));
        assert!(!keyed(&mut session, "skins-motion"));
        assert!(
            session
                .accessibility_dump()
                .iter()
                .any(|n| n.label.as_deref() == Some(ui.now_t("components-content").as_str()))
        );
    }

    #[test]
    fn picking_a_skin_keeps_the_old_one_for_what_it_cannot_draw() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut settings = Settings::default();
        settings.skin.id = "nanatype.halo".into();
        settings.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            overlay: nanatype_settings::OverlaySettings {
                window: Default::default(),
                template: Some(nanatype_template::TEMPLATE_NOW_PLAYING.into()),
            },
            ..Default::default()
        });
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let ui = Ui::new(Arc::new(settings), skin, Locale::ZhCn);
        ui.media
            .skins
            .set(Arc::new(crate::ui::skin_rows(&registry, Locale::ZhCn)));
        let scene = OverlayId::Custom("scene-1".into());
        crate::ui::preview::pick_skin(ui, "nanatype.subtitle");
        let staged = crate::ui::preview::staged(*ui);
        assert_eq!(staged.skin.id, "nanatype.subtitle");
        assert_eq!(scene.skin_override(&staged), Some("nanatype.halo"));
        assert_eq!(OverlayId::Display.skin_override(&staged), None);
        // Another pick decides again, and picking the one in use is no change.
        crate::ui::preview::pick_skin(ui, "nanatype.halo");
        assert!(crate::ui::preview::pending(ui).changes.is_empty());
    }
}
