use std::sync::Arc;
use std::time::Duration;

use nana_ui::runtime::DocumentId;
use nana_ui::runtime::view::IntoView;
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::dialogue::{BoxCtx, Source, preview_box};
use nanatype::ui::scene::{KitComponent, KitContext, KitDensity};
use nanatype_core::HistoryRow;
use nanatype_model::{
    ChatRef, ChatUser, Document, EventInfo, EventKind, HistoryItem, Rgba8, SourceId, SourceKind,
};
use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;
use nanatype_template::{Edges, ThemeColor};

fn leak(value: &str) -> &'static [u8] {
    Box::leak(value.as_bytes().to_vec().into_boxed_slice())
}

fn skin(css: &str) -> Arc<PreparedSkin> {
    skin_with_manifest(css, None)
}

fn skin_with_manifest(css: &str, manifest: Option<&str>) -> Arc<PreparedSkin> {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.hostparts"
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
        .expect("host CSS skin loads")
        .skin
}

fn screenshot(
    viewport: (u32, u32),
    view: impl Fn() -> nana_ui::runtime::view::AnyView + 'static,
) -> Vec<u8> {
    let id = DocumentId::new(1).unwrap();
    let mut document = nana_ui::runtime::RuntimeDocument::new(id);
    document.context_mut().mount_view_root(id, view).unwrap();
    let session = RuntimeAgentSession::new(document, viewport.0, viewport.1).unwrap();
    let mut session = session;
    session.screenshot_rgba().unwrap().1
}

fn has_color(pixels: &[u8], color: [u8; 3]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[0..3] == color)
}

#[test]
fn dialogue_box_css_drives_the_real_preview_surface() {
    let skin = skin(
        r#"
nana-dialogue[data-source="preview"][part="box"] {
  background: #102030;
  border: 4px solid #405060;
}
nana-dialogue[data-source="preview"][part="body"] {
  color: #ff8800;
  font-size: 22px;
}
nana-dialogue[data-source="preview"][part="nameplate-surface"] {
  background: #224466;
}
nana-dialogue[data-source="preview"][part="nameplate-text"] {
  color: #00ccff;
}
"#,
    );
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let ctx = BoxCtx {
        skin,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    let pixels = screenshot((360, 180), move || {
        let line = Document::plain("Styled by skin.ntcss");
        preview_box(ui.stage, ctx.clone(), &line)
    });
    assert!(
        has_color(&pixels, [0x10, 0x20, 0x30]),
        "dialogue box background must come from the compiled nana-dialogue part"
    );
    assert!(
        has_color(&pixels, [0xff, 0x88, 0x00]),
        "dialogue body text must consume nana-dialogue[part=body] CSS"
    );
    assert!(
        has_color(&pixels, [0x22, 0x44, 0x66]),
        "dialogue nameplate surface must consume nana-dialogue CSS"
    );
    assert!(
        has_color(&pixels, [0x00, 0xcc, 0xff]),
        "dialogue nameplate text must consume nana-dialogue CSS"
    );
}

#[test]
fn full_css_decor_and_clear_render_as_typed_host_operations() {
    let decorated = skin(
        r#"
nana-dialogue[part="decor"] {
  -nt-decor: decor(
    layer(above),
    anchor(top-left),
    offset(32px 28px),
    size(44px 36px),
    color(#ff3040),
    radius(2px),
    gradient(linear-gradient(90deg, #ff304000 0%, #ff3040ff 100%)),
    shadow(0px, 2px, 3px, 0px, #00000080, outset),
    polygon(0% 0%, 100% 0%, 100% 100%, 0% 100%),
    rotate(0deg),
    opacity(1),
    text("印"),
    text-color(#20ff60),
    text-size(14px),
    font(name),
    when(always)
  );
}
"#,
    );
    let ui = Ui::new(
        Arc::new(Settings::default()),
        decorated.clone(),
        Locale::EnUs,
    );
    let ctx = BoxCtx {
        skin: decorated,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    let pixels = screenshot((360, 180), move || {
        let line = Document::plain("Styled decor");
        preview_box(ui.stage, ctx.clone(), &line)
    });
    assert!(
        has_color(&pixels, [0xff, 0x30, 0x40]),
        "typed procedural CSS decor must paint its shape/gradient"
    );
    assert!(
        has_color(&pixels, [0x20, 0xff, 0x60]),
        "typed CSS decor text color must reach the host glyph"
    );

    let cleared = skin(
        r#"
nana-dialogue[part="decor"] {
  -nt-decor: decor(
    layer(above),
    anchor(top-left),
    offset(32px 28px),
    size(44px 36px),
    color(#ff3040)
  );
}
nana-dialogue[part="decor"] {
  -nt-decor: none;
}
"#,
    );
    let ui = Ui::new(Arc::new(Settings::default()), cleared.clone(), Locale::EnUs);
    let ctx = BoxCtx {
        skin: cleared,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    let pixels = screenshot((360, 180), move || {
        let line = Document::plain("No decor");
        preview_box(ui.stage, ctx.clone(), &line)
    });
    assert!(
        !has_color(&pixels, [0xff, 0x30, 0x40]),
        "`-nt-decor: none` must clear an earlier decoration"
    );
}

#[test]
fn repeated_decor_declarations_in_one_rule_all_render_in_source_order() {
    let decorated = skin(
        r#"
nana-dialogue[part="decor"] {
  -nt-decor: decor(layer(above), anchor(top-left), offset(12px 12px), size(18px 18px), color(#ff2040));
  -nt-decor: decor(layer(above), anchor(top-left), offset(38px 12px), size(18px 18px), color(#20ff40));
  -nt-decor: decor(layer(above), anchor(top-left), offset(64px 12px), size(18px 18px), color(#2040ff));
}
"#,
    );
    let ui = Ui::new(
        Arc::new(Settings::default()),
        decorated.clone(),
        Locale::EnUs,
    );
    let ctx = BoxCtx {
        skin: decorated,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    let pixels = screenshot((360, 180), move || {
        let line = Document::plain("Three decorations");
        preview_box(ui.stage, ctx.clone(), &line)
    });
    for (name, color) in [
        ("first", [0xff, 0x20, 0x40]),
        ("second", [0x20, 0xff, 0x40]),
        ("third", [0x20, 0x40, 0xff]),
    ] {
        assert!(
            has_color(&pixels, color),
            "the {name} `-nt-decor` declaration must survive within the winning rule"
        );
    }
}

#[test]
fn history_panel_and_gift_bubble_css_drive_real_rendering() {
    let skin = skin(
        r#"
nana-history[part="panel"] {
  background: #223344;
}
nana-history[data-event="gift"][part="bubble"] {
  background: #ff0000;
}
nana-history[data-event="gift"][part="body"] {
  color: #00ff88;
}
nana-history[data-event="gift"][part="name-text"] {
  color: #00ccff;
}
nana-history[data-event="gift"][part="avatar"] {
  background: #ffff00;
  border: 2px solid #00ffff;
  border-radius: 0;
}
"#,
    );
    let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::EnUs);
    let rows = vec![Arc::new(HistoryRow {
        key: 1,
        item: HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Event,
            line: None,
            author: "Viewer".into(),
            avatar: None,
            doc: Document::plain("Gift message"),
            at: 1_700_000_000_000,
            uid: Some("viewer".into()),
            reply: None,
            event: Some(EventInfo {
                kind: EventKind::Gift,
                amount: Some("¥1".into()),
                color: Some(0x00e5ff),
            }),
        },
        reveal: None,
    })];
    ui.history.rows_raw.set(Arc::new(rows));
    let pixels = screenshot((480, 360), move || {
        nanatype::ui::scene::history_window(ui).into_any()
    });
    assert!(
        has_color(&pixels, [0x22, 0x33, 0x44]),
        "history panel background must come from nana-history[part=panel]"
    );
    let reddest = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            (
                p[0] as i16 - p[1] as i16 - p[2] as i16,
                p[0],
                p[1],
                p[2],
                p[3],
            )
        })
        .max_by_key(|p| p.0)
        .unwrap();
    assert!(
        reddest.0 > 100,
        "gift bubble must be restyled by nana-history[data-event=gift][part=bubble]; reddest={reddest:?}"
    );
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x88]),
        "history body must consume nana-history bubble body CSS"
    );
    assert!(
        has_color(&pixels, [0x00, 0xcc, 0xff]),
        "history name must consume nana-history name-text CSS"
    );
    assert!(
        has_color(&pixels, [0xff, 0xff, 0x00]),
        "history avatar must consume nana-history avatar CSS"
    );
}

#[test]
fn history_reply_parts_consume_row_state_css() {
    let skin = skin_with_manifest(
        r#"
nana-history[data-source="chat"][part="reply-rule"] {
  background: #ff00ff;
  opacity: 1;
}
nana-history[data-source="chat"][part="reply-avatar"] {
  background: #ffff00;
  opacity: 1;
}
nana-history[data-source="chat"][part="reply-name"] {
  color: #00ff88;
  opacity: 1;
}
nana-history[data-source="chat"][part="reply-text"] {
  color: #00ccff;
  opacity: 1;
}
"#,
        None,
    );
    let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::EnUs);
    let reply = ChatRef::new(
        ChatUser {
            name: "Quoted".into(),
            ..Default::default()
        },
        "Quoted message",
        SourceKind::Chat,
    );
    let rows = vec![Arc::new(HistoryRow {
        key: 1,
        item: HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Chat,
            line: None,
            author: "Viewer".into(),
            avatar: None,
            doc: Document::plain("Reply target"),
            at: 1_700_000_000_000,
            uid: Some("viewer".into()),
            reply: Some(Box::new(reply)),
            event: None,
        },
        reveal: None,
    })];
    ui.history.rows_raw.set(Arc::new(rows));
    let pixels = screenshot((540, 420), move || {
        nanatype::ui::scene::history_window(ui).into_any()
    });
    assert!(
        has_color(&pixels, [0xff, 0x00, 0xff]),
        "reply-rule background must color the quote accent rule"
    );
    assert!(
        has_color(&pixels, [0xff, 0xff, 0x00]),
        "reply-avatar CSS must paint its wrapper surface"
    );
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x88]),
        "reply-name must consume its row-state CSS"
    );
    assert!(
        has_color(&pixels, [0x00, 0xcc, 0xff]),
        "reply-text must consume its row-state CSS"
    );
}

#[test]
fn history_title_row_and_separator_consume_css() {
    let skin = skin_with_manifest(
        r#"
nana-history[part="title"] {
  background: #123456;
}
nana-history[part="title-text"] {
  color: #00ff88;
}
nana-history[part="row"] {
  background: #234567;
}
nana-history[part="separator"] {
  height: 3px;
  margin: 0 24px;
  background: #ff00ff;
}
"#,
        Some(
            r#"
[history]
entrance = "none"

[history.title]
text = "Styled title"
"#,
        ),
    );
    let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::EnUs);
    let rows = vec![
        Arc::new(HistoryRow {
            key: 1,
            item: HistoryItem {
                source: SourceId::local(),
                kind: SourceKind::Chat,
                line: None,
                author: "Alice".into(),
                avatar: None,
                doc: Document::plain("First"),
                at: 1_700_000_000_000,
                uid: Some("alice".into()),
                reply: None,
                event: None,
            },
            reveal: None,
        }),
        Arc::new(HistoryRow {
            key: 2,
            item: HistoryItem {
                source: SourceId::local(),
                kind: SourceKind::Chat,
                line: None,
                author: "Bob".into(),
                avatar: None,
                doc: Document::plain("Second"),
                at: 1_700_000_001_000,
                uid: Some("bob".into()),
                reply: None,
                event: None,
            },
            reveal: None,
        }),
    ];
    ui.history.rows_raw.set(Arc::new(rows));
    let pixels = screenshot((540, 420), move || {
        nanatype::ui::scene::history_window(ui).into_any()
    });
    assert!(
        has_color(&pixels, [0x12, 0x34, 0x56]),
        "history title background must consume title CSS"
    );
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x88]),
        "history title text must consume title-text CSS"
    );
    assert!(
        has_color(&pixels, [0x23, 0x45, 0x67]),
        "history row wrapper must consume row CSS"
    );
    assert!(
        has_color(&pixels, [0xff, 0x00, 0xff]),
        "history separator must consume separator CSS"
    );
}

#[test]
fn pure_css_kit_components_start_from_a_neutral_base() {
    let skin = skin("nana-card[part=\"surface\"] { background: #123456; }");
    let ctx = KitContext::new(skin);
    let resolved = ctx.resolve_component(KitComponent::NanaPanel, KitDensity::Normal, None);
    assert_eq!(
        resolved.surface.color,
        ThemeColor::Rgba(Rgba8::rgba(0, 0, 0, 0)),
        "unstyled CSS parts must not inherit the default opaque TOML surface"
    );
    assert_eq!(resolved.surface.border_width, 0.0);
    assert_eq!(resolved.surface.radius, 0.0);
    assert_eq!(resolved.padding, Edges::default());
    assert_eq!(resolved.gap, 0.0);
    assert_eq!(resolved.item_gap, 0.0);
}

#[test]
fn css_keyframes_animate_a_real_kit_part() {
    let skin = skin(
        r#"
@keyframes reveal {
  from { opacity: 0; }
  to { opacity: 1; }
}
nana-card[part="surface"] {
  background: #ff0000;
  animation: reveal 2000ms linear infinite;
}
"#,
    );
    let ctx = KitContext::new(skin);
    let id = DocumentId::new(1).unwrap();
    let mut document = nana_ui::runtime::RuntimeDocument::new(id);
    let render_ctx = ctx.clone();
    document
        .context_mut()
        .mount_view_root(id, move || {
            let props = nanatype::ui::scene::KitProps {
                layout: nanatype_template::NodeLayout {
                    width: Some(nanatype_template::SizeSpec::Px(80.0)),
                    height: Some(nanatype_template::SizeSpec::Px(60.0)),
                    ..Default::default()
                },
                ..Default::default()
            };
            nanatype::ui::scene::render_kit_component(
                KitComponent::NanaCard,
                &render_ctx,
                &props,
                nanatype::ui::scene::KitSlots::default(),
            )
        })
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 100, 80).unwrap();
    session.set_clear(Some([0.0; 4]));
    let red = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[0])
            .max()
            .unwrap_or(0)
    };
    let early = red(&session.screenshot_rgba().unwrap().1);
    let now = session.document_mut().context_mut().animation_now() + Duration::from_millis(800);
    session.document_mut().context_mut().advance_animations(now);
    session.document_mut().sync_presentation_clock(now);
    session.flush().unwrap();
    let late = red(&session.screenshot_rgba().unwrap().1);
    assert!(
        late > early.saturating_add(80),
        "CSS @keyframes must animate the mounted part: early={early}, late={late}"
    );
}

#[test]
fn kit_container_queries_use_the_component_box_not_the_viewport() {
    let skin = skin(
        r#"
@container (min-width: 300px) {
  nana-card[part="surface"] {
    background: #123456;
  }
}
"#,
    );
    let ctx = KitContext::new(skin);
    let render = move |viewport: (u32, u32), width: f32| {
        let mut render_ctx = ctx.clone();
        render_ctx.style_env.container = Some(nanatype_style::ContainerContext {
            name: None,
            container_type: nana_ui_core::ContainerType::Size,
            width,
            height: 80.0,
        });
        screenshot(viewport, move || {
            let props = nanatype::ui::scene::KitProps {
                layout: nanatype_template::NodeLayout {
                    width: Some(nanatype_template::SizeSpec::Px(width)),
                    height: Some(nanatype_template::SizeSpec::Px(80.0)),
                    ..Default::default()
                },
                ..Default::default()
            };
            nanatype::ui::scene::render_kit_component(
                KitComponent::NanaCard,
                &render_ctx,
                &props,
                nanatype::ui::scene::KitSlots::default(),
            )
        })
    };
    let wide = render((360, 180), 320.0);
    let narrow = render((360, 180), 240.0);
    assert!(
        has_color(&wide, [0x12, 0x34, 0x56]),
        "a 320px card inside a 360px viewport must match min-width: 300px"
    );
    assert!(
        !has_color(&narrow, [0x12, 0x34, 0x56]),
        "a 240px card must not use the viewport as its container width"
    );
}

#[test]
fn inherited_standard_css_urls_are_qualified_before_layout_application() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let child = dir.path().join("child");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(
        base.join("package.toml"),
        r#"
format = 1
schema = 6
id = "base"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "resources"]

[name]
en-US = "Base"
"#,
    )
    .unwrap();
    std::fs::write(
        base.join("skin.ntcss"),
        r#"nana-card[part="surface"] {
  background-image: url("paper.png");
}"#,
    )
    .unwrap();
    std::fs::write(
        base.join("paper.png"),
        include_bytes!("../../crates/skin/builtin/vanilla/still.png"),
    )
    .unwrap();
    std::fs::write(
        child.join("package.toml"),
        r#"
format = 1
schema = 6
id = "child"
version = "1.0.0"
min_app = "1.0.0"
base = "base"
capabilities = ["skin"]

[name]
en-US = "Child"

[dependencies]
"base" = "1.0.0"
"#,
    )
    .unwrap();
    std::fs::write(
        child.join("skin.ntcss"),
        r#"nana-card[part="surface"] { width: 120px; }"#,
    )
    .unwrap();

    let registry =
        nanatype_skin::SkinRegistry::new(Some(dir.path().to_path_buf()), env!("CARGO_PKG_VERSION"));
    let skin = registry.load("child").unwrap().skin;
    let ctx = KitContext::new(skin);
    let patch = ctx.css_patch(
        KitComponent::NanaCard,
        "surface",
        KitDensity::Normal,
        None,
        &[],
    );
    assert!(
        patch.style_ops.iter().any(|op| matches!(
            op,
            nana_ui_core::StyleOp::BackgroundLayers(layers)
                if layers.iter().any(|image| matches!(
                    image,
                    nana_ui_core::BackgroundImage::Url { url, .. }
                        if url == "pkg:base/paper.png"
                ))
        )),
        "inherited CSS background URL must be package-qualified: {:?}",
        patch.style_ops
    );
}

#[test]
fn css_keyframes_animate_the_host_dialogue_surface() {
    let skin = skin(
        r#"
@keyframes reveal {
  from { opacity: 0; }
  to { opacity: 1; }
}
nana-dialogue[data-source="preview"][part="box"] {
  background: #ff0000;
  animation: reveal 2000ms linear infinite;
}
"#,
    );
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let ctx = BoxCtx {
        skin,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    let id = DocumentId::new(1).unwrap();
    let mut document = nana_ui::runtime::RuntimeDocument::new(id);
    let line = Document::plain("Animated");
    document
        .context_mut()
        .mount_view_root(id, move || preview_box(ui.stage, ctx.clone(), &line))
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 180, 120).unwrap();
    session.set_clear(Some([0.0; 4]));
    let red = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[0])
            .max()
            .unwrap_or(0)
    };
    let early = red(&session.screenshot_rgba().unwrap().1);
    let now = session.document_mut().context_mut().animation_now() + Duration::from_millis(800);
    session.document_mut().context_mut().advance_animations(now);
    session.document_mut().sync_presentation_clock(now);
    session.flush().unwrap();
    let late = red(&session.screenshot_rgba().unwrap().1);
    assert!(
        late > early.saturating_add(80),
        "host Surface must preserve compiled CSS animation: early={early}, late={late}"
    );
}
