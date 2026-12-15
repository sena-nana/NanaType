use super::App;
use crate::msg::WindowMsg;
use crate::windows::WindowKind;
use nana_ui_platform::host::WindowCommand;
use nanatype_settings::InputPresence;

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
                    self.update(action.message(id));
                }
            }
            WindowMsg::Toggle(kind) => match kind {
                WindowKind::Input => {
                    if !self.input_visible() {
                        self.shell.windows.dismiss_tray_hint();
                        self.show_input_window();
                    } else if self.settings.general.input_presence == InputPresence::Resident {
                        self.minimize_input_to_tray();
                    } else {
                        self.set_input_visibility(false);
                    }
                }
                WindowKind::Script => self.shell.windows.toggle_script(),
                WindowKind::Settings => self.open_settings(),
                WindowKind::Danmaku => {
                    self.edit(|s| {
                        if !s.history.chat.separate {
                            s.history.chat.separate = true;
                            s.overlays.danmaku.visible = true;
                        } else {
                            s.overlays.danmaku.visible = !s.overlays.danmaku.visible;
                        }
                    });
                }
                kind => {
                    self.edit(|s| {
                        if let Some(o) = kind.overlay_mut(s) {
                            o.visible = !o.visible;
                        }
                    });
                }
            },
            WindowMsg::Show(kind) => match kind {
                WindowKind::Input => {
                    self.shell.windows.dismiss_tray_hint();
                    self.show_input_window();
                }
                WindowKind::Script => self.shell.windows.open_script(),
                WindowKind::Settings => self.open_settings(),
                kind => {
                    self.edit(|s| {
                        if let Some(o) = kind.overlay_mut(s) {
                            o.visible = true;
                        }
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
            WindowMsg::Reset(kind) => {
                self.shell.windows.forget(kind);
                self.edit(|s| kind.clear_saved_size(s));
            }
            WindowMsg::ResetOverlay(id) => {
                self.shell
                    .windows
                    .forget_window(&crate::windows::ManagedWindow::Overlay(id.clone()));
                self.edit(|s| id.clear_saved_size(s));
            }
            WindowMsg::ResetFloating => {
                for kind in [
                    WindowKind::Display,
                    WindowKind::History,
                    WindowKind::Danmaku,
                    WindowKind::Lyrics,
                    WindowKind::Script,
                ] {
                    self.shell.windows.forget(kind);
                    self.edit(|s| kind.clear_saved_size(s));
                }
            }
            WindowMsg::OpenSettings => self.open_settings(),
            WindowMsg::SettingsPlatform(platform) => {
                self.ui.settings_ui.platform_tab.set_if_changed(platform);
                self.open_settings_target(crate::ui::settings::Page::DanmakuHistory, 0, false);
            }
            WindowMsg::SettingsPage(page) => {
                self.open_settings_target(page, 0, false);
            }
            WindowMsg::SettingsTarget {
                page,
                subtab,
                advanced,
            } => {
                self.open_settings_target(page, subtab, advanced);
            }
            WindowMsg::SecondInstance => {
                self.shell.windows.dismiss_tray_hint();
                self.show_input_window();
            }
            WindowMsg::Displays(monitors) => {
                self.shell.windows.monitors = monitors;
                self.shell.windows.waiting_for_displays = false;
            }
            WindowMsg::DismissTrayHint(epoch) => {
                if epoch.is_none_or(|e| e == self.shell.tray_hint_epoch) {
                    self.shell.windows.dismiss_tray_hint();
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
                    self.edit(|s| s.general.close_action = action);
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
            WindowMsg::SetInputPopup(panel) => {
                self.set_input_popup(panel);
            }
            WindowMsg::SnapInput(epoch) => {
                if self.settings.general.input_edge_snap
                    && let Some(position) = self.shell.windows.try_snap_input(epoch)
                {
                    self.shell.commands.push(WindowCommand::Move {
                        id: WindowKind::Input.id(),
                        position,
                    });
                }
            }
            WindowMsg::SaveGeometry => {
                self.shell.geometry_save_scheduled = false;
                self.save_geometry();
            }
            WindowMsg::Dock(layout) => self.dock(layout),
            WindowMsg::DockTab(tab) => {
                use crate::ui::InputPopupPanel;
                use nanatype_settings::InputDockTab as Tab;
                match tab {
                    Tab::Stickers | Tab::Phrases | Tab::Controls => {
                        let target = match tab {
                            Tab::Stickers => InputPopupPanel::Stickers,
                            Tab::Phrases => InputPopupPanel::Phrases,
                            Tab::Controls => InputPopupPanel::Effects,
                            _ => unreachable!(),
                        };
                        let next = if self.ui.input.popup.get_untracked() == target {
                            InputPopupPanel::None
                        } else {
                            target
                        };
                        self.set_input_popup(next);
                        if next != InputPopupPanel::None {
                            self.show_input_window();
                        }
                    }
                    Tab::Chat => {
                        self.toggle_input_chat();
                        self.sync_tray();
                    }
                    Tab::Script => {
                        self.shell.windows.toggle_script();
                        self.sync_tray();
                    }
                    Tab::Unknown => {}
                }
            }
            WindowMsg::RestartOnboarding => {
                self.set_input_popup(crate::ui::InputPopupPanel::None);
                self.ui.onboarding.step.set_if_changed(0);
                self.ui.onboarding.completed.set_if_changed(0);
                self.edit(|s| {
                    s.general.onboarding_done = false;
                    s.general.onboarding_step = 0;
                    s.overlays.display.visible = true;
                });
            }
        }
    }

    fn dock(&mut self, layout: nanatype_settings::InputDockLayout) {
        if self.ui.input.dock.get_untracked() != layout {
            self.ui.input.dock.set(layout);
        }
        self.save_geometry();
        self.sync_tray();
    }

    pub(crate) fn set_input_popup(&mut self, panel: crate::ui::InputPopupPanel) {
        self.ui.input.popup.set_if_changed(panel);
        panel.mark_onboard_panel(self.ui);
    }

    pub(crate) fn set_input_chat_open(&mut self, open: bool) {
        self.ui.input.chat_open.set_if_changed(open);
        if self.shell.windows.geometry.input_chat_open != Some(open) {
            self.shell.windows.geometry.input_chat_open = Some(open);
            self.shell.windows.geometry_dirty = true;
            self.schedule_geometry_save();
        }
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
            .push(WindowCommand::Focus(WindowKind::Input.id()));
    }

    pub(super) fn open_settings_target(
        &mut self,
        page: crate::ui::settings::Page,
        subtab: usize,
        advanced: bool,
    ) {
        self.ui.settings_ui.page.set(page);
        self.ui.settings_ui.subtab.set(subtab);
        self.ui.settings_ui.advanced_open.set(advanced);
        self.ui.input.playbook_open.set_if_changed(false);
        self.ui.settings_ui.search.set(String::new());
        self.ui.settings_ui.skins_library.set_if_changed(false);
        if page == crate::ui::settings::Page::DanmakuHistory && subtab == 2 {
            self.archive_page_shown();
        }
        self.open_settings();
    }

    pub(super) fn quick_bar_open(&self) -> bool {
        self.shell.quick.is_visible()
    }

    pub fn sync_input_edge_snap(&self) {
        if let Some(handle) = self.shell.windows.handle(WindowKind::Input) {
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
