//! A custom scene's own choices: the template it shows, the skin it
//! draws that with, why that pair cannot work, and the template's params.

use crate::ui::settings::pages::*;
use crate::windows::OverlayId;

/// A template a custom scene can show: its id, its name in `locale` and,
/// when `skin` cannot draw it, why.
pub(crate) struct SceneTemplate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) unusable: Option<String>,
}

/// Every template a custom scene can show (built in, then the skin's, then
/// installed packages'), with what `skin` makes of each.
pub(crate) fn scene_templates(
    ui: Ui,
    skin: &nanatype_skin::PreparedSkin,
    force_universal: bool,
    locale: Locale,
) -> Vec<SceneTemplate> {
    let mut ids: Vec<String> = nanatype_template::builtin_templates()
        .keys()
        .cloned()
        .collect();
    for id in skin.templates.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ui.scene.external_templates.with_untracked(|ext| {
        for id in ext.keys() {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
    });
    let tag = locale.tag();
    let external = ui.scene.external_templates.get_untracked();
    ids.into_iter()
        .map(|id| {
            let resolved = crate::canvas::resolve_overlay_template(
                &id,
                skin,
                Some(&*external),
                force_universal,
            );
            let name = resolved
                .as_ref()
                .map(|r| nanatype_pkg::localized(&r.spec.name, tag, ""))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let unusable = resolved.and_then(|r| {
                let compat = crate::ui::scene::check_skin_template(skin, r.spec);
                crate::ui::scene::format_compat_short(&compat, locale)
            });
            SceneTemplate { id, name, unusable }
        })
        .collect()
}

pub(super) fn custom_overlay_template_options(
    ui: Ui,
    skin: &nanatype_skin::PreparedSkin,
    force_universal: bool,
    locale: Locale,
) -> Vec<SelectOption> {
    scene_templates(ui, skin, force_universal, locale)
        .into_iter()
        .map(|t| {
            let label = if t.name == t.id {
                t.id.clone()
            } else {
                format!("{} ({})", t.name, t.id)
            };
            let opt = SelectOption::new(t.id, label);
            match t.unusable {
                Some(reason) => opt.hint(reason).disabled(true),
                None => opt,
            }
        })
        .collect()
}

pub(super) fn custom_overlay_skin_options(
    ui: Ui,
    template_id: &str,
    force_universal: bool,
    locale: Locale,
) -> Vec<SelectOption> {
    let external = ui.scene.external_templates.get_untracked();
    let global_skin = ui.display.skin.get_untracked();
    let mut follow = SelectOption::new(
        String::new(),
        I18N.t_in(locale, "lyrics-skin-override-follow"),
    );
    if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
        &global_skin,
        template_id,
        Some(&*external),
        force_universal,
    ) && let Some(reason) = crate::ui::scene::format_compat_short(&compat, locale)
    {
        follow = follow.hint(reason).disabled(true);
    }
    let mut opts = vec![follow];
    ui.media.skins.with_untracked(|rows| {
        for r in rows.iter() {
            let Some(skin) = r.skin.as_ref() else {
                continue;
            };
            let mut opt = SelectOption::new(r.id.clone(), r.name.clone());
            if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
                skin,
                template_id,
                Some(&*external),
                force_universal,
            ) && let Some(reason) = crate::ui::scene::format_compat_short(&compat, locale)
            {
                opt = opt.hint(reason).disabled(true);
            }
            opts.push(opt);
        }
    });
    opts
}

fn effective_custom_skin(
    ui: Ui,
    custom_id: &str,
    skin_override: Option<&str>,
) -> Arc<nanatype_skin::PreparedSkin> {
    if let Some(override_id) = skin_override.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(row_skin) = ui.media.skins.with_untracked(|rows| {
            rows.iter()
                .find(|r| r.id == override_id)
                .and_then(|r| r.skin.clone())
        }) {
            return row_skin;
        }
        if let Some(prepared) = ui.scene.overlay_skins.with_untracked(|m| {
            m.get(&OverlayId::Custom(custom_id.to_owned()))
                .map(|(sk, _)| sk.clone())
        }) {
            return prepared;
        }
    }
    ui.display.skin.get_untracked()
}

/// The template picker of custom scene `custom_id`: lists what its skin can
/// draw and refuses a template that skin cannot.
pub(super) fn template_select(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let (init_template, init_skin_id, init_force_universal) =
        ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .map(|c| {
                    (
                        c.overlay.template.clone().unwrap_or_default(),
                        c.overlay.skin.clone(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
    let init_skin = effective_custom_skin(ui, &custom_id, init_skin_id.as_deref());
    let tmpl_opts = custom_overlay_template_options(ui, &init_skin, init_force_universal, locale);
    let cid_tmpl_r = custom_id.clone();
    let cid_tmpl_w = custom_id.clone();
    let cid_tmpl_opts = custom_id;
    let tmpl_cache = signal((init_skin_id, init_force_universal));
    widget(
        Select::new(Some(init_template))
            .options(tmpl_opts)
            .accessible_name(ui.now_t("windows-custom-template"))
            .size(ControlSize::Small),
    )
    .bind(move |s: &mut Select| {
        let (v_str, skin_id, force_uni) = ui.chrome.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_tmpl_r)
                .map(|c| {
                    (
                        c.overlay.template.clone().unwrap_or_default(),
                        c.overlay.skin.clone(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
        let next_key = (skin_id.clone(), force_uni);
        if tmpl_cache.with_untracked(|prev| *prev != next_key) {
            tmpl_cache.set(next_key);
            let eff_skin = effective_custom_skin(ui, &cid_tmpl_r, skin_id.as_deref());
            s.options = custom_overlay_template_options(ui, &eff_skin, force_uni, locale);
        }
        let v: Arc<str> = v_str.into();
        if s.value.as_ref() != Some(&v) {
            s.value = Some(v);
        }
    })
    .on_cx(move |_, e: &SelectChanged, cx| {
        let v = e.value.to_string();
        let cid = cid_tmpl_w.clone();
        let (skin_id, force_uni) = ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_tmpl_opts)
                .map(|c| (c.overlay.skin.clone(), c.overlay.force_universal_template))
                .unwrap_or_default()
        });
        let eff_skin = effective_custom_skin(ui, &cid_tmpl_opts, skin_id.as_deref());
        let ext = ui.scene.external_templates.get_untracked();
        if let Some(compat) =
            crate::ui::scene::check_skin_for_template_id(&eff_skin, &v, Some(&*ext), force_uni)
            && !compat.compatible
        {
            return;
        }
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlayTemplate {
            target: OverlayId::Custom(cid),
            template: Some(v),
        }));
    })
    .into_any()
}

/// The params the overlay's template declares, rebuilt when the overlay
/// switches template or skin.
pub(crate) fn custom_overlay_params(ui: Ui, custom_id: String) -> AnyView {
    let read_id = custom_id.clone();
    dynamic(
        move || {
            let (template, force_universal) = ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == read_id)
                    .map(|c| {
                        (
                            c.overlay.template.clone().unwrap_or_default(),
                            c.overlay.force_universal_template,
                        )
                    })
                    .unwrap_or_default()
            });
            let skin = ui
                .scene
                .overlay_skins
                .with(|m| {
                    m.get(&OverlayId::Custom(read_id.clone()))
                        .map(|(sk, _)| sk.clone())
                })
                .unwrap_or_else(|| ui.display.skin.get());
            let external = ui.scene.external_templates.get();
            // Pointers, so editing a param (a settings change) keeps the panel.
            (
                template,
                force_universal,
                Arc::as_ptr(&skin) as usize,
                Arc::as_ptr(&external) as usize,
            )
        },
        move |(template, force_universal, _, _)| {
            let (skin, external) = nana_ui::runtime::view::untrack(|| {
                (
                    ui.scene
                        .overlay_skins
                        .with(|m| {
                            m.get(&OverlayId::Custom(custom_id.clone()))
                                .map(|(sk, _)| sk.clone())
                        })
                        .unwrap_or_else(|| ui.display.skin.get()),
                    ui.scene.external_templates.get(),
                )
            });
            let spec = crate::canvas::resolve_overlay_template(
                template,
                &skin,
                Some(&*external),
                *force_universal,
            )
            .map(|r| Arc::new(r.spec.clone()))?;
            let panel = crate::ui::param_controls::overlay_view(
                *ui,
                OverlayId::Custom(custom_id.clone()),
                spec,
            )?;
            Some(
                widget(
                    Stack::column(0.0)
                        .padding_step(
                            crate::ui::kit::inset::step::CARD,
                            crate::ui::kit::inset::step::CARD,
                        )
                        .width(LengthSpec::Fill),
                )
                .children(panel),
            )
        },
    )
    .into_any()
}

/// The skin custom scene `custom_id` draws with: the main one, or one of its
/// own. A skin that cannot draw the scene's template is refused.
pub(super) fn skin_select(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let (init_template, init_skin_id, init_force_universal) =
        ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .map(|c| {
                    (
                        c.overlay.template.clone().unwrap_or_default(),
                        c.overlay.skin.clone(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
    let skin_opts = custom_overlay_skin_options(ui, &init_template, init_force_universal, locale);
    let cid_read = custom_id.clone();
    let cid_write = custom_id;
    let skin_cache = signal((init_template, init_force_universal));
    widget(
        Select::new(Some(init_skin_id.unwrap_or_default()))
            .options(skin_opts)
            .size(ControlSize::Small),
    )
    .bind(move |s: &mut Select| {
        let (skin_val, tmpl_id, force_uni) = ui.chrome.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_read)
                .map(|c| {
                    (
                        c.overlay.skin.clone().unwrap_or_default(),
                        c.overlay.template.clone().unwrap_or_default(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
        let next_key = (tmpl_id.clone(), force_uni);
        if skin_cache.with_untracked(|prev| *prev != next_key) {
            skin_cache.set(next_key);
            s.options = custom_overlay_skin_options(ui, &tmpl_id, force_uni, locale);
        }
        let v: Arc<str> = skin_val.into();
        if s.value.as_ref() != Some(&v) {
            s.value = Some(v);
        }
    })
    .on_cx(move |_, e: &SelectChanged, cx| {
        let v = e.value.to_string();
        let (tmpl_id, force_uni) = ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_write)
                .map(|c| {
                    (
                        c.overlay.template.clone().unwrap_or_default(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
        let eff_skin = effective_custom_skin(ui, &cid_write, (!v.is_empty()).then_some(v.as_str()));
        let ext = ui.scene.external_templates.get_untracked();
        if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
            &eff_skin,
            &tmpl_id,
            Some(&*ext),
            force_uni,
        ) && !compat.compatible
        {
            return;
        }
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlaySkin {
            target: OverlayId::Custom(cid_write.clone()),
            skin: (!v.is_empty()).then_some(v),
        }));
    })
    .into_any()
}

/// Why custom scene `custom_id`'s skin cannot draw its template, when it
/// cannot.
pub(super) fn compat_banner(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let read = custom_id.clone();
    dynamic(
        move || {
            let (template_id, skin_id, force_uni) = ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == read)
                    .map(|c| {
                        (
                            c.overlay.template.clone().unwrap_or_default(),
                            c.overlay.skin.clone(),
                            c.overlay.force_universal_template,
                        )
                    })
                    .unwrap_or_default()
            });
            let ext_ptr = ui
                .scene
                .external_templates
                .with(|e| Arc::as_ptr(e) as usize);
            let skin_ptr = ui.display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let custom_ptr = ui.scene.overlay_skins.with(|m| {
                m.get(&OverlayId::Custom(read.clone()))
                    .map(|(sk, _)| Arc::as_ptr(sk) as usize)
            });
            (
                template_id,
                skin_id,
                force_uni,
                ext_ptr,
                skin_ptr,
                custom_ptr,
            )
        },
        move |(template_id, skin_id, force_uni, _, _, _)| {
            let eff_skin = effective_custom_skin(ui, &custom_id, skin_id.as_deref());
            let ext = ui.scene.external_templates.get_untracked();
            let compat = crate::ui::scene::check_skin_for_template_id(
                &eff_skin,
                template_id,
                Some(&*ext),
                *force_uni,
            )?;
            let msg = crate::ui::scene::format_compat_reason(template_id, &compat, locale)?;
            Some(crate::ui::kit::callout(crate::ui::kit::Tone::Danger, msg))
        },
    )
    .into_any()
}
