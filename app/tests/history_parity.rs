//! Every built-in skin's message log with the rows that exercise each part
//! of a row: the host's line, a reply, a speaker's grouped follow-up, a gift
//! card and a notice, in a wide and a narrow window. Set
//! `NANATYPE_HISTORY_PARITY` to a directory to write the frames, then compare
//! two runs pixel by pixel when the log's structure changes.

mod common;

use std::sync::Arc;

use nana_ui::runtime::view::IntoView;
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype_core::HistoryRow;
use nanatype_model::{
    ChatRef, ChatUser, Document, EventInfo, EventKind, HistoryItem, SourceId, SourceKind,
};
use nanatype_settings::Settings;

const CAPTURES: &str = "NANATYPE_HISTORY_PARITY";

fn row(key: u64, kind: SourceKind, author: &str, text: &str) -> HistoryRow {
    HistoryRow {
        key,
        item: HistoryItem {
            source: SourceId(if kind == SourceKind::Typewriter {
                "typewriter".into()
            } else {
                "blivechat".into()
            }),
            kind,
            line: None,
            author: author.into(),
            avatar: None,
            doc: Document::plain(text),
            at: 1_700_000_000_000 + key * 10_000,
            uid: (kind != SourceKind::Typewriter).then(|| format!("viewer-{author}")),
            reply: None,
            event: None,
        },
        reveal: None,
    }
}

fn rows() -> Vec<Arc<HistoryRow>> {
    let mut reply = row(2, SourceKind::Chat, "小星", "我也看到啦，好漂亮");
    reply.item.reply = Some(Box::new(ChatRef {
        user: ChatUser {
            uid: String::new(),
            name: "小夜".into(),
            avatar: None,
        },
        text: "今晚的星星很亮".into(),
        kind: SourceKind::Chat,
    }));
    let mut gift = row(5, SourceKind::Event, "月见", "赠送 小心心 ×10");
    gift.item.event = Some(EventInfo {
        kind: EventKind::Gift,
        amount: Some("¥1".into()),
        color: None,
    });
    let mut notice = row(6, SourceKind::Event, "Hoshi", "subscribed at Tier 1");
    notice.item.event = Some(EventInfo {
        kind: EventKind::Notice,
        amount: None,
        color: None,
    });
    vec![
        row(1, SourceKind::Typewriter, "七七", "今晚一起看星星吧"),
        reply,
        row(3, SourceKind::Chat, "阿澄", "第一条"),
        row(4, SourceKind::Chat, "阿澄", "第二条，同一个人接着说"),
        gift,
        notice,
    ]
    .into_iter()
    .map(Arc::new)
    .collect()
}

#[test]
fn every_builtin_message_log_renders_its_rows() {
    let root = std::env::temp_dir().join(format!("nanatype-hparity-{}", std::process::id()));
    nanatype::media::init(&root.join("media")).unwrap();
    let dir = std::env::var(CAPTURES).ok();
    let registry = common::registry();
    for entry in registry.entries() {
        let skin = entry.skin.clone().unwrap();
        let urls = Arc::new(nanatype::assets::skin_preview_urls(
            &skin,
            entry.files().unwrap(),
        ));
        let name = entry.id.rsplit('.').next().unwrap().to_owned();
        for (case, w) in [
            ("wide", skin.history.width.max(420.0) as u32),
            ("narrow", 150),
        ] {
            let mut settings = Settings::default();
            settings.history.visible_items = 8;
            settings.history.chat.separate = false;
            let ui = Ui::new(Arc::new(settings), skin.clone(), Locale::ZhCn);
            ui.asset_urls.set(urls.clone());
            ui.history.set(Arc::new(rows()));
            ui.now.set(1_700_000_100_000);
            let mut session = common::session().themed(false).mount(w, 720, move || {
                nanatype::ui::scene::history_window(ui).into_any()
            });
            session.set_gpu_renderers(nanatype::ui::sweep::renderers());
            session.flush().unwrap();
            let (size, rgba) = session.screenshot_rgba().unwrap();
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "{name} {case} drew nothing"
            );
            if let Some(dir) = &dir {
                std::fs::create_dir_all(dir).unwrap();
                image::save_buffer(
                    std::path::Path::new(dir).join(format!("{name}-{case}.png")),
                    &rgba,
                    size.width,
                    size.height,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
    }
}

/// A skin's own row tree decides what a row shows: this stacked row keeps
/// only the bubble, so chat names and roles leave the log, while the event
/// rows, built from their own trees, keep theirs.
#[test]
fn a_skins_row_tree_decides_what_each_row_shows() {
    use nanatype_theme::{LogField, LogSection, TemplateNode};
    let root = std::env::temp_dir().join(format!("nanatype-hrows-{}", std::process::id()));
    nanatype::media::init(&root.join("media")).unwrap();
    let base = common::skin("nanatype.livechat");
    let labels = |skin: Arc<nanatype_theme::Skin>| {
        let mut settings = Settings::default();
        settings.history.visible_items = 8;
        settings.history.chat.separate = false;
        let ui = Ui::new(Arc::new(settings), skin, Locale::ZhCn);
        ui.history.set(Arc::new(rows()));
        ui.now.set(1_700_000_100_000);
        let mut session = common::session().themed(false).mount(420, 720, move || {
            nanatype::ui::scene::history_window(ui).into_any()
        });
        session.flush().unwrap();
        session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let standard = labels(base.clone());
    assert!(
        standard.contains("阿澄") && standard.contains("观众"),
        "{standard}"
    );

    let node = |section, children| TemplateNode::LogRowSection {
        id: None,
        when: None,
        layout: Default::default(),
        section,
        children,
    };
    let text = TemplateNode::LogRowField {
        id: None,
        when: None,
        layout: Default::default(),
        field: LogField::Text,
    };
    let bubble_only = TemplateNode::LogRow {
        id: None,
        when: None,
        layout: Default::default(),
        children: vec![node(
            LogSection::Entry,
            vec![node(
                LogSection::Bubble,
                vec![node(LogSection::Marks, vec![text])],
            )],
        )],
    };
    let mut spec = nanatype_theme::builtin_templates()[nanatype_theme::TEMPLATE_HISTORY].clone();
    spec.root = nanatype_theme::log_tree(nanatype_theme::LogFeed::History);
    let TemplateNode::LogFrame { children, .. } = &mut spec.root else {
        panic!("the history template is a log frame");
    };
    let TemplateNode::LogPanel { children, .. } = &mut children[0] else {
        panic!("the log frame holds its panel first");
    };
    for child in children {
        if let TemplateNode::LogList { rows, .. } = child {
            rows.stacked = bubble_only.clone();
        }
    }
    let mut skin = (*base).clone();
    skin.templates
        .insert(nanatype_theme::TEMPLATE_HISTORY.into(), spec);
    nanatype_theme::finalize_skin(&mut skin);
    let custom = labels(Arc::new(skin));
    assert!(
        !custom.contains("阿澄") && !custom.contains("观众"),
        "{custom}"
    );
    assert!(custom.contains("月见"), "{custom}");
}
