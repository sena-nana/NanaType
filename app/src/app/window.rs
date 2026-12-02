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
            WindowMsg::CheckInputPopupFocus(seq) => {
                if seq == self.shell.windows.popup_focus_seq
                    && !self.shell.windows.input_focused
                    && !self.shell.windows.popup_focused
                    && self.ui.input_popup.get_untracked().is_open()
                {
                    self.set_input_popup(crate::ui::InputPopupPanel::None);
                }
            }
            WindowMsg::ToggleInputChat => {
                self.toggle_input_chat();
            }
            WindowMsg::SetInputChat(open) => {
                self.set_input_chat_open(open);
            }
        }
    }

    pub(crate) fn set_input_popup(&mut self, panel: crate::ui::InputPopupPanel) {
        self.ui.input_popup.set_if_changed(panel);
        self.shell
            .windows
            .set_input_popup(crate::ui::effective_input_popup_untracked(self.ui));
    }

    pub(crate) fn set_input_chat_open(&mut self, open: bool) {
        self.ui.input_chat_open.set_if_changed(open);
        self.shell.windows.set_input_extra_height(if open {
            crate::windows::CHAT_PANE_H
        } else {
            0.0
        });
        if open && !self.input_visible() {
            self.show_input_window();
        }
    }

    pub(crate) fn toggle_input_chat(&mut self) {
        let next = !self.ui.input_chat_open.get_untracked();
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
}
