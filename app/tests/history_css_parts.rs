mod common;

use std::collections::HashMap;
use std::sync::Arc;

use nana_ui::runtime::StableNodeId;
use nana_ui::runtime::view::IntoView;
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype_core::HistoryRow;
use nanatype_model::{
    ChatRef, ChatUser, Document, EventInfo, EventKind, HistoryItem, SourceId, SourceKind,
};
use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;

fn leak(value: &str) -> &'static [u8] {
    Box::leak(value.as_bytes().to_vec().into_boxed_slice())
}

fn skin_with_manifest(css: &str, manifest: Option<&str>) -> Arc<PreparedSkin> {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.historycss"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#,
    );
    let mut paths = vec![("package.toml", package), ("skin.ntcss", leak(css))];
    if let Some(manifest) = manifest {
        paths.push(("skin.toml", leak(manifest)));
    }
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&paths));
    nanatype_skin::load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("history CSS skin loads")
        .skin
}

fn skin_loads(css: &str, manifest: Option<&str>) -> bool {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.historycss.safety"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#,
    );
    let mut paths = vec![("package.toml", package), ("skin.ntcss", leak(css))];
    if let Some(manifest) = manifest {
        paths.push(("skin.toml", leak(manifest)));
    }
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&paths));
    nanatype_skin::load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION")).is_ok()
}

fn row(key: u64, author: &str, text: &str) -> Arc<HistoryRow> {
    Arc::new(HistoryRow {
        key,
        item: HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Chat,
            line: None,
            author: author.into(),
            avatar: None,
            doc: Document::plain(text),
            at: 1_700_000_000_000 + key * 10_000,
            uid: Some(format!("viewer-{author}")),
            reply: None,
            event: None,
        },
        reveal: None,
    })
}

fn reply_row(key: u64, author: &str, text: &str, reply: &str) -> Arc<HistoryRow> {
    let mut row = (*row(key, author, text)).clone();
    row.item.reply = Some(Box::new(ChatRef::new(
        ChatUser {
            name: "Quoted".into(),
            ..Default::default()
        },
        reply,
        SourceKind::Chat,
    )));
    Arc::new(row)
}

fn gift_row(key: u64, author: &str, text: &str) -> Arc<HistoryRow> {
    Arc::new(HistoryRow {
        key,
        item: HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Event,
            line: None,
            author: author.into(),
            avatar: None,
            doc: Document::plain(text),
            at: 1_700_000_000_000 + key * 10_000,
            uid: Some(format!("viewer-{author}")),
            reply: None,
            event: Some(EventInfo {
                kind: EventKind::Gift,
                amount: Some("\u{00a5}1".into()),
                color: Some(0x00e5ff),
            }),
        },
        reveal: None,
    })
}

fn mount_history(
    skin: Arc<PreparedSkin>,
    settings: Settings,
    rows: Vec<Arc<HistoryRow>>,
    size: (u32, u32),
) -> (Ui, RuntimeAgentSession) {
    let ui = Ui::new(Arc::new(settings), skin, Locale::EnUs);
    ui.display.asset_urls.set(Arc::new(HashMap::new()));
    ui.history.rows_raw.set(Arc::new(rows));
    ui.history.now.set(1_700_000_100_000);
    let mut session = common::session()
        .themed(false)
        .mount(size.0, size.1, move || {
            nanatype::ui::scene::history_window(ui).into_any()
        });
    session.set_clear(Some([0.0; 4]));
    session.flush().unwrap();
    session.flush().unwrap();
    (ui, session)
}

fn has_color(pixels: &[u8], color: [u8; 3], tolerance: u8) -> bool {
    pixels.as_chunks::<4>().0.iter().any(|pixel| {
        pixel[3] > 200
            && pixel[..3]
                .iter()
                .zip(color)
                .all(|(actual, expected)| actual.abs_diff(expected) <= tolerance)
    })
}

/// How many pixels show `color`. One stray pixel in a glyph's soft edge can
/// match by accident; a painted surface covers thousands.
fn color_area(pixels: &[u8], color: [u8; 3], tolerance: u8) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| has_color(pixel.as_slice(), color, tolerance))
        .count()
}

fn color_bounds(
    pixels: &[u8],
    width: u32,
    color: [u8; 3],
    tolerance: u8,
) -> Option<(u32, u32, u32, u32)> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] <= 200
            || pixel[..3]
                .iter()
                .zip(color)
                .any(|(actual, expected)| actual.abs_diff(expected) > tolerance)
        {
            continue;
        }
        let x = index as u32 % width;
        let y = index as u32 / width;
        found = Some(match found {
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            None => (x, y, x, y),
        });
    }
    found
}

fn text_node(session: &RuntimeAgentSession, label: &str) -> StableNodeId {
    let node = session
        .accessibility_dump()
        .into_iter()
        .find(|node| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing accessibility text {label:?}"));
    StableNodeId::new(node.id).unwrap()
}

#[test]
fn history_box_title_gap_media_container_and_direction_are_css_driven() {
    let skin = skin_with_manifest(
        r#"
@media (min-width: 700px) {
  nana-history[part="root"] { padding: 7px 11px; }
  nana-history[part="panel"] {
    margin: 18px 22px;
    background: #112233;
    border: 3px solid #445566;
  }
}
@container (min-width: 500px) {
  nana-history[part="title"] {
    height: 70px;
    padding: 9px 17px;
    background: #223344;
  }
  nana-history[part="title-text"] {
    color: #55ff99;
    font-size: 29px;
    font-weight: 800;
  }
}
nana-history[part="list"] {
  padding: 10px 15px;
  row-gap: 62px;
}
nana-history[data-direction="bottom_to_top"][part="title"] {
  background: #654321;
}
"#,
        Some(
            r##"
[history]
entrance = "none"

[history.title]
text = "Styled Title"
"##,
        ),
    );
    let settings = Settings::default();
    let (ui, mut session) = mount_history(
        skin.clone(),
        settings.clone(),
        vec![row(1, "Alice", "First row"), row(2, "Bob", "Second row")],
        (720, 560),
    );
    let shot = session.screenshot_rgba().unwrap();
    let width = shot.0.width;
    let pixels = shot.1;

    assert!(
        has_color(&pixels, [0x11, 0x22, 0x33], 2),
        "the @media panel rule must replace the transparent panel"
    );
    assert!(
        has_color(&pixels, [0x44, 0x55, 0x66], 2),
        "the @media panel border must be painted"
    );
    assert!(
        !has_color(&pixels, [0xff, 0x00, 0x00], 2),
        "no other paint shows through the title"
    );

    let panel = color_bounds(&pixels, width, [0x11, 0x22, 0x33], 2).expect("panel fill is visible");
    let panel_border =
        color_bounds(&pixels, width, [0x44, 0x55, 0x66], 2).expect("panel border is visible");
    let title =
        color_bounds(&pixels, width, [0x22, 0x33, 0x44], 2).expect("title background is visible");
    assert!(
        (32..=34).contains(&panel_border.0) && (24..=26).contains(&panel_border.1),
        "root padding plus panel margin must position the panel border: {panel_border:?}"
    );
    assert!(
        (68..=72).contains(&(title.3.saturating_sub(title.1) + 1)),
        "the CSS title height must be used: {title:?}"
    );
    assert!(
        panel.0 >= panel_border.0 + 3
            && title.0 >= panel_border.0 + 3
            && title.1 >= panel_border.1 + 3,
        "the title and fill must sit inside the panel border: border={panel_border:?}, panel={panel:?}, title={title:?}"
    );

    let title_node = text_node(&session, "Styled Title");
    {
        let world = session.document().context().world();
        let style = world.node_style(title_node).unwrap();
        assert_eq!(style.layout.font_size, Some(29.0));
        assert_eq!(style.layout.font_weight, Some(800));
    }
    assert!(
        has_color(&pixels, [0x55, 0xff, 0x99], 8),
        "title-text CSS color must be rendered"
    );

    let first = session
        .accessibility_dump()
        .into_iter()
        .find(|node| node.label.as_deref() == Some("Alice"))
        .unwrap();
    let second = session
        .accessibility_dump()
        .into_iter()
        .find(|node| node.label.as_deref() == Some("Bob"))
        .unwrap();
    let row_delta = (second.bounds.y - first.bounds.y).abs();
    assert!(
        row_delta > 75.0,
        "the CSS row-gap must be used: delta={row_delta}"
    );

    ui.chrome.settings.update(|settings| {
        Arc::make_mut(settings).history.direction =
            nanatype_settings::HistoryDirection::BottomToTop;
    });
    session.flush().unwrap();
    session.flush().unwrap();
    let (_, reversed) = session.screenshot_rgba().unwrap();
    assert!(
        has_color(&reversed, [0x65, 0x43, 0x21], 2),
        "the direction state selector must repaint the title"
    );
    assert!(
        !has_color(&reversed, [0x22, 0x33, 0x44], 2),
        "the state selector must replace the default title background"
    );

    let (_, mut narrow_session) = mount_history(
        skin,
        settings,
        vec![row(1, "Alice", "First row"), row(2, "Bob", "Second row")],
        (520, 420),
    );
    let (_, narrow) = narrow_session.screenshot_rgba().unwrap();
    assert!(
        color_area(&narrow, [0x11, 0x22, 0x33], 2) < 100,
        "@media (min-width: 700px) must stop applying at 520px"
    );
    assert!(
        has_color(&narrow, [0x22, 0x33, 0x44], 2),
        "@container (min-width: 500px) must still apply at 520px"
    );
}

#[test]
fn history_event_layout_icon_badge_and_body_use_event_part_css() {
    let skin = skin_with_manifest(
        r#"
nana-history[data-event="gift"][part="row"] {
  padding: 14px 20px;
  gap: 18px;
}
nana-history[data-event="gift"][part="bubble"] {
  margin-left: 18px;
  padding: 18px 24px;
  background: #112233;
  border: 2px solid #445566;
  border-radius: 12px;
}
nana-history[data-event="gift"][part="event-icon"] {
  color: #00ff88;
  font-size: 32px;
}
nana-history[data-event="gift"][part="event-badge"] {
  color: #0000ff;
  background: #ffee00;
  border: 2px solid #00ffff;
  border-radius: 10px;
  font-size: 18px;
  font-weight: 800;
}
nana-history[data-event="gift"][part="body"] {
  color: #cc00ff;
  font-size: 22px;
}
nana-history[data-event="gift"][part="name-text"] {
  color: #22aadd;
}
"#,
        Some(
            r##"
[history]
entrance = "none"

[history.event]
layout = "bubble"
icon = "*"
price_color = "fill"
text_scale = 0.5
badge = true
"##,
        ),
    );
    let mut settings = Settings::default();
    settings.history.show_avatar = false;
    let (_, mut session) = mount_history(
        skin,
        settings,
        vec![gift_row(1, "Viewer", "Gift message")],
        (640, 420),
    );
    let shot = session.screenshot_rgba().unwrap();
    let width = shot.0.width;
    let pixels = shot.1;

    let bubble = color_bounds(&pixels, width, [0x11, 0x22, 0x33], 2)
        .expect("CSS bubble background is visible");
    assert!(
        bubble.0 >= 40 && bubble.3.saturating_sub(bubble.1) >= 72,
        "event row padding, bubble margin-left and bubble padding must drive geometry: {bubble:?}"
    );
    assert!(
        has_color(&pixels, [0x44, 0x55, 0x66], 2),
        "the event bubble border must come from CSS"
    );
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x88], 10),
        "event-icon CSS color must be used"
    );
    assert!(
        has_color(&pixels, [0xff, 0xee, 0x00], 4),
        "event-badge CSS background must be used"
    );
    assert!(
        has_color(&pixels, [0x00, 0x00, 0xff], 30),
        "event-badge CSS text color must style the amount text"
    );
    assert!(
        has_color(&pixels, [0x22, 0xaa, 0xdd], 14),
        "event row name CSS color must be used"
    );
    assert!(
        has_color(&pixels, [0xcc, 0x00, 0xff], 16),
        "event body CSS color must override TOML text_color"
    );
    assert!(
        !has_color(&pixels, [0xff, 0x00, 0x00], 4),
        "no conflicting TOML event color may leak into the CSS-styled row"
    );
    assert!(
        !has_color(&pixels, [0x00, 0xe5, 0xff], 4),
        "CSS bubble/badge paint must replace the platform fill color"
    );
    let amount = text_node(&session, "\u{00a5}1");
    {
        let world = session.document().context().world();
        let style = world.node_style(amount).unwrap();
        assert_eq!(style.layout.font_size, Some(18.0));
        assert_eq!(style.layout.font_weight, Some(800));
    }
}

#[test]
fn history_reply_uses_css_but_host_presence_and_decoration_hiding_stay_authoritative() {
    let visible = skin_with_manifest(
        r#"
nana-history[data-source="chat"][part="reply"] {
  background: #102030;
  border-left: 4px solid #445566;
}
nana-history[data-source="chat"][part="reply-name"] {
  color: #00ff88;
}
nana-history[data-source="chat"][part="reply-text"] {
  color: #00ccff;
  font-size: 24px;
  font-weight: 800;
}
nana-history[part="avatar"] {
  background: #ffff00;
}
nana-history[part="separator"] {
  height: 4px;
  background: linear-gradient(90deg, transparent, #ff8800 25%, #ff8800 75%, transparent);
}
"#,
        Some("[history]\nentrance = \"none\"\n"),
    );
    let mut settings = Settings::default();
    settings.history.show_name = true;
    settings.history.show_time = true;
    settings.history.show_avatar = true;
    let (_, mut session) = mount_history(
        visible.clone(),
        settings.clone(),
        vec![
            reply_row(1, "Alice", "Reply row", "Quoted text"),
            row(2, "Bob", "Next row"),
        ],
        (680, 500),
    );
    let (_, pixels) = session.screenshot_rgba().unwrap();
    assert!(
        has_color(&pixels, [0x10, 0x20, 0x30], 2),
        "reply container CSS background must override the TOML reply colors"
    );
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x88], 12),
        "reply-name CSS color must be rendered"
    );
    assert!(
        has_color(&pixels, [0x00, 0xcc, 0xff], 12),
        "reply-text CSS color must be rendered"
    );
    assert!(
        has_color(&pixels, [0xff, 0xff, 0x00], 2),
        "the avatar CSS surface must render while the host shows avatars"
    );
    assert!(
        has_color(&pixels, [0xff, 0x88, 0x00], 2),
        "the CSS separator must render between different speakers"
    );
    let separator = color_bounds(&pixels, 680, [0xff, 0x88, 0x00], 2)
        .expect("separator gradient body is visible");
    assert!(
        (3..=5).contains(&(separator.3.saturating_sub(separator.1) + 1)),
        "separator CSS height must control the rule thickness: {separator:?}"
    );
    assert!(
        separator.2.saturating_sub(separator.0) + 1 < 680,
        "the separator gradient must fade out before the full width"
    );

    let hidden = skin_with_manifest(
        r#"
nana-history[data-source="chat"][part="reply"] {
  background: #102030;
}
nana-history[data-source="chat"][part="reply-name"] {
  color: #00ff88;
}
nana-history[data-source="chat"][part="reply-text"] {
  color: #00ccff;
}
nana-history[part="avatar"] {
  background: #ffff00;
  display: none;
}
nana-history[part="separator"] {
  background: #ff8800;
  display: none;
}
"#,
        Some("[history]\nentrance = \"none\"\n"),
    );
    settings.history.show_quote = false;
    let (_, mut session) = mount_history(
        hidden,
        settings,
        vec![
            reply_row(1, "Alice", "Reply row", "Quoted text"),
            row(2, "Bob", "Next row"),
        ],
        (680, 500),
    );
    let (_, pixels) = session.screenshot_rgba().unwrap();
    assert!(
        !has_color(&pixels, [0x10, 0x20, 0x30], 2),
        "CSS cannot restore a quote that the host has disabled"
    );
    assert!(
        !has_color(&pixels, [0x00, 0xff, 0x88], 12) && !has_color(&pixels, [0x00, 0xcc, 0xff], 12),
        "quote text cannot appear while show_quote is false"
    );
    assert!(
        session
            .accessibility_dump()
            .into_iter()
            .all(|node| node.label.as_deref() != Some("Quoted text")),
        "host quote suppression must remain authoritative for accessibility"
    );
    assert!(
        !has_color(&pixels, [0xff, 0xff, 0x00], 2),
        "a hideable avatar node must honor CSS display:none"
    );
    assert!(
        !has_color(&pixels, [0xff, 0x88, 0x00], 2),
        "a hideable separator node must honor CSS display:none"
    );

    assert!(
        !skin_loads(
            r#"nana-history[part="row"] { display: none; }"#,
            Some("[history]\nentrance = \"none\"\n"),
        ),
        "the safety gate must reject hiding the required semantic row"
    );
}
