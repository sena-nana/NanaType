//! Thin UI localization adapter over [`nanatype_chat`] message models.

use crate::i18n::Locale;
use crate::ui::I18N;
use nanatype_model::{ChatRef, Document, HistoryItem};

pub use nanatype_chat::{
    ChatKind, ChatMessage, Platform, message::guard_key, paid_color, super_chat_color,
};

/// Localized formatting helpers bridging pure [`ChatMessage`] values to UI strings.
pub trait ChatMessageUiExt {
    /// The event line of a gift or a membership, in the UI language.
    fn event_text(&self, locale: Locale) -> Option<String>;
    /// What the message says, as a document: the viewer's text, a Super
    /// Chat with its price, or the event line.
    fn display_doc(&self, locale: Locale) -> Document;
    /// The message as plain text, for a quote.
    fn plain(&self, locale: Locale) -> String;
    /// A quote of this message for a line that answers it.
    fn quote(&self, locale: Locale) -> ChatRef;
    /// A history row for this message.
    fn history_item(&self, locale: Locale) -> HistoryItem;
}

impl ChatMessageUiExt for ChatMessage {
    fn event_text(&self, locale: Locale) -> Option<String> {
        Some(match &self.kind {
            ChatKind::Text | ChatKind::SuperChat { .. } | ChatKind::Paid { .. } => return None,
            ChatKind::Notice { text } => text.clone(),
            ChatKind::Gift { name, num, .. } => I18N.tr_in(
                locale,
                "chat-gift",
                &[("gift", name.as_str().into()), ("count", (*num).into())],
            ),
            ChatKind::Member { num, unit, .. } => I18N.tr_in(
                locale,
                "chat-member",
                &[
                    ("guard", I18N.t_in(locale, guard_key(self.guard)).into()),
                    ("count", (*num).into()),
                    ("unit", unit.as_str().into()),
                ],
            ),
        })
    }

    fn display_doc(&self, locale: Locale) -> Document {
        self.display_doc_with(|| self.event_text(locale))
    }

    fn plain(&self, locale: Locale) -> String {
        self.display_doc(locale).plain_text()
    }

    fn quote(&self, locale: Locale) -> ChatRef {
        ChatRef::new(self.user.clone(), &self.plain(locale), self.source_kind())
    }

    fn history_item(&self, locale: Locale) -> HistoryItem {
        self.history_item_with(self.display_doc(locale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_chat::blive::chat::{Author, ChatEvent, Guard};
    use nanatype_model::{AssetRef, ChatUser, SourceKind};
    use nanatype_settings::ChatFilter;

    fn author() -> Author {
        Author {
            uid: "42".into(),
            name: "观众".into(),
            ..Author::default()
        }
    }

    #[test]
    fn a_danmaku_becomes_a_history_row_in_locale() {
        let m = ChatMessage::from_event(
            ChatEvent::Text {
                id: "a".into(),
                author: author(),
                content: "晚上\n好".into(),
                emoticon: None,
                at_ms: 5,
            },
            Some(AssetRef::Blob("blive-face-42".into())),
            None,
            1,
        )
        .unwrap();
        let item = m.history_item(Locale::ZhCn);
        assert_eq!(item.avatar.as_deref(), Some("blob:blive-face-42"));
        assert_eq!(item.kind, SourceKind::Chat);
        assert_eq!(item.uid.as_deref(), Some("42"));
        assert_eq!(item.doc.plain_text(), "晚上 好");
    }

    #[test]
    fn gifts_translate_to_locale_in_history_items() {
        let gift = |coin| ChatMessage {
            platform: Platform::Blivechat,
            epoch: 0,
            room: String::new(),
            seq: 1,
            id: "g".into(),
            kind: ChatKind::Gift {
                name: "小花花".into(),
                num: 1,
                coin,
            },
            user: ChatUser::default(),
            guard: Guard::None,
            owner: false,
            admin: false,
            medal_level: 0,
            medal_name: String::new(),
            doc: Document::new(),
            at: 1,
        };
        let item = gift(5000).history_item(Locale::ZhCn);
        assert_eq!(
            item.event.as_ref().and_then(|e| e.amount.as_deref()),
            Some("¥5")
        );
        assert!(!item.doc.plain_text().is_empty());
    }

    fn emote(url: &str) -> AssetRef {
        AssetRef::Blob(format!("emote-{}", url.len()))
    }

    #[test]
    fn twitch_cheers_and_subscriptions_read_in_the_ui_language() {
        use nanatype_chat::twitch::{Author as TwAuthor, ChatEvent as TwEvent, Content, Run};
        let event = |content| TwEvent {
            id: "t1".into(),
            author: TwAuthor {
                user_id: "42".into(),
                name: "Fan".into(),
                broadcaster: true,
                ..TwAuthor::default()
            },
            content,
            at: 0,
        };
        let cheer = ChatMessage::from_twitch(
            event(Content::Cheer {
                bits: 100,
                runs: vec![Run::Text("nice".into())],
            }),
            &mut emote,
            3,
        );
        assert_eq!(cheer.plain(Locale::EnUs), "100 Bits nice");
        let sub = ChatMessage::from_twitch(
            event(Content::Notice {
                text: "Fan subscribed.".into(),
                runs: vec![],
            }),
            &mut emote,
            4,
        );
        assert_eq!(sub.plain(Locale::EnUs), "Fan subscribed.");
        let no_members = ChatFilter {
            member: false,
            ..ChatFilter::default()
        };
        assert!(!sub.passes(&no_members));
    }

    #[test]
    fn a_super_chat_quotes_with_its_price() {
        let m = ChatMessage::from_event(
            ChatEvent::SuperChat {
                id: "s".into(),
                author: author(),
                price: 30,
                content: "加油".into(),
                at_ms: 1,
            },
            None,
            None,
            1,
        )
        .unwrap();
        let q = m.quote(Locale::ZhCn);
        assert_eq!(q.text, "¥30 加油");
        assert_eq!(q.kind, SourceKind::Event);
    }
}
