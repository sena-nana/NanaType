use super::{background_rows_for, size_control_inner};
use crate::msg::WindowMsg;
use crate::ui::settings::pages::*;
use crate::windows::{AppWindow, OverlayId};

fn custom_size_control(ui: Ui, custom_id: String) -> AnyView {
    let cid_read = custom_id.clone();
    size_control_inner(
        ui,
        move |s| OverlayId::Custom(cid_read.clone()).saved_size(s),
        "windows-size-skin",
        move || {
            Msg::Window(WindowMsg::Reset(AppWindow::Overlay(OverlayId::Custom(
                custom_id.clone(),
            ))))
        },
    )
}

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
fn template_select(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let (init_template, init_skin_id, init_force_universal) =
        ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .map(|c| {
                    (
                        c.template.clone(),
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
                        c.template.clone(),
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

fn custom_overlay_group(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let (init_template, init_skin_id, init_force_universal) =
        ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .map(|c| {
                    (
                        c.template.clone(),
                        c.overlay.skin.clone(),
                        c.overlay.force_universal_template,
                    )
                })
                .unwrap_or_default()
        });
    let skin_opts = custom_overlay_skin_options(ui, &init_template, init_force_universal, locale);
    let lock_opts: Vec<SelectOption> = select_keys(
        ui,
        &[
            ("interactive", "windows-lock-interactive"),
            ("locked", "windows-lock-locked-short"),
        ],
    )
    .into_iter()
    .map(|(v, l)| SelectOption::new(v, l))
    .collect();

    let cid_vis_r = custom_id.clone();
    let cid_vis_w = custom_id.clone();
    let visible_ctl = widget(
        crate::ui::kit::compact_switch(ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_vis_r)
                .is_some_and(|c| c.overlay.visible)
        }))
        .accessible_name(custom_id.clone()),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.chrome.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_vis_r)
                .is_some_and(|c| c.overlay.visible)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlayVisible {
            target: OverlayId::Custom(cid_vis_w.clone()),
            visible: e.checked,
        }));
    })
    .into_any();

    let template_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(template_select(ui, custom_id.clone(), locale))
        .into_any();

    let cid_skin_r = custom_id.clone();
    let cid_skin_w = custom_id.clone();
    let cid_skin_opts = custom_id.clone();
    let skin_cache = signal((init_template, init_force_universal));
    let skin_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(init_skin_id.unwrap_or_default()))
                    .options(skin_opts)
                    .accessible_name(ui.now_t("windows-custom-skin"))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let (skin_val, tmpl_id, force_uni) = ui.chrome.settings.with(|x| {
                    x.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_skin_r)
                        .map(|c| {
                            (
                                c.overlay.skin.clone().unwrap_or_default(),
                                c.template.clone(),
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
                let cid = cid_skin_w.clone();
                let (tmpl_id, force_uni) = ui.chrome.settings.with_untracked(|s| {
                    s.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_skin_opts)
                        .map(|c| (c.template.clone(), c.overlay.force_universal_template))
                        .unwrap_or_default()
                });
                let eff_skin = effective_custom_skin(
                    ui,
                    &cid_skin_opts,
                    (!v.is_empty()).then_some(v.as_str()),
                );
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
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlaySkinOverride {
                    target: OverlayId::Custom(cid),
                    skin: (!v.is_empty()).then_some(v),
                }));
            }),
        )
        .into_any();

    let cid_lock_r = custom_id.clone();
    let cid_lock_w = custom_id.clone();
    let lock_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some("interactive".to_owned()))
                    .options(lock_opts)
                    .accessible_name(ui.now_t("windows-lock"))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .chrome
                    .settings
                    .with(|x| {
                        x.overlays
                            .custom
                            .iter()
                            .find(|c| c.id == cid_lock_r)
                            .map(|c| match c.overlay.lock {
                                Lock::Locked => "locked",
                                Lock::Interactive => "interactive",
                            })
                            .unwrap_or("interactive")
                    })
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlayLock {
                    target: OverlayId::Custom(cid_lock_w.clone()),
                    lock: if e.value.as_ref() == "locked" {
                        Lock::Locked
                    } else {
                        Lock::Interactive
                    },
                }));
            }),
        )
        .into_any();

    let cid_top_r = custom_id.clone();
    let cid_top_w = custom_id.clone();
    let top_ctl = widget(
        crate::ui::kit::compact_switch(ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_top_r)
                .is_some_and(|c| c.overlay.always_on_top)
        }))
        .accessible_name(ui.now_t("windows-on-top")),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.chrome.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_top_r)
                .is_some_and(|c| c.overlay.always_on_top)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlayOnTop {
            target: OverlayId::Custom(cid_top_w.clone()),
            on_top: e.checked,
        }));
    })
    .into_any();

    let cid_del = custom_id.clone();
    let remove_ctl = widget(
        Button::new(ui.now_t("windows-custom-remove"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::RemoveCustomOverlay(
            cid_del.clone(),
        )));
    })
    .into_any();

    let cid_lbl = custom_id.clone();
    let overlay_label = ui.chrome.settings.with_untracked(|s| {
        s.overlays
            .custom
            .iter()
            .find(|c| c.id == cid_lbl)
            .map(|c| c.label.trim().to_owned())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| cid_lbl.clone())
    });
    let cid_lbl_bind = custom_id.clone();
    let title_text = widget(Text::new(overlay_label.clone()).style(Type::Strong.style())).bind(
        move |t: &mut Text| {
            let next = ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_lbl_bind)
                    .map(|c| c.label.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| cid_lbl_bind.clone())
            });
            if t.value != next {
                t.value = next;
            }
        },
    );
    let title_left = if overlay_label != custom_id {
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .children((title_text, crate::ui::kit::mono_tag(&custom_id)))
        .into_any()
    } else {
        title_text.into_any()
    };

    let cid_uni_r = custom_id.clone();
    let cid_uni_w = custom_id.clone();
    let force_universal_ctl = widget(
        crate::ui::kit::compact_switch(ui.chrome.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_uni_r)
                .is_some_and(|c| c.overlay.force_universal_template)
        }))
        .accessible_name(ui.now_t("windows-force-universal")),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.chrome.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_uni_r)
                .is_some_and(|c| c.overlay.force_universal_template)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlayForceUniversal {
            target: OverlayId::Custom(cid_uni_w.clone()),
            force: e.checked,
        }));
    })
    .into_any();

    let cid_compat = custom_id.clone();
    let cid_compat_body = custom_id.clone();
    let compat_banner = dynamic(
        move || {
            let (template_id, skin_id, force_uni) = ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_compat)
                    .map(|c| {
                        (
                            c.template.clone(),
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
                m.get(&OverlayId::Custom(cid_compat.clone()))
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
            let eff_skin = effective_custom_skin(ui, &cid_compat_body, skin_id.as_deref());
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
    .into_any();

    let bg_rows = background_rows_for(
        ui,
        OverlayId::Custom(custom_id.clone()),
        ui.now_t("windows-background"),
        ui.now_t("windows-chroma-color"),
    );
    let [(bg_row, _), (chroma_row, chroma_shown)] = bg_rows;
    let rows = vec![
        Row::inset(
            widget(
                Stack::row(0.0)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .justify(JustifySpec::SpaceBetween)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((title_left, remove_ctl))
            .into_any(),
        ),
        row(ui, "windows-visible", None, visible_ctl),
        row(ui, "windows-custom-template", None, template_ctl),
        row(ui, "windows-custom-skin", None, skin_ctl),
        row(
            ui,
            "windows-force-universal",
            Some("windows-force-universal-hint"),
            force_universal_ctl,
        ),
        row(ui, "windows-lock", None, lock_ctl),
        row(ui, "windows-on-top", None, top_ctl),
        row(
            ui,
            "windows-size",
            None,
            custom_size_control(ui, custom_id.clone()),
        ),
        bg_row,
        Row::inset(
            widget(Stack::column(0.0))
                .visible(move || chroma_shown.as_ref().is_none_or(|cond| cond()))
                .children(Row::inset(chroma_row))
                .into_any(),
        ),
    ];
    let params = custom_overlay_params(ui, custom_id);
    widget(Stack::column(0.0))
        .children((crate::ui::kit::rows(rows), compat_banner, params))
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
                    .map(|c| (c.template.clone(), c.overlay.force_universal_template))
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

pub(super) fn custom_overlays_section(ui: Ui) -> AnyView {
    let add_btn = widget(
        Button::new(ui.now_t("windows-custom-add"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .bind(move |b: &mut Button| {
        b.disabled = ui
            .chrome
            .settings
            .with(|s| s.overlays.custom.len() >= nanatype_settings::MAX_CUSTOM_OVERLAYS);
    })
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddCustomOverlay {
            template: nanatype_template::TEMPLATE_NOW_PLAYING.into(),
        }));
    })
    .into_any();

    let reset_btn = widget(
        Button::new(ui.now_t("windows-custom-stats-reset"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::ResetChatStats);
    })
    .into_any();

    let list_row = Row::inset(dynamic(
        move || {
            let ids: Vec<String> = ui
                .chrome
                .settings
                .with(|s| s.overlays.custom.iter().map(|c| c.id.clone()).collect());
            let skins_ptr = ui.media.skins.with(|r| Arc::as_ptr(r) as usize);
            let ext_ptr = ui
                .scene
                .external_templates
                .with(|e| Arc::as_ptr(e) as usize);
            let skin_ptr = ui.display.skin.with(|sk| Arc::as_ptr(sk) as usize);
            (ids, skins_ptr, ext_ptr, skin_ptr, ui.chrome.locale.get())
        },
        move |&(ref ids, _, _, _, locale)| {
            if ids.is_empty() {
                return widget(Stack::row(0.0).padding_step(
                    crate::ui::kit::inset::step::CARD,
                    crate::ui::kit::inset::step::COMPACT_ROW_Y,
                ))
                .children(widget(
                    Text::new(I18N.t_in(locale, "windows-custom-empty"))
                        .style(Type::Small.style())
                        .color(SemanticColorRole::Muted),
                ))
                .into_any();
            }
            let mut cards: Vec<AnyView> = Vec::with_capacity(ids.len() * 2);
            for (idx, cid) in ids.iter().enumerate() {
                if idx > 0 {
                    cards.push(crate::ui::kit::divider());
                }
                cards.push(custom_overlay_group(ui, cid.clone(), locale));
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    ));

    anchor(
        "windows-custom-section",
        section(
            ui,
            "windows-custom-section",
            vec![
                row(
                    ui,
                    "windows-custom-add-row",
                    Some("windows-custom-add-hint"),
                    add_btn,
                ),
                list_row,
                row(
                    ui,
                    "windows-custom-stats-row",
                    Some("windows-custom-stats-hint"),
                    reset_btn,
                ),
            ],
        ),
    )
}
