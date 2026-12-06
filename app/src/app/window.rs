use super::App;
use super::shell::QuickBarState;
use crate::msg::WindowMsg;
use crate::windows::WindowKind;
use nana_ui_platform::host::WindowCommand;
use nanatype_settings::InputPresence;

impl App {
    /// Window visibility, settings navigation and displays.
    pub(super) fn window_msg(&mut self, msg: WindowMsg) {
        match msg {
            WindowMsg::OverlayAction(kind, action) => {
                // Native menus are snapshots. Recheck before applying an action
                // if the window, connection or settings changed while tracking.
                if crate::services::overlay_menu::Snapshot::new(kind, self.ui)
                    .is_some_and(|menu| menu.enabled(&action))
                    && let Ok(app_msg) = action.message(kind).into_domain()
                {
                    self.update(app_msg);
                }
            }
            WindowMsg::Toggle(kind) => match kind {
                WindowKind::Input
                    if self.settings.general.input_presence == InputPresence::Summon =>
                {
                    self.shell.summoned = !self.shell.summoned;
                }
                WindowKind::InputPopup => {
                    let next = if crate::ui::effective_input_popup_untracked(self.ui).is_open() {
                        crate::ui::InputPopupPanel::None
                    } else {
                        self.ui.input_popup.get_untracked()
                    };
                    self.set_input_popup(next);
                }
                WindowKind::Script => self.shell.windows.toggle_script(),
                WindowKind::Settings => self.open_settings(),
                WindowKind::Danmaku if !self.settings.history.chat.separate => {}
                kind => self.edit(|s| {
                    if let Some(o) = kind.overlay_mut(s) {
                        o.visible = !o.visible;
                    }
                }),
            },
            WindowMsg::Show(kind) => match kind {
                WindowKind::Input => {
                    self.shell.windows.dismiss_tray_hint();
                    self.show_input_window();
                }
                WindowKind::InputPopup => self.show_input_window(),
                WindowKind::Script => self.shell.windows.open_script(),
                WindowKind::Settings => self.open_settings(),
                kind => self.edit(|s| {
                    if let Some(o) = kind.overlay_mut(s) {
                        o.visible = true;
                    }
                }),
            },
            WindowMsg::HideInput => self.set_input_visibility(false),
            WindowMsg::Reset(kind) => {
                self.shell.windows.forget(kind);
                self.edit(|s| kind.clear_saved_size(s));
            }
            WindowMsg::OpenSettings => self.open_settings(),
            WindowMsg::SettingsPlatform(platform) => {
                self.ui.platform_tab.set_if_changed(platform);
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
                self.open_settings();
            }
            WindowMsg::Displays(monitors) => {
                self.shell.windows.monitors = monitors;
            }
            WindowMsg::DismissTrayHint => {
                self.shell.windows.dismiss_tray_hint();
            }
            WindowMsg::ConfirmClose { quit, remember } => {
                self.ui.close_prompt_open.set_if_changed(false);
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
                self.ui.close_prompt_open.set_if_changed(false);
            }
            WindowMsg::DismissNoOutputHint => {
                self.ui.input_no_output_hint.set_if_changed(false);
            }
            WindowMsg::SetInputExtraHeight(extra) => {
                self.shell.windows.set_input_extra_height(extra);
            }
            WindowMsg::SetInputPopup(panel) => {
                self.set_input_popup(panel);
            }
            WindowMsg::ToggleInputChat => {
                self.toggle_input_chat();
            }
            WindowMsg::SetInputChat(open) => {
                self.set_input_chat_open(open);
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
        }
    }

    pub(crate) fn set_input_popup(&mut self, panel: crate::ui::InputPopupPanel) {
        self.ui.input_popup.set_if_changed(panel);
        self.shell
            .windows
            .set_input_popup(crate::ui::effective_input_popup_untracked(self.ui));
    }

    pub(crate) fn set_input_chat_open(&mut self, _open: bool) {
        // Danmaku feed is always visible in the IM Input window; surfacing it
        // ensures the window itself is shown and focused without altering height.
        self.ui.input_chat_open.set_if_changed(true);
        self.shell.windows.set_input_extra_height(0.0);
        if !self.input_visible() {
            self.show_input_window();
        }
    }

    pub(crate) fn toggle_input_chat(&mut self) {
        self.set_input_chat_open(true);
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
        self.ui.page.set(page);
        self.ui.settings_subtab.set(subtab);
        self.ui.settings_advanced_open.set(advanced);
        self.ui.playbook_open.set_if_changed(false);
        self.ui.settings_search.set(String::new());
        self.ui.skins_library.set_if_changed(false);
        if page == crate::ui::settings::Page::DanmakuHistory && subtab == 2 {
            self.archive_page_shown();
        }
        self.open_settings();
    }

    pub(super) fn quick_bar_open(&self) -> bool {
        matches!(self.shell.quick, QuickBarState::Visible { .. })
    }

    pub fn sync_input_edge_snap(&self) {
        if let Some(handle) = self.shell.windows.handle(WindowKind::Input) {
            crate::windows::configure_edge_snap(handle, self.settings.general.input_edge_snap);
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
