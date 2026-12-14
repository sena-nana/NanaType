use super::App;
use super::draft::DraftPolicy;
use crate::msg::ChatMsg;
use nanatype_core::{Cmd, Core, Effects};
use nanatype_model::outgoing;

impl App {
    /// The live chat panel.
    pub(super) fn chat_msg(&mut self, msg: ChatMsg) {
        match msg {
            ChatMsg::Message(message) => {
                if self.integrations.plugins.has_running() {
                    let platform = message.platform.source();
                    let author = &message.user.name;
                    let text = message.doc.plain_text();
                    self.integrations.plugins.broadcast(
                        serde_json::json!({
                            "type": "chat_message",
                            "platform": platform,
                            "author": author,
                            "text": text,
                        }),
                        self.ui,
                    );
                    match &message.kind {
                        crate::chat::ChatKind::Text => {
                            self.integrations.plugins.broadcast(
                                serde_json::json!({
                                    "type": "danmaku",
                                    "platform": platform,
                                    "author": author,
                                    "text": text,
                                    "guard": message.guard as u8,
                                }),
                                self.ui,
                            );
                        }
                        crate::chat::ChatKind::SuperChat { price } => {
                            self.integrations.plugins.broadcast(
                                serde_json::json!({
                                    "type": "superchat",
                                    "platform": platform,
                                    "author": author,
                                    "text": text,
                                    "price": price,
                                }),
                                self.ui,
                            );
                        }
                        crate::chat::ChatKind::Gift { name, num, coin } => {
                            self.integrations.plugins.broadcast(
                                serde_json::json!({
                                    "type": "gift",
                                    "platform": platform,
                                    "author": author,
                                    "text": text,
                                    "gift": name,
                                    "num": num,
                                    "coin": coin,
                                    "price": (*coin as f64) / 1000.0,
                                }),
                                self.ui,
                            );
                        }
                        _ => {}
                    }
                }
                self.chat_message(message);
            }
            ChatMsg::AssetReady(asset) => {
                self.media
                    .invalidate_and_resolve_asset(asset, &self.appearance.loaded, self.ui);
            }
            ChatMsg::Mention { seq, reply } => self.mention(seq, reply),
            ChatMsg::Select(step) => self.select_chat(step),
            ChatMsg::MentionSelected { reply } => {
                let shown = self.chat_shown();
                let selected = self
                    .ui
                    .chat
                    .target
                    .get_untracked()
                    .filter(|seq| shown.contains(seq));
                match selected.or_else(|| shown.last().copied()) {
                    Some(seq) => self.mention(seq, reply),
                    None => self.notice(self.ui.now_t("chat-none"), false),
                }
            }
            ChatMsg::ClearReply => {
                self.run(Cmd::SetReply(None));
                self.ui.chat.target.set(None);
            }
            ChatMsg::Clear => {
                self.session.chat.clear();
                self.ui.chat.target.set(None);
                self.ui.chat.follow.set_if_changed(true);
                self.publish_chat();
            }
            ChatMsg::Toggle => {
                self.toggle_input_chat();
                self.sync_tray();
            }
            ChatMsg::Show => {
                self.set_input_chat_open(true);
                self.sync_tray();
            }
        }
    }

    /// Move the keyboard's chat selection, which the panel highlights, and
    /// bring the expanded live chat pane into view for it.
    fn select_chat(&mut self, step: i32) {
        let shown = self.chat_shown();
        if shown.is_empty() {
            self.notice(self.ui.now_t("chat-none"), false);
            return;
        }
        let next = step_selection(&shown, self.ui.chat.target.get_untracked(), step);
        if !self.ui.input.chat_open.get_untracked() {
            self.set_input_chat_open(true);
        }
        self.ui.chat.follow.set_if_changed(next.is_none());
        self.ui.chat.target.set(next);
    }
}

/// The selection `step` messages on from `current` in `shown` (oldest
/// first). Up from none selects the newest; up stops at the oldest; down
/// past the newest selects none, back to following the feed.
fn step_selection(shown: &[u64], current: Option<u64>, step: i32) -> Option<u64> {
    let at = current.and_then(|seq| shown.iter().position(|s| *s == seq));
    match at {
        None => (step < 0).then(|| shown.last().copied()).flatten(),
        Some(i) => {
            let j = i as i64 + i64::from(step);
            if j < 0 {
                shown.first().copied()
            } else {
                shown.get(j as usize).copied()
            }
        }
    }
}

/// All local commands, including the editor's Send, pass this boundary before
/// consuming the draft or producing submission/history events.
pub(super) fn handle_command(
    core: &mut Core,
    cmd: Cmd,
    policy: DraftPolicy,
    now: u64,
) -> Result<Effects, ()> {
    if policy.is_plain_text_only() {
        let invalid = match &cmd {
            Cmd::Send => !core.draft().is_blank() && outgoing::plain_text(core.draft()).is_err(),
            Cmd::SendMarkup(markup) => {
                let doc = nanatype_markup::parse(markup).doc;
                !doc.is_blank() && outgoing::plain_text(&doc).is_err()
            }
            Cmd::DraftChanged(doc) => {
                outgoing::image_count(doc) > outgoing::image_count(core.draft())
            }
            _ => false,
        };
        if invalid {
            return Err(());
        }
    }
    Ok(core.handle(cmd, now))
}

#[cfg(test)]
mod tests {
    use super::step_selection;

    #[test]
    fn the_keyboard_steps_through_chat_newest_first() {
        let shown = [3, 5, 8];
        assert_eq!(step_selection(&shown, None, -1), Some(8));
        assert_eq!(step_selection(&shown, None, 1), None);
        assert_eq!(step_selection(&shown, Some(8), -1), Some(5));
        assert_eq!(step_selection(&shown, Some(3), -1), Some(3));
        assert_eq!(step_selection(&shown, Some(5), 1), Some(8));
        assert_eq!(step_selection(&shown, Some(8), 1), None);
        // A selection the filter now hides starts over from the newest.
        assert_eq!(step_selection(&shown, Some(4), -1), Some(8));
        assert_eq!(step_selection(&[], None, -1), None);
    }
}
