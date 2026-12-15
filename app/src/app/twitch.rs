use crate::ui::EditShared;
use crate::{
    app::App,
    chat::Platform,
    msg::{ChatMsg, Msg, TwitchMsg},
};
use nanatype_core::Event as CoreEvent;
use nanatype_model::{Document, outgoing};
use nanatype_twitch::{
    AccountState, ConnectionState, Delivery, DeliveryState, Event, SessionEvent,
};
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub account: AccountState,
    pub connection: ConnectionState,
    pub avatar: Option<String>,
    pub sending: bool,
    pub confirm: bool,
    pub deliveries: Vec<Delivery>,
}
impl State {
    pub fn can_send(&self) -> bool {
        matches!(self.account, AccountState::Ready(_))
            && matches!(self.connection, ConnectionState::Connected(_))
    }
    pub fn pending(&self) -> usize {
        self.deliveries
            .iter()
            .filter(|d| d.state.in_flight())
            .count()
    }
    fn confirm_sending(&mut self, draft: &Document, accept: bool) -> Result<bool, ()> {
        if !self.confirm {
            return Ok(self.sending);
        }
        self.confirm = false;
        self.sending = false;
        if accept && self.can_send() {
            if !draft.is_blank() && outgoing::plain_text(draft).is_err() {
                return Err(());
            }
            self.sending = true;
        }
        Ok(self.sending)
    }
}

/// Only Twitch's own activation page may be opened from the device flow.
fn activation_page(uri: &str) -> bool {
    url::Url::parse(uri).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str() == Some("www.twitch.tv") && u.path() == "/activate"
    })
}

impl App {
    /// Twitch sign-in, chat and sending.
    pub(super) fn twitch_msg(&mut self, msg: TwitchMsg) {
        match msg {
            TwitchMsg::Event(event) => self.twitch_event(event),
            TwitchMsg::Login => self.twitch_login(),
            TwitchMsg::CancelLogin => {
                self.integrations.twitch.cancel_login();
                self.twitch_disable_send();
            }
            TwitchMsg::OpenActivation => {
                if let AccountState::Pending { uri, .. } =
                    &self.ui.chat.twitch.get_untracked().account
                    && activation_page(uri)
                {
                    crate::shell::open_url(uri);
                }
            }
            TwitchMsg::Refresh => {
                self.integrations.twitch.refresh();
                self.twitch_disable_send();
            }
            TwitchMsg::Logout => {
                self.integrations.twitch.logout();
                self.twitch_disable_send();
                self.ui.chat.twitch.edit(|s| s.avatar = None);
            }
            TwitchMsg::SendToggle => self.twitch_toggle(),
            TwitchMsg::SendConfirm(accept) => self.twitch_confirm(accept),
            TwitchMsg::Retry(line) => self.integrations.twitch.retry(line),
            TwitchMsg::SkipFailed(line) => self.integrations.twitch.skip_failed(line),
        }
    }

    fn twitch_disable_send(&mut self) {
        self.integrations.twitch.set_sending(false);
        self.ui.chat.twitch.edit(|s| {
            s.sending = false;
            s.confirm = false;
            for d in &mut s.deliveries {
                d.blocked = false;
                if d.state.in_flight() {
                    d.state = DeliveryState::Cancelled;
                }
            }
        });
        self.sync_draft_policy();
    }
    fn twitch_login(&mut self) {
        self.twitch_disable_send();
        self.ui
            .settings_ui
            .platform_tab
            .set_if_changed(crate::ui::sources::PlatformTab::Twitch);
        self.open_settings_target(crate::ui::settings::Page::DanmakuHistory, 0, false);
        self.integrations.twitch.login();
    }
    fn twitch_toggle(&mut self) {
        let state = self.ui.chat.twitch.get_untracked();
        if state.sending {
            self.twitch_disable_send();
            return;
        }
        if state.can_send() {
            self.ui.chat.twitch.edit(|s| s.confirm = true);
        }
        self.ui
            .settings_ui
            .platform_tab
            .set_if_changed(crate::ui::sources::PlatformTab::Twitch);
        self.open_settings_target(crate::ui::settings::Page::DanmakuHistory, 0, false);
    }
    fn twitch_confirm(&mut self, accept: bool) {
        let state = self.ui.chat.twitch.get_untracked();
        if !state.confirm {
            return;
        }
        let mut state = (*state).clone();
        let result = state.confirm_sending(self.session.core.draft(), accept);
        self.integrations.twitch.set_sending(state.sending);
        self.ui.chat.twitch.set(Arc::new(state));
        self.sync_draft_policy();
        if result.is_err() {
            self.notice(self.ui.now_t("chat-images-unavailable"), true);
        }
    }
    pub(super) fn twitch_submitted(&mut self, event: &CoreEvent) {
        if !self.ui.chat.twitch.get_untracked().sending {
            return;
        }
        if let CoreEvent::LineSubmitted(line) = event {
            match outgoing::plain_text(&line.doc) {
                Ok(text) => {
                    if !self.integrations.twitch.send(line.id, text) {
                        self.notice(self.ui.now_t("chat-queue-full"), true);
                    }
                }
                Err(_) => self.notice(self.ui.now_t("chat-images-unavailable"), true),
            }
        }
    }
    pub(super) fn twitch_configure(&mut self) {
        let settings = &self.settings.integrations.twitch;
        let epoch = self.integrations.twitch.epoch();
        self.integrations.twitch.set(nanatype_twitch::Config {
            enabled: settings.enabled,
            channel: settings.channel.clone(),
        });
        if self.integrations.twitch.epoch() != epoch {
            self.twitch_disable_send();
        }
        self.twitch_emotes_sync();
    }

    /// Fetch the third-party emotes of the channel being read, or drop them
    /// when it is left or they are turned off.
    fn twitch_emotes_sync(&self) {
        let wanted = self.settings.integrations.twitch.third_party_emotes;
        let room = self.ui.chat.twitch.with_untracked(|s| match &s.connection {
            ConnectionState::Connected(room) if wanted && !room.id.is_empty() => {
                Some(room.id.clone())
            }
            _ => None,
        });
        self.integrations.chat_assets.twitch_emotes(room.as_deref());
    }
    fn twitch_event(&mut self, session: SessionEvent) {
        // Receipts are kept even from an old epoch: the lines were sent.
        if let Event::Delivery(delivery) = &session.event {
            self.live_sent(&delivery.receipts);
        }
        if session.epoch != self.integrations.twitch.epoch() {
            return;
        }
        match session.event {
            Event::Account(account) => {
                {
                    use crate::diag::Account;
                    let (state, error) = match &account {
                        AccountState::Restoring => (Account::Restoring, None),
                        AccountState::SignedOut => (Account::SignedOut, None),
                        AccountState::Pending { .. } => (Account::Pending, None),
                        AccountState::Ready(_) => (Account::Ready, None),
                        AccountState::Expired => (Account::Expired, None),
                        AccountState::Failed(e) => (Account::Failed, Some(e.as_str())),
                    };
                    crate::diag::TWITCH_LIVE.account(state, error);
                }
                if let AccountState::Ready(profile) = &account {
                    let asset = crate::services::chat_assets::cache_profile_avatar(
                        self.shell.paths.blobs(),
                        &format!("twitch-{}", profile.user_id),
                        &profile.avatar,
                        {
                            let ctx = self.ctx.clone();
                            move |asset| ctx.dispatch(Msg::Chat(ChatMsg::AssetReady(asset)))
                        },
                    );
                    self.ui
                        .chat
                        .twitch
                        .edit(|s| s.avatar = asset.map(|a| a.to_string()));
                } else {
                    self.twitch_disable_send();
                }
                self.ui.chat.twitch.edit(|s| s.account = account);
            }
            Event::Connection(connection) => {
                let (state, error) = match &connection {
                    ConnectionState::Off => (crate::diag::Conn::Off, None),
                    ConnectionState::Connecting => (crate::diag::Conn::Connecting, None),
                    ConnectionState::Connected(_) => (crate::diag::Conn::Connected, None),
                    ConnectionState::Error(e) => (crate::diag::Conn::Error, Some(e.as_str())),
                };
                crate::diag::TWITCH_LIVE.connection(state, error);
                if !matches!(connection, ConnectionState::Connected(_)) {
                    self.twitch_disable_send();
                }
                self.ui.chat.twitch.edit(|s| s.connection = connection);
                self.twitch_emotes_sync();
            }
            Event::Chat { channel, event } => {
                crate::diag::TWITCH_LIVE.chat();
                self.integrations
                    .chat_assets
                    .twitch(session.epoch, channel, event)
            }
            Event::Deleted { channel, id } => self.live_delete(super::live::ChatDelete {
                platform: Platform::Twitch,
                room: Some(&channel),
                scope: super::live::DeleteScope::Any,
                ids: &[id],
            }),
            Event::Delivery(delivery) => {
                self.ui.chat.twitch.edit(|s| {
                    if let Some(old) = s.deliveries.iter_mut().find(|d| d.line == delivery.line) {
                        *old = delivery.clone();
                    } else {
                        s.deliveries.push(delivery.clone());
                    }
                    while s.deliveries.len() > 200 {
                        if let Some(index) = s
                            .deliveries
                            .iter()
                            .position(|d| !d.blocked && !d.state.in_flight())
                        {
                            s.deliveries.remove(index);
                        } else {
                            break;
                        }
                    }
                });
                if matches!(
                    delivery.state,
                    DeliveryState::Failed | DeliveryState::Uncertain
                ) {
                    crate::diag::TWITCH_LIVE
                        .delivery_failed(delivery.state == DeliveryState::Uncertain);
                    self.notice(
                        format!(
                            "{}: {}",
                            self.ui.now_t("tw-delivery-failed"),
                            delivery.detail
                        ),
                        true,
                    );
                }
            }
            Event::Warning(code) => {
                crate::diag::TWITCH_LIVE.warning(&code);
                let text = crate::ui::twitch::diagnostic(self.ui, &code);
                self.notice(text, true)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_twitch::{Profile, Room};

    fn ready() -> State {
        State {
            account: AccountState::Ready(Profile::default()),
            connection: ConnectionState::Connected(Room::default()),
            confirm: true,
            ..State::default()
        }
    }

    #[test]
    fn sending_starts_only_after_confirmation_with_readable_text() {
        let mut state = ready();
        assert_eq!(
            state.confirm_sending(&Document::plain("hi"), false),
            Ok(false)
        );
        let mut state = ready();
        assert_eq!(
            state.confirm_sending(&Document::plain("hi"), true),
            Ok(true)
        );
        let mut offline = State {
            connection: ConnectionState::Connecting,
            ..ready()
        };
        assert_eq!(offline.confirm_sending(&Document::new(), true), Ok(false));
    }

    #[test]
    fn only_twitchs_activation_page_opens() {
        assert!(activation_page(
            "https://www.twitch.tv/activate?device-code=ABCD"
        ));
        assert!(!activation_page("https://www.twitch.tv.evil.test/activate"));
        assert!(!activation_page("http://www.twitch.tv/activate"));
        assert!(!activation_page("https://www.twitch.tv/settings"));
    }
}
