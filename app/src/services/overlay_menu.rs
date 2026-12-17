//! Native menus stay on the window thread, outside broadcast GPU scenes.
use crate::i18n::Locale;
use nana_ui::{RuntimeProgramContext, WindowHandle};
use nanatype_core::Cmd;
use nanatype_settings::{InputMode, Lock, Settings};
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, ContextMenu, MenuItem, PredefinedMenuItem, Submenu};

use crate::{
    msg::{Msg, NoticeSource, WindowMsg},
    services::tray::{MenuAction, clear_overlay_actions, register_menu_action},
    ui::{I18N, SkinRow, Ui},
    windows::{AppWindow, OverlayId},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Skin(String),
    AdjustSkin,
    VerticalText,
    OnTop,
    Lock,
    Reset,
    Close,
    Continue,
    Skip,
    ClearDisplay,
    Avatar,
    Name,
    Time,
    ClearHistory,
    ClearDanmaku,
}

impl Action {
    #[cfg(test)]
    const FIXED: [Self; 14] = [
        Self::AdjustSkin,
        Self::VerticalText,
        Self::OnTop,
        Self::Lock,
        Self::Reset,
        Self::Close,
        Self::Continue,
        Self::Skip,
        Self::ClearDisplay,
        Self::Avatar,
        Self::Name,
        Self::Time,
        Self::ClearHistory,
        Self::ClearDanmaku,
    ];

    pub(crate) fn message(self, target: OverlayId, settings: &Settings) -> Msg {
        use crate::msg::SettingsMsg;
        match self {
            Self::Skin(skin_id) => Msg::Settings(SettingsMsg::SetOverlaySkin { target, skin_id }),
            Self::AdjustSkin => Msg::Window(WindowMsg::SettingsTarget {
                route: match &target {
                    OverlayId::Lyrics => crate::ui::settings::SettingsRoute::StreamExtend(
                        crate::ui::settings::StreamExtendTab::Lyrics,
                    ),
                    OverlayId::Custom(_) => crate::ui::settings::SettingsRoute::LookPlayback(
                        crate::ui::settings::LookPlaybackTab::Windows,
                    ),
                    _ => crate::ui::settings::SettingsRoute::LookPlayback(
                        crate::ui::settings::LookPlaybackTab::Skins,
                    ),
                },
                advanced: false,
            }),
            Self::VerticalText => {
                let cur = target
                    .window_config(settings)
                    .is_some_and(|w| w.vertical_text);
                Msg::Settings(SettingsMsg::SetOverlayVerticalText {
                    target,
                    vertical: !cur,
                })
            }
            Self::OnTop => {
                let cur = target
                    .window_config(settings)
                    .is_some_and(|w| w.always_on_top);
                Msg::Settings(SettingsMsg::SetOverlayOnTop {
                    target,
                    on_top: !cur,
                })
            }
            Self::Lock => Msg::Settings(SettingsMsg::SetOverlayLock {
                target,
                lock: Lock::Locked,
            }),
            Self::Reset => Msg::Window(WindowMsg::Reset(AppWindow::Overlay(target))),
            Self::Close => Msg::Settings(SettingsMsg::SetOverlayVisible {
                target,
                visible: false,
            }),
            Self::Continue => Msg::Core(Cmd::Continue),
            Self::Skip => Msg::Core(Cmd::Skip),
            Self::ClearDisplay => Msg::Core(Cmd::ClearDisplay),
            Self::Avatar => {
                Msg::Settings(SettingsMsg::SetHistoryAvatar(!settings.history.show_avatar))
            }
            Self::Name => Msg::Settings(SettingsMsg::SetHistoryName(!settings.history.show_name)),
            Self::Time => Msg::Settings(SettingsMsg::SetHistoryTime(!settings.history.show_time)),
            Self::ClearHistory => Msg::Core(Cmd::ClearHistory),
            Self::ClearDanmaku => Msg::Core(Cmd::ClearDanmaku),
        }
    }
}

/// Owned state crosses to the native thread. App rechecks these availability
/// rules before executing a selection from a menu that may have become stale.
pub(crate) struct Snapshot {
    target: OverlayId,
    settings: Arc<Settings>,
    skins: Arc<Vec<SkinRow>>,
    external_templates: Arc<std::collections::BTreeMap<String, nanatype_template::TemplateSpec>>,
    locale: Locale,
    history_empty: bool,
    danmaku_empty: bool,
}

impl Snapshot {
    pub(crate) fn new(target: OverlayId, ui: Ui) -> Option<Self> {
        let settings = ui.chrome.settings.get_untracked();
        let overlay = target.window_config(&settings)?;
        if !overlay.visible || overlay.lock == Lock::Locked {
            return None;
        }
        Some(Self {
            target,
            settings,
            skins: ui.media.skins.get_untracked(),
            external_templates: ui.scene.external_templates.get_untracked(),
            locale: ui.chrome.locale.get_untracked(),
            history_empty: ui.history.rows_raw.get_untracked().is_empty(),
            danmaku_empty: ui.danmaku.rows_raw.get_untracked().is_empty(),
        })
    }

    pub(crate) fn enabled(&self, action: &Action) -> bool {
        match action {
            Action::Skin(id) => self.skins.iter().any(|skin| {
                skin.id == *id
                    && skin.error.is_none()
                    && skin.skin.as_deref().is_none_or(|sk| {
                        self.target
                            .template(&self.settings, sk, Some(&*self.external_templates))
                            .is_some_and(|resolved| {
                                crate::ui::scene::check_skin_template(sk, resolved.spec).compatible
                            })
                    })
            }),
            Action::Continue | Action::Skip => {
                self.target == OverlayId::Display
                    && self.settings.general.input_mode != InputMode::Mirror
            }
            Action::ClearDisplay => self.target == OverlayId::Display,
            Action::VerticalText => matches!(
                self.target,
                OverlayId::Display | OverlayId::Lyrics | OverlayId::Custom(_)
            ),
            Action::Avatar | Action::Name | Action::Time => {
                matches!(self.target, OverlayId::History | OverlayId::Danmaku)
            }
            Action::ClearHistory => self.target == OverlayId::History && !self.history_empty,
            Action::ClearDanmaku => self.target == OverlayId::Danmaku && !self.danmaku_empty,
            _ => true,
        }
    }

    fn text(&self, key: &str) -> String {
        I18N.t_in(self.locale, key)
    }

    fn active_skin_id(&self) -> &str {
        self.target
            .window_config(&self.settings)
            .and_then(|o| o.skin.as_deref())
            .filter(|id| !self.settings.disabled_packages.iter().any(|p| p == *id))
            .unwrap_or(&self.settings.skin.id)
    }

    fn item(
        &self,
        menu: &Submenu,
        action: Action,
        key: &str,
        checked: Option<bool>,
    ) -> Result<(), tray_icon::menu::Error> {
        let enabled = self.enabled(&action);
        let label = self.text(key);
        let overlay_action = MenuAction::Overlay {
            id: self.target.clone(),
            action,
        };
        match checked {
            Some(checked) => {
                let item = CheckMenuItem::new(label, enabled, checked, None);
                register_menu_action(item.id(), overlay_action);
                menu.append(&item)
            }
            None => {
                let item = MenuItem::new(label, enabled, None);
                register_menu_action(item.id(), overlay_action);
                menu.append(&item)
            }
        }
    }

    fn native(&self) -> Result<Submenu, tray_icon::menu::Error> {
        clear_overlay_actions();
        // A Submenu is a context menu on both Windows and macOS.
        let menu = Submenu::new("", true);
        if self.target == OverlayId::Display {
            for (action, key) in [
                (Action::Continue, "overlay-menu-continue"),
                (Action::Skip, "overlay-menu-skip"),
                (Action::ClearDisplay, "overlay-menu-clear-display"),
            ] {
                self.item(&menu, action, key, None)?;
            }
            menu.append(&PredefinedMenuItem::separator())?;
        } else if matches!(self.target, OverlayId::History | OverlayId::Danmaku) {
            let h = &self.settings.history;
            for (action, key, checked) in [
                (Action::Avatar, "history-avatar", h.show_avatar),
                (Action::Name, "history-name", h.show_name),
                (Action::Time, "history-time", h.show_time),
            ] {
                self.item(&menu, action, key, Some(checked))?;
            }
            let (clear_key, clear_action) = if self.target == OverlayId::Danmaku {
                ("danmaku-clear", Action::ClearDanmaku)
            } else {
                ("history-clear", Action::ClearHistory)
            };
            let clear = Submenu::new(self.text(clear_key), self.enabled(&clear_action));
            self.item(&clear, clear_action, "overlay-menu-confirm-clear", None)?;
            menu.append(&clear)?;
            menu.append(&PredefinedMenuItem::separator())?;
        }
        let skins = Submenu::new(self.text("overlay-menu-skin"), !self.skins.is_empty());
        let current_skin = self.active_skin_id();
        for skin in self.skins.iter() {
            let action = Action::Skin(skin.id.clone());
            let item = CheckMenuItem::new(
                skin.name.replace('&', "&&"),
                self.enabled(&action),
                skin.id == current_skin,
                None,
            );
            register_menu_action(
                item.id(),
                MenuAction::Overlay {
                    id: self.target.clone(),
                    action,
                },
            );
            skins.append(&item)?;
        }
        menu.append(&skins)?;
        self.item(&menu, Action::AdjustSkin, "overlay-menu-adjust-skin", None)?;
        if let Some(o) = self
            .target
            .window_config(&self.settings)
            .filter(|_| self.enabled(&Action::VerticalText))
        {
            self.item(
                &menu,
                Action::VerticalText,
                "windows-vertical-text",
                Some(o.vertical_text),
            )?;
        }
        menu.append(&PredefinedMenuItem::separator())?;
        self.item(
            &menu,
            Action::OnTop,
            "windows-on-top",
            Some(
                self.target
                    .window_config(&self.settings)
                    .expect("broadcast overlay")
                    .always_on_top,
            ),
        )?;
        self.item(&menu, Action::Lock, "overlay-menu-lock", None)?;
        self.item(&menu, Action::Reset, "overlay-menu-reset", None)?;
        menu.append(&PredefinedMenuItem::separator())?;
        self.item(&menu, Action::Close, "overlay-menu-close", None)?;
        Ok(menu)
    }
}

pub(crate) fn show(
    snapshot: Snapshot,
    handle: &WindowHandle,
    position: (f32, f32),
    post: RuntimeProgramContext<Msg>,
) {
    // The callback owns the menu for exactly the duration of native tracking.
    // Do not wait here: callbacks execute on the window's owning thread.
    drop(handle.with_native_handle(move |handle| {
        let menu = match snapshot.native() {
            Ok(menu) => menu,
            Err(error) => {
                post.dispatch(Msg::Notice {
                    text: error.to_string(),
                    error: true,
                    source: NoticeSource::OverlayMenu,
                });
                return;
            }
        };
        #[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_variables))]
        let at = |x: f32, y: f64| {
            Some(tray_icon::menu::dpi::LogicalPosition::new(f64::from(x), y).into())
        };
        match handle.as_raw() {
            #[cfg(windows)]
            raw_window_handle::RawWindowHandle::Win32(window) => {
                // SAFETY: the service borrows a live HWND on its owning thread.
                unsafe {
                    menu.show_context_menu_for_hwnd(
                        window.hwnd.get(),
                        at(position.0, f64::from(position.1)),
                    );
                }
            }
            #[cfg(target_os = "macos")]
            raw_window_handle::RawWindowHandle::AppKit(window) => {
                // SAFETY: the service borrows a live content NSView on the main thread.
                let view = unsafe { window.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
                // muda measures Y from the bottom as for an unflipped view, but
                // winit's content view is flipped: undo that flip or the menu
                // opens mirrored about the window's middle.
                let y = if view.isFlipped() {
                    view.frame().size.height - f64::from(position.1)
                } else {
                    f64::from(position.1)
                };
                // SAFETY: as above.
                unsafe {
                    menu.show_context_menu_for_nsview(window.ns_view.as_ptr(), at(position.0, y));
                }
            }
            _ => {}
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::AppWindow;

    const BUILTINS: [OverlayId; 4] = OverlayId::BUILTINS;

    fn fixture() -> Ui {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load(nanatype_skin::DEFAULT_SKIN).unwrap().skin;
        let mut settings = Settings::default();
        for id in &BUILTINS {
            id.window_config_mut(&mut settings).unwrap().visible = true;
        }
        settings
            .overlays
            .custom
            .push(nanatype_settings::SceneOverlayConfig {
                id: "scene-1".into(),
                overlay: nanatype_settings::OverlayWindowConfig {
                    visible: true,
                    ..Default::default()
                },
                ..Default::default()
            });
        let mut core = crate::core_bridge::core_from_settings(&settings, &skin);
        core.handle(Cmd::SendMarkup("History".into()), 0);
        let ui = Ui::new(Arc::new(settings), skin, Locale::ZhCn);
        ui.history
            .rows_raw
            .set(Arc::new(core.history().iter().cloned().collect()));
        let mut skins = crate::ui::skin_rows(&registry, Locale::ZhCn);
        let mut failed = skins[0].clone();
        failed.id = "broken:skin".into();
        failed.name = "Broken & skin".into();
        failed.error = Some("Invalid skin".into());
        skins.push(failed);
        ui.media.skins.set(Arc::new(skins));
        ui
    }

    #[test]
    fn availability_rechecks_window_mode_connection_history_and_skins() {
        let ui = fixture();
        let enabled =
            |id: OverlayId, action| Snapshot::new(id, ui).is_some_and(|s| s.enabled(&action));
        for win in AppWindow::FIXED {
            let is_overlay = win.is_overlay();
            let close_ok = win
                .overlay()
                .is_some_and(|id| enabled(id.clone(), Action::Close));
            assert_eq!(close_ok, is_overlay);
        }
        for id in BUILTINS {
            assert!(enabled(id.clone(), Action::Close));
            assert_eq!(
                enabled(id.clone(), Action::Continue),
                id == OverlayId::Display
            );
            assert_eq!(
                enabled(id.clone(), Action::Avatar),
                matches!(id, OverlayId::History | OverlayId::Danmaku)
            );
            assert_eq!(
                enabled(id.clone(), Action::ClearHistory),
                id == OverlayId::History
            );
            assert!(!enabled(id, Action::ClearDanmaku));
        }
        let custom = OverlayId::Custom("scene-1".into());
        assert!(enabled(custom.clone(), Action::Close));
        assert!(enabled(custom.clone(), Action::VerticalText));
        assert!(!enabled(custom, Action::ClearDisplay));

        assert!(!enabled(
            OverlayId::Display,
            Action::Skin("broken:skin".into())
        ));
        assert!(!enabled(OverlayId::Display, Action::Skin("removed".into())));
        ui.chrome
            .settings
            .update(|s| Arc::make_mut(s).general.input_mode = InputMode::Mirror);
        assert!(!enabled(OverlayId::Display, Action::Continue));
        assert!(!enabled(OverlayId::Display, Action::Skip));
        assert!(enabled(OverlayId::Display, Action::ClearDisplay));
        let danmaku_row = ui.history.rows_raw.get_untracked()[0].clone();
        ui.danmaku.rows_raw.set(Arc::new(vec![danmaku_row]));
        assert!(enabled(OverlayId::History, Action::ClearHistory));
        assert!(enabled(OverlayId::History, Action::Avatar));
        assert!(enabled(OverlayId::Danmaku, Action::ClearDanmaku));
        ui.danmaku.rows_raw.set(Arc::new(Vec::new()));
        assert!(!enabled(OverlayId::Danmaku, Action::ClearDanmaku));
        ui.history.rows_raw.set(Arc::new(Vec::new()));
        assert!(!enabled(OverlayId::History, Action::ClearHistory));
        for id in BUILTINS {
            ui.chrome
                .settings
                .update(|s| id.window_config_mut(Arc::make_mut(s)).unwrap().lock = Lock::Locked);
            assert!(!enabled(id.clone(), Action::Close));
            ui.chrome.settings.update(|s| {
                let o = id.window_config_mut(Arc::make_mut(s)).unwrap();
                o.lock = Lock::Interactive;
                o.visible = false;
            });
            assert!(!enabled(id, Action::Close));
        }
    }

    #[test]
    fn routing_preserves_window_targets_and_namespaced_skin_ids() {
        for id in BUILTINS {
            for action in Action::FIXED
                .into_iter()
                .chain([Action::Skin("custom:skin".into())])
            {
                let menu_action = MenuAction::Overlay {
                    id: id.clone(),
                    action: action.clone(),
                };
                assert!(
                    matches!(menu_action.into_msg(), Msg::Window(WindowMsg::OverlayAction(target, decoded)) if target == id && decoded == action)
                );
            }
            let settings = Settings::default();
            let cur_on_top = id.window_config(&settings).is_some_and(|w| w.always_on_top);
            assert!(matches!(
                Action::OnTop.message(id.clone(), &settings),
                Msg::Settings(crate::msg::SettingsMsg::SetOverlayOnTop { ref target, on_top }) if *target == id && on_top == !cur_on_top
            ));
            assert!(matches!(
                Action::Lock.message(id.clone(), &settings),
                Msg::Settings(crate::msg::SettingsMsg::SetOverlayLock { ref target, lock: Lock::Locked }) if *target == id
            ));
            assert!(matches!(
                Action::Close.message(id.clone(), &settings),
                Msg::Settings(crate::msg::SettingsMsg::SetOverlayVisible { ref target, visible: false }) if *target == id
            ));
            assert!(matches!(
                Action::VerticalText.message(id.clone(), &settings),
                Msg::Settings(crate::msg::SettingsMsg::SetOverlayVerticalText { ref target, vertical: true }) if *target == id
            ));
        }
    }

    #[cfg(windows)]
    #[test]
    fn native_menus_localize_checkmarks_skins_and_clear_confirmation() {
        use crate::services::tray::{MENU_ACTIONS_TEST_LOCK, registered_action};
        use tray_icon::menu::MenuItemKind;
        let _guard = MENU_ACTIONS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ui = fixture();
        for locale in Locale::ALL {
            ui.chrome.locale.set(locale);
            for id in BUILTINS {
                let menu = Snapshot::new(id.clone(), ui).unwrap().native().unwrap();
                let items = menu.items();
                assert!(items.iter().any(|i| matches!(i, MenuItemKind::MenuItem(i) if i.text() == ui.now_t("overlay-menu-close"))));
                assert!(items.iter().any(|i| matches!(i, MenuItemKind::Check(i) if registered_action(i.id()) == Some(MenuAction::Overlay { id: id.clone(), action: Action::OnTop }) && i.is_checked())));
                let leaves: Vec<_> = items
                    .iter()
                    .filter_map(|i| i.as_submenu())
                    .flat_map(|s| s.items())
                    .collect();
                let active_skin = ui.chrome.settings.get_untracked().skin.id.clone();
                assert!(leaves.iter().any(|i| matches!(i, MenuItemKind::Check(i) if registered_action(i.id()) == Some(MenuAction::Overlay { id: id.clone(), action: Action::Skin(active_skin.clone()) }) && i.is_checked())));
                assert!(leaves.iter().any(|i| matches!(i, MenuItemKind::Check(i) if registered_action(i.id()) == Some(MenuAction::Overlay { id: id.clone(), action: Action::Skin("broken:skin".into()) }) && !i.is_enabled() && i.text() == "Broken && skin")));
                assert_eq!(
                    leaves.iter().any(|i| matches!(i, MenuItemKind::MenuItem(i) if matches!(registered_action(i.id()), Some(MenuAction::Overlay { id: ref target, action: Action::ClearHistory | Action::ClearDanmaku }) if *target == id) && i.text() == ui.now_t("overlay-menu-confirm-clear"))),
                    matches!(id, OverlayId::History | OverlayId::Danmaku)
                );
                assert!(!items.iter().any(|i| matches!(i, MenuItemKind::MenuItem(i) if registered_action(i.id()) == Some(MenuAction::Overlay { id: id.clone(), action: Action::ClearHistory }))));
                assert_eq!(
                    items.iter().any(|i| matches!(i, MenuItemKind::Check(i) if registered_action(i.id()) == Some(MenuAction::Overlay { id: id.clone(), action: Action::VerticalText }) && !i.is_checked())),
                    matches!(id, OverlayId::Display | OverlayId::Lyrics)
                );
            }
        }
    }

    #[test]
    fn lyrics_skin_menu_tracks_lyrics_override_and_targets_lyrics_overlay() {
        let ui = fixture();
        ui.chrome.settings.update(|s| {
            Arc::make_mut(s).overlays.lyrics.skin = Some("nanatype.night".into());
        });
        let snap = Snapshot::new(OverlayId::Lyrics, ui).unwrap();
        assert_eq!(snap.active_skin_id(), "nanatype.night");
        let settings = ui.chrome.settings.get_untracked();
        assert!(matches!(
            Action::Skin("nanatype.night".into()).message(OverlayId::Lyrics, &settings),
            Msg::Settings(crate::msg::SettingsMsg::SetOverlaySkin {
                target: OverlayId::Lyrics,
                skin_id,
            }) if skin_id == "nanatype.night"
        ));
        #[cfg(windows)]
        {
            use crate::services::tray::{MENU_ACTIONS_TEST_LOCK, registered_action};
            use tray_icon::menu::MenuItemKind;
            let _guard = MENU_ACTIONS_TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let menu = snap.native().unwrap();
            let leaves: Vec<_> = menu
                .items()
                .iter()
                .filter_map(|i| i.as_submenu())
                .flat_map(|s| s.items())
                .collect();
            assert!(leaves.iter().any(|i| matches!(
                i,
                MenuItemKind::Check(item)
                    if registered_action(item.id())
                        == Some(MenuAction::Overlay {
                            id: OverlayId::Lyrics,
                            action: Action::Skin("nanatype.night".into()),
                        })
                        && item.is_checked()
            )));
            assert!(leaves.iter().any(|i| matches!(
                i,
                MenuItemKind::Check(item)
                    if registered_action(item.id())
                        == Some(MenuAction::Overlay {
                            id: OverlayId::Lyrics,
                            action: Action::Skin(nanatype_skin::DEFAULT_SKIN.into()),
                        })
                        && !item.is_checked()
            )));
        }
    }
}
