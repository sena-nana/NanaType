use super::App;
use super::shell::AppDirty;
use crate::msg::{SettingsMsg, WindowMsg};
use crate::windows::{AppWindow, OverlayId};
use nana_ui_platform::host::WindowCommand;
use nanatype_settings::{InputPresence, Settings};

impl App {
    /// Window visibility, settings navigation and displays.
    pub(super) fn window_msg(&mut self, msg: WindowMsg) {
        match msg {
            WindowMsg::OverlayAction(id, action) => {
                // Native menus are snapshots. Recheck before applying an action
                // if the window, connection or settings changed while tracking.
                if crate::services::overlay_menu::Snapshot::new(id.clone(), self.ui)
                    .is_some_and(|menu| menu.enabled(&action))
                {
                    self.update(action.message(id, &self.settings));
                }
            }
            WindowMsg::Toggle(win) => match win {
                AppWindow::Input => {
                    if !self.input_visible() {
                        self.shell.windows.dismiss_tray_hint();
                        self.show_input_window();
                    } else if self.settings.general.input_presence == InputPresence::Resident {
                        self.minimize_input_to_tray();
                    } else {
                        self.set_input_visibility(false);
                    }
                }
                AppWindow::Script => {
                    self.shell.windows.toggle_script();
                    self.mark_dirty(AppDirty::WINDOWS);
                }
                AppWindow::Settings => self.open_settings(),
                AppWindow::Quick | AppWindow::TrayHint => {}
                AppWindow::Overlay(OverlayId::Danmaku) => {
                    if !self.settings.history.chat.separate {
                        self.settings_msg(SettingsMsg::SetDanmakuSeparateAndVisible(true));
                    } else {
                        let visible = !self.settings.overlays.danmaku.visible;
                        self.settings_msg(SettingsMsg::SetOverlayVisible {
                            target: OverlayId::Danmaku,
                            visible,
                        });
                    }
                }
                AppWindow::Overlay(target) => {
                    let cur = target
                        .window_config(&self.settings)
                        .is_some_and(|w| w.visible);
                    self.settings_msg(SettingsMsg::SetOverlayVisible {
                        target,
                        visible: !cur,
                    });
                }
            },
            WindowMsg::Show(win) => match win {
                AppWindow::Input => {
                    self.shell.windows.dismiss_tray_hint();
                    self.show_input_window();
                }
                AppWindow::Script => {
                    self.shell.windows.open_script();
                    self.mark_dirty(AppDirty::WINDOWS);
                }
                AppWindow::Settings => self.open_settings(),
                AppWindow::Quick | AppWindow::TrayHint => {}
                AppWindow::Overlay(target) => {
                    self.settings_msg(SettingsMsg::SetOverlayVisible {
                        target,
                        visible: true,
                    });
                }
            },
            WindowMsg::HideInput => {
                if self.settings.general.input_presence == InputPresence::Resident {
                    self.minimize_input_to_tray();
                } else {
                    self.set_input_visibility(false);
                }
            }
            WindowMsg::Reset(win) => {
                self.shell.windows.forget(&win);
                self.mark_dirty(AppDirty::WINDOWS);
                if let Some(target) = win.overlay().cloned() {
                    self.settings_msg(SettingsMsg::SetOverlaySize { target, size: None });
                }
            }
            WindowMsg::ResetFloating => {
                for overlay in OverlayId::all_in(&self.settings) {
                    self.shell.windows.forget(AppWindow::Overlay(overlay));
                }
                self.shell.windows.forget(AppWindow::Script);
                self.mark_dirty(AppDirty::WINDOWS);
                self.settings_msg(SettingsMsg::ClearFloatingOverlaySizes);
            }
            WindowMsg::OpenSettings => self.open_settings(),
            WindowMsg::SettingsPlatform(platform) => {
                self.ui.settings_ui.platform_tab.set_if_changed(platform);
                self.open_settings_target(
                    crate::ui::settings::SettingsRoute::DanmakuHistory(
                        crate::ui::settings::DanmakuHistoryTab::Platforms,
                    ),
                    false,
                );
            }
            WindowMsg::SettingsTarget { route, advanced } => {
                self.open_settings_target(route, advanced);
            }
            WindowMsg::SettingsSkin => {
                self.open_settings_target(
                    crate::ui::settings::SettingsRoute::LookPlayback(
                        crate::ui::settings::LookPlaybackTab::Components,
                    ),
                    false,
                );
                self.ui.settings_ui.skin_settings.set(true);
            }
            WindowMsg::SettingsComponent(id) => {
                self.open_settings_target(
                    crate::ui::settings::SettingsRoute::LookPlayback(
                        crate::ui::settings::LookPlaybackTab::Components,
                    ),
                    false,
                );
                self.ui.settings_ui.component.set(Some(id));
            }
            WindowMsg::SecondInstance => {
                self.shell.windows.dismiss_tray_hint();
                self.show_input_window();
            }
            WindowMsg::Displays(monitors) => {
                self.shell.windows.monitors = monitors;
                self.shell.windows.waiting_for_displays = false;
                self.mark_dirty(AppDirty::WINDOWS);
            }
            WindowMsg::DismissTrayHint(epoch) => {
                if epoch.is_none_or(|e| e == self.shell.tray_hint_epoch) {
                    self.shell.windows.dismiss_tray_hint();
                    self.mark_dirty(AppDirty::WINDOWS);
                }
            }
            WindowMsg::ConfirmClose { quit, remember } => {
                self.ui.input.close_prompt_open.set_if_changed(false);
                if remember {
                    let action = if quit {
                        nanatype_settings::CloseAction::Quit
                    } else {
                        nanatype_settings::CloseAction::MinimizeToTray
                    };
                    self.settings_msg(SettingsMsg::SetCloseAction(action));
                }
                if quit {
                    self.quit();
                } else {
                    self.minimize_input_to_tray();
                }
            }
            WindowMsg::CancelClose => {
                self.ui.input.close_prompt_open.set_if_changed(false);
            }
            WindowMsg::DismissNoOutputHint => {
                self.ui.input.no_output_hint.set_if_changed(false);
            }
            WindowMsg::SetInputPopup(_) | WindowMsg::SaveGeometry => {
                debug_assert!(
                    false,
                    "WindowMsg::SetInputPopup and WindowMsg::SaveGeometry are handled by Host"
                );
            }
            WindowMsg::SnapInput(epoch) => {
                if self.settings.general.input_edge_snap
                    && let Some(position) = self.shell.windows.try_snap_input(epoch)
                {
                    self.shell.commands.push(WindowCommand::Move {
                        id: AppWindow::INPUT_ID,
                        position,
                    });
                    self.mark_dirty(AppDirty::WINDOWS);
                }
            }
            WindowMsg::InputHwnd(hwnd) => self.shell.hotkeys.set_input_window(hwnd),
            WindowMsg::QuickHwnd(hwnd) => {
                self.shell.quick.set_hwnd(hwnd);
                self.sync_quick();
            }
            WindowMsg::Dock(folded_controls) => self.dock(folded_controls),
            WindowMsg::ToggleInputPopup(target) => {
                let next = if self.ui.input.popup.get_untracked() == target {
                    crate::ui::InputPopupPanel::None
                } else {
                    target
                };
                self.set_input_popup(next);
                if next != crate::ui::InputPopupPanel::None {
                    self.show_input_window();
                }
            }
            WindowMsg::RestartOnboarding => {
                self.set_input_popup(crate::ui::InputPopupPanel::None);
                self.ui.onboarding.step.set_if_changed(0);
                self.settings_msg(SettingsMsg::RestartOnboarding);
            }
        }
    }

    fn dock(&mut self, folded_controls: u8) {
        self.ui.input.dock.set_if_changed(folded_controls);
        self.edit_settings(Settings::sanitize_input, |s| {
            let changed = s.input.folded_controls != folded_controls;
            s.input.folded_controls = folded_controls;
            changed
        });
    }

    pub(crate) fn set_input_popup(&mut self, panel: crate::ui::InputPopupPanel) {
        self.ui.input.popup.set_if_changed(panel);
    }

    pub(crate) fn set_input_chat_open(&mut self, open: bool) {
        self.ui.input.chat_open.set_if_changed(open);
        self.edit_settings(Settings::sanitize_input, |s| {
            let changed = s.input.chat_open != open;
            s.input.chat_open = open;
            changed
        });
        if open {
            self.show_input_window();
        }
    }

    pub(crate) fn toggle_input_chat(&mut self) {
        let next = !self.ui.input.chat_open.get_untracked();
        self.set_input_chat_open(next);
    }

    pub(super) fn show_input_window(&mut self) {
        self.draft.focus_editor = true;
        self.set_input_visibility(true);
        self.shell
            .commands
            .push(WindowCommand::Focus(AppWindow::INPUT_ID));
        self.mark_dirty(AppDirty::WINDOWS);
    }

    pub(super) fn open_settings_target(
        &mut self,
        route: crate::ui::settings::SettingsRoute,
        advanced: bool,
    ) {
        self.ui.settings_ui.route.set(route);
        self.ui.settings_ui.advanced_open.set(advanced);
        self.ui.input.playbook_open.set_if_changed(false);
        self.ui.settings_ui.search.set(String::new());
        self.ui.settings_ui.skins_library.set_if_changed(false);
        // A reveal that asked for a component's page keeps it open.
        let component = self.ui.settings_ui.reveal.with_untracked(|r| {
            r.as_ref()
                .filter(|(a, _)| a.route == route)
                .and_then(|(a, _)| a.component)
                .map(crate::ui::settings::BuiltinComponent::overlay)
        });
        let skin = self.ui.settings_ui.reveal.with_untracked(|r| {
            r.as_ref()
                .filter(|(a, _)| a.route == route)
                .is_some_and(|(a, _)| a.skin)
        });
        self.ui.settings_ui.skin_settings.set_if_changed(skin);
        self.ui.settings_ui.component.set_if_changed(component);
        if route
            == crate::ui::settings::SettingsRoute::DanmakuHistory(
                crate::ui::settings::DanmakuHistoryTab::History,
            )
        {
            self.archive_page_shown();
        }
        self.open_settings();
    }

    pub(super) fn quick_bar_open(&self) -> bool {
        self.shell.quick.is_visible()
    }

    pub fn sync_input_edge_snap(&self) {
        if let Some(handle) = self.shell.windows.handle(&AppWindow::Input) {
            crate::shell::configure_edge_snap(handle, self.settings.general.input_edge_snap);
        }
    }

    pub fn on_input_moved(&mut self, geometry: nana_ui_platform::WindowGeometry) {
        #[cfg(not(windows))]
        {
            if self.settings.general.input_edge_snap
                && !geometry.maximized
                && let Some((x, y)) = geometry.logical_position
                && let Some(epoch) = self
                    .shell
                    .windows
                    .note_input_moved((f64::from(x), f64::from(y)))
            {
                self.session.scheduler.post_after(
                    std::time::Duration::from_millis(140),
                    crate::msg::Msg::Window(WindowMsg::SnapInput(epoch)),
                );
            }
        }
        #[cfg(windows)]
        let _ = geometry;
    }
}
