use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui::runtime::view::signal;
use nana_ui::runtime::{DocumentId, RuntimeDocument};
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::dialogue::Source as DialogueSource;
use nanatype::ui::scene::{
    LyricLineItem, LyricsSceneState, MediaSceneState, SceneInput, render_scene,
};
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
id = "test.hostparts"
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
        .expect("template-part CSS skin loads")
        .skin
}

fn template(source: &str) -> Arc<TemplateSpec> {
    let mut spec = compile_sfc("widget.vue", source)
        .unwrap_or_else(|errors| panic!("template must compile: {errors:?}"))
        .spec;
    spec.id = "test.hostparts/widget".into();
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
        script_package: Some("test.hostparts".into()),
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

fn screenshot(session: &mut RuntimeAgentSession) -> Vec<u8> {
    session.screenshot_rgba().unwrap().1
}

#[test]
fn template_part_condition_drives_visible_state_and_pixels() {
    let css = r#"
template[data-template="test.hostparts/widget"][part="card"] {
  width: 120px;
  height: 60px;
  background: #112233;
}
template[data-template="test.hostparts/widget"][part="card"][data-visible="true"] {
  background: #00ff00;
}
template[data-template="test.hostparts/widget"][part="card"][data-visible="false"] {
  background: #0000ff;
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Box part="card" surface="transparent" v-if="media.has_track">
    <Text>Playing</Text>
  </Box>
</template>
"#,
    );
    let mut session = mount_scene(ui, template, (320, 180));
    let hidden = screenshot(&mut session);
    assert!(
        !has_color(&hidden, [0x00, 0xff, 0x00]) && !has_color(&hidden, [0x00, 0x00, 0xff]),
        "v-if=false must keep the part out of layout and paint"
    );

    ui.scene.media_scene.set(Arc::new(MediaSceneState {
        has_track: true,
        title: "Track".into(),
        ..Default::default()
    }));
    let shown = screenshot(&mut session);
    assert!(
        has_color(&shown, [0x00, 0xff, 0x00]),
        "data-visible must reflect the live media condition once v-if is true"
    );

    ui.scene
        .media_scene
        .set(Arc::new(MediaSceneState::default()));
    let hidden_again = screenshot(&mut session);
    assert!(
        !has_color(&hidden_again, [0x00, 0xff, 0x00]),
        "the part must leave layout again when its condition turns false"
    );
}

#[test]
fn template_part_interaction_states_are_reachable_from_nanaui_input() {
    let css = r#"
nana-frame {
  background: transparent;
}
template[data-template="test.hostparts/widget"][part="card"] {
  width: 120px;
  height: 60px;
  background: #112233;
}
template[data-template="test.hostparts/widget"][part="card"]:hover {
  background: #00ff00;
}
template[data-template="test.hostparts/widget"][part="card"]:focus {
  background: #ff0000;
}
template[data-template="test.hostparts/widget"][part="card"]:focus-visible {
  border: 4px solid #ffff00;
}
template[data-template="test.hostparts/widget"][part="card"]:active {
  background: #0000ff;
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Box part="card" surface="transparent" width="120px" height="60px">
    <NanaFrame width="120px" height="60px" @click="tap" />
  </Box>
</template>
"#,
    );
    let mut session = mount_scene(ui, template, (320, 180));
    assert!(has_color(&screenshot(&mut session), [0x11, 0x22, 0x33]));

    session.hover_xy(60.0, 30.0).unwrap();
    assert!(
        has_color(&screenshot(&mut session), [0x00, 0xff, 0x00]),
        ":hover on a template part must be driven by NanaUI pointer hover"
    );

    session.hover_xy(300.0, 170.0).unwrap();
    session.key_press("Tab", "Tab", Default::default()).unwrap();
    let focused = screenshot(&mut session);
    assert!(
        has_color(&focused, [0xff, 0x00, 0x00]),
        ":focus must follow keyboard focus inside the part"
    );
    assert!(
        has_color(&focused, [0xff, 0xff, 0x00]),
        ":focus-visible must follow keyboard-visible focus inside the part"
    );

    session
        .pointer_event(nana_ui::PointerPhase::Down, 60.0, 30.0, 0, 1)
        .unwrap();
    assert!(
        has_color(&screenshot(&mut session), [0x00, 0x00, 0xff]),
        ":active on a template part must follow NanaUI pointer press"
    );
    session
        .pointer_event(nana_ui::PointerPhase::Up, 60.0, 30.0, 0, 0)
        .unwrap();
}

#[test]
fn template_part_selected_state_comes_from_the_list_item() {
    let css = r#"
template[data-template="test.hostparts/widget"][part="row"] {
  width: 120px;
  height: 30px;
  background: #112233;
}
template[data-template="test.hostparts/widget"][part="row"]:selected {
  background: #00ff00;
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Column>
    <Box
      v-for="line in lyrics.lines"
      part="row"
      surface="transparent"
      width="120px"
      height="30px"
    />
  </Column>
</template>
"#,
    );
    ui.scene.lyrics_scene.set(Arc::new(LyricsSceneState {
        has_lyrics: true,
        has_synced: true,
        lines: Arc::new(vec![
            LyricLineItem {
                text: "Waiting".into(),
                secondary: String::new(),
                active: false,
                past: false,
                index: 0,
            },
            LyricLineItem {
                text: "Current".into(),
                secondary: String::new(),
                active: true,
                past: false,
                index: 1,
            },
        ]),
        ..Default::default()
    }));
    let mut session = mount_scene(ui, template, (320, 180));
    let pixels = screenshot(&mut session);
    let selected_green = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0..3] == [0x00, 0xff, 0x00])
        .count();
    let unselected_blue = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0..3] == [0x11, 0x22, 0x33])
        .count();
    assert!(selected_green > 1000, "the active lyric row is :selected");
    assert!(
        unselected_blue > 1000,
        "the inactive lyric row is not :selected"
    );
}

#[test]
fn template_part_named_containers_resolve_against_their_real_ancestor_boxes() {
    let css = r#"
template[data-template="test.hostparts/widget"][part="outer"] {
  width: 300px;
  height: 120px;
  container-name: outer-box;
  container-type: inline-size;
}
template[data-template="test.hostparts/widget"][part="inner"] {
  width: 120px;
  height: 60px;
  container-name: inner-box;
  container-type: inline-size;
}
template[data-template="test.hostparts/widget"][part="probe"] {
  width: 120px;
  height: 60px;
  background: #112233;
}
@container outer-box (min-width: 280px) {
  template[data-template="test.hostparts/widget"][part="probe"] {
    background: #00ff00;
  }
}
@container inner-box (min-width: 280px) {
  template[data-template="test.hostparts/widget"][part="probe"] {
    background: #0000ff;
  }
}
@container (min-width: 340px) {
  template[data-template="test.hostparts/widget"][part="probe"] {
    background: #0000ff;
  }
}
@container outer-box (min-height: 100px) {
  template[data-template="test.hostparts/widget"][part="probe"] {
    border: 4px solid #ff00ff;
  }
}
"#;
    let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Box part="outer" surface="transparent">
    <Box part="inner" surface="transparent">
      <Box part="probe" surface="transparent" />
    </Box>
  </Box>
</template>
"#,
    );
    let mut session = mount_scene(ui, template, (360, 180));
    let pixels = screenshot(&mut session);
    assert!(
        has_color(&pixels, [0x00, 0xff, 0x00]),
        "the named outer container must match through the nested inner container"
    );
    assert!(
        !has_color(&pixels, [0x00, 0x00, 0xff]),
        "neither the 120px inner container nor the 360px viewport may satisfy the outer/probe queries"
    );
    assert!(
        !has_color(&pixels, [0xff, 0x00, 0xff]),
        "an inline-size container must not answer a min-height query"
    );
}

#[test]
fn kit_named_container_queries_use_measured_boxes_not_the_viewport() {
    let css = r#"
nana-card {
  container-name: card-shell;
  container-type: inline-size;
}
@container card-shell (min-width: 300px) {
  nana-card[part="surface"] {
    background: #00ff00;
  }
}
"#;
    let render = |width: &str| {
        let ui = Ui::new(Arc::new(Settings::default()), skin(css), Locale::EnUs);
        let template = template(&format!(
            r#"
<template>
  <Row width="{width}" height="80px">
    <NanaCard width="fill" height="fill" />
  </Row>
</template>
"#
        ));
        let mut session = mount_scene(ui, template, (400, 200));
        screenshot(&mut session)
    };
    let narrow = render("240px");
    let wide = render("320px");
    assert!(
        has_color(&wide, [0x00, 0xff, 0x00]),
        "a 320px card must match its named 300px container query"
    );
    assert!(
        !has_color(&narrow, [0x00, 0xff, 0x00]),
        "a 240px card must not inherit the 400px viewport as container width"
    );
}
