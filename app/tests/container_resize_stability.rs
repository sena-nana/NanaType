use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui::runtime::view::signal;
use nana_ui::runtime::{DocumentId, RuntimeDocument};
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::dialogue::Source as DialogueSource;
use nanatype::ui::scene::{SceneInput, render_scene};
use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;
use nanatype_template::{TemplateSpec, compile_sfc};

fn leak(value: &str) -> &'static [u8] {
    Box::leak(value.as_bytes().to_vec().into_boxed_slice())
}

fn skin(css: &str) -> Arc<PreparedSkin> {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.container-resize"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "template"]
"#,
    );
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&[
        ("package.toml", package),
        ("skin.ntcss", leak(css)),
    ]));
    nanatype_skin::load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("container-query skin loads")
        .skin
}

fn template(source: &str) -> Arc<TemplateSpec> {
    let mut spec = compile_sfc("container.vue", source)
        .unwrap_or_else(|errors| panic!("template must compile: {errors:?}"))
        .spec;
    spec.id = "test.container-resize/container".into();
    Arc::new(spec)
}

fn scene_input(ui: Ui, template: Arc<TemplateSpec>, size: [f32; 2]) -> SceneInput {
    SceneInput {
        stage: ui.stage,
        skin: ui.display.skin.get(),
        template,
        params: Arc::new(BTreeMap::new()),
        urls: ui.display.asset_urls.get(),
        media: ui.scene.media_scene,
        lyrics: ui.scene.lyrics_scene,
        display: ui.display.display,
        history: ui.history.rows,
        size: signal(size),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: DialogueSource::Display,
        script_package: Some("test.container-resize".into()),
        force_universal: false,
    }
}

fn mount_scene(ui: Ui, template: Arc<TemplateSpec>, viewport: (u32, u32)) -> RuntimeAgentSession {
    let input = scene_input(ui, template, [viewport.0 as f32, viewport.1 as f32]);
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    document
        .context_mut()
        .mount_view_root(id, move || render_scene(input.clone()))
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, viewport.0, viewport.1).unwrap();
    session.set_clear(Some([0.0; 4]));
    session
}

fn has_color(pixels: &[u8], color: [u8; 3]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[0..3] == color)
}

fn count_color(pixels: &[u8], color: [u8; 3]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0..3] == color)
        .count()
}

fn screenshot(session: &mut RuntimeAgentSession) -> Vec<u8> {
    session.screenshot_rgba().unwrap().1
}

fn stable_id_for_label(session: &RuntimeAgentSession, label: &str) -> Option<u64> {
    session
        .accessibility_dump()
        .into_iter()
        .find(|node| node.label.as_deref() == Some(label) || node.value.as_deref() == Some(label))
        .map(|node| node.id)
}

fn focused_id(session: &RuntimeAgentSession) -> Option<u64> {
    session
        .accessibility_dump()
        .into_iter()
        .find(|node| node.focused)
        .map(|node| node.id)
}

#[test]
fn container_resize_restyles_without_rebuilding_component_or_slots() {
    let css = r#"
nana-frame {
  background: transparent;
}
nana-card {
  container-name: card;
  container-type: inline-size;
}
nana-card[part="surface"] {
  background: #1144aa;
}
@container card (min-width: 400px) {
  nana-card[part="surface"] {
    background: #22cc55;
  }
  nana-badge[part="surface"] {
    background: #cc3399;
  }
}
nana-badge[part="surface"] {
  background: #aa7722;
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Column width="fill" height="fill">
    <NanaCard width="fill" height="100px">
      <NanaFrame id="focus-target" width="80px" height="32px" @click="tap" />
    </NanaCard>
    <NanaBadge label="stable-badge" width="120px" height="24px" />
  </Column>
</template>
"#,
    );
    let mut session = mount_scene(ui, template, (320, 220));
    let initial = screenshot(&mut session);
    assert!(
        has_color(&initial, [0x11, 0x44, 0xaa]),
        "the 320px card starts below the 400px container threshold: blue={} green={} brown={}",
        count_color(&initial, [0x11, 0x44, 0xaa]),
        count_color(&initial, [0x22, 0xcc, 0x55]),
        count_color(&initial, [0xaa, 0x77, 0x22]),
    );
    assert!(
        !has_color(&initial, [0x22, 0xcc, 0x55]),
        "the container-query override must be inactive before resize"
    );
    assert!(
        has_color(&initial, [0xaa, 0x77, 0x22]),
        "the unrelated badge keeps its base surface"
    );

    let badge_before =
        stable_id_for_label(&session, "stable-badge").expect("badge label in accessibility tree");
    let mut focused_before = None;
    for _ in 0..4 {
        session.key_press("Tab", "Tab", Default::default()).unwrap();
        focused_before = focused_id(&session);
        if focused_before.is_some() {
            break;
        }
    }
    let focused_before = focused_before.expect("slot child receives keyboard focus");

    AgentSession::set_viewport(&mut session, 520, 220, 1.0).unwrap();
    let resized = screenshot(&mut session);
    assert!(
        has_color(&resized, [0x22, 0xcc, 0x55]),
        "after resize the card surface must switch to the container-query colour"
    );
    assert!(
        !has_color(&resized, [0x11, 0x44, 0xaa]),
        "the old card colour must be replaced, not layered underneath"
    );
    assert!(
        has_color(&resized, [0xaa, 0x77, 0x22]),
        "the sibling badge is outside the named card container and must not match"
    );
    assert!(
        !has_color(&resized, [0xcc, 0x33, 0x99]),
        "the named query must not leak into the unrelated sibling component"
    );
    assert_eq!(
        focused_id(&session),
        Some(focused_before),
        "resizing must preserve the focused slot child and its stable node id"
    );
    assert_eq!(
        stable_id_for_label(&session, "stable-badge"),
        Some(badge_before),
        "an unrelated sibling component must not be rebuilt by the card resize"
    );
}

#[test]
fn container_resize_restyles_an_inner_part_without_replacing_slot_content() {
    let css = r#"
nana-frame {
  background: transparent;
}
nana-card {
  container-name: card;
  container-type: inline-size;
}
nana-card[part="body"] {
  background: #1144aa;
}
@container card (min-width: 400px) {
  nana-card[part="body"] {
    background: #22cc55;
  }
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Column width="fill" height="fill">
    <NanaCard width="fill" height="100px">
      <NanaFrame id="focus-target" width="80px" height="32px" @click="tap" />
    </NanaCard>
  </Column>
</template>
"#,
    );
    let mut session = mount_scene(ui, template, (320, 220));
    let initial = screenshot(&mut session);
    assert!(has_color(&initial, [0x11, 0x44, 0xaa]));
    for _ in 0..4 {
        session.key_press("Tab", "Tab", Default::default()).unwrap();
        if focused_id(&session).is_some() {
            break;
        }
    }
    let focused_before = focused_id(&session).expect("slot child receives keyboard focus");

    AgentSession::set_viewport(&mut session, 520, 220, 1.0).unwrap();
    let resized = screenshot(&mut session);
    assert!(has_color(&resized, [0x22, 0xcc, 0x55]));
    assert!(!has_color(&resized, [0x11, 0x44, 0xaa]));
    assert_eq!(focused_id(&session), Some(focused_before));
}
