//! Real rendering checks for the host's single resolved-part execution path.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui::runtime::view::signal;
use nana_ui::runtime::{DocumentId, RuntimeDocument};
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::dialogue::Source as DialogueSource;
use nanatype::ui::effects::sweep;
use nanatype::ui::scene::{SceneInput, render_scene};
use nanatype::ui::shader_effects;
use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;
use nanatype_template::{TemplateSpec, compile_sfc};

fn leak(value: &str) -> &'static [u8] {
    Box::leak(value.as_bytes().to_vec().into_boxed_slice())
}

fn simple_skin(css: &str) -> Arc<PreparedSkin> {
    skin_with_files(css, false)
}

fn material_skin(css: &str) -> Arc<PreparedSkin> {
    skin_with_files(css, true)
}

fn skin_with_files(css: &str, programs: bool) -> Arc<PreparedSkin> {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.part-style"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "template"]
"#,
    );
    let mut files = vec![("package.toml", package), ("skin.ntcss", leak(css))];
    if programs {
        files.push((
            "skin.toml",
            leak(
                r#"
[materials.red]
source = "red.wgsl"
params = []
textures = []

[materials.green]
source = "green.wgsl"
params = []
textures = []

[shaders.red_overlay]
source = "overlay.wgsl"
animated = false
intensity = 1.0
static_fallback = true
params = []
textures = []

[shaders.level]
source = "level.wgsl"
animated = false
intensity = 1.0
static_fallback = true

[shaders.half]
source = "half.wgsl"
animated = false
intensity = 1.0
static_fallback = true
"#,
            ),
        ));
        files.push((
            "level.wgsl",
            leak(
                "fn effect(i: EffectInput) -> vec4<f32> { return vec4(1., 0., 0., 1. - step(i.progress, i.uv.x)); }",
            ),
        ));
        files.push((
            "half.wgsl",
            leak(
                "fn effect(i: EffectInput) -> vec4<f32> { return vec4(0., 0., 1., step(i.uv.x, .5)); }",
            ),
        ));
        files.push((
            "red.wgsl",
            leak(
                "fn material(i: MaterialInput) -> vec4<f32> { return vec4<f32>(1., 0., 0., 1.); }",
            ),
        ));
        files.push((
            "green.wgsl",
            leak(
                "fn material(i: MaterialInput) -> vec4<f32> { return vec4<f32>(0., 1., 0., 1.); }",
            ),
        ));
        files.push((
            "overlay.wgsl",
            leak("fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(1., 0., 0., 1.); }"),
        ));
    }
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&files));
    nanatype_skin::load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("part-style test skin loads")
        .skin
}

fn template(source: &str) -> Arc<TemplateSpec> {
    let mut spec = compile_sfc("style.vue", source)
        .unwrap_or_else(|errors| panic!("template must compile: {errors:?}"))
        .spec;
    spec.id = "test.part-style/widget".into();
    spec.default_size = [320.0, 180.0];
    Arc::new(spec)
}

fn scene_input(ui: Ui, skin: Arc<PreparedSkin>, template: Arc<TemplateSpec>) -> SceneInput {
    SceneInput {
        stage: ui.stage,
        skin,
        template,
        params: Arc::new(BTreeMap::new()),
        urls: ui.display.asset_urls.get(),
        media: ui.scene.media_scene,
        lyrics: ui.scene.lyrics_scene,
        display: ui.display.display,
        history: ui.history.rows,
        size: signal([320.0, 180.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: DialogueSource::Display,
        script_package: Some("test.part-style".into()),
        force_universal: false,
    }
}

fn mount(
    ui: Ui,
    skin: Arc<PreparedSkin>,
    template: Arc<TemplateSpec>,
    viewport: (u32, u32),
    shaders: bool,
) -> RuntimeAgentSession {
    ui.display
        .display
        .update(|view| Arc::make_mut(view).empty = false);
    let input = scene_input(ui, skin, template);
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    document
        .context_mut()
        .mount_view_root(id, move || render_scene(input.clone()))
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, viewport.0, viewport.1).unwrap();
    session.set_clear(Some([0.0; 4]));
    session.set_gpu_renderers(sweep::renderers());
    if shaders {
        common::settle_shaders(|| {
            session.flush().unwrap();
            let _ = session.screenshot_rgba().unwrap();
        });
    }
    session
}

fn pixels(session: &mut RuntimeAgentSession) -> Vec<u8> {
    session.flush().unwrap();
    session.screenshot_rgba().unwrap().1
}

fn count(pixels: &[u8], color: [u8; 3]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0..3] == color)
        .count()
}

fn red_bounds(pixels: &[u8], width: u32) -> Option<(u32, u32, u32, u32)> {
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[0] < 80 || pixel[1] > 20 || pixel[2] > 20 {
            continue;
        }
        let x = (index as u32) % width;
        let y = (index as u32) / width;
        bounds = Some(match bounds {
            Some((min_x, min_y, max_x, max_y)) => {
                (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
            }
            None => (x, y, x, y),
        });
    }
    bounds
}

#[test]
fn kit_body_material_and_overlay_shader_render_through_one_presentation() {
    let material_css = r#"
nana-card {
  background: transparent;
}
nana-frame {
  background: transparent;
}
nana-card[part="body"] {
  width: 120px;
  height: 60px;
  background: #000000;
  -nt-material: material("red");
}
"#;
    let skin = material_skin(material_css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let view = template(
        r#"
<template>
  <NanaCard width="120px" height="60px">
    <NanaFrame width="40px" height="20px" />
  </NanaCard>
</template>
"#,
    );
    let mut session = mount(ui, skin.clone(), view, (180, 100), false);
    let image = pixels(&mut session);
    assert!(
        count(&image, [0xff, 0x00, 0x00]) > 1_000,
        "a public Kit container part must render its -nt-material"
    );

    let shader_css = r#"
nana-card {
  background: transparent;
}
nana-frame {
  background: transparent;
}
nana-card[part="body"] {
  width: 120px;
  height: 60px;
  background: #000000;
  -nt-shader: effect("red_overlay") overlay;
}
"#;
    let skin = material_skin(shader_css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let view = template(
        r#"
<template>
  <NanaCard width="120px" height="60px">
    <NanaFrame width="40px" height="20px" />
  </NanaCard>
</template>
"#,
    );
    let mut session = mount(ui, skin, view, (180, 100), true);
    let image = pixels(&mut session);
    assert!(
        shader_effects::cache_stats().programs >= 1,
        "the mounted shader must have a resident GPU pipeline"
    );
    assert!(
        count(&image, [0xff, 0x00, 0x00]) > 1_000,
        "a public Kit container part must execute its -nt-shader overlay"
    );
}

#[test]
fn template_exported_text_part_material_is_projected_into_the_host_wrapper() {
    let css = r#"
template[data-template="test.part-style/widget"][part="value"] {
  width: 90px;
  height: 36px;
  background: #000000;
  -nt-material: material("red");
}
"#;
    let skin = material_skin(css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let view = template(
        r#"
<template>
  <Text part="value">M</Text>
</template>
"#,
    );
    let mut session = mount(ui, skin, view, (140, 80), false);
    let image = pixels(&mut session);
    assert!(
        count(&image, [0xff, 0x00, 0x00]) > 1_000,
        "a template-exported text part must project -nt-material into a visible host channel"
    );
}

#[test]
fn decor_layers_stay_below_and_above_the_content() {
    let css = r#"
nana-card,
nana-card[part="surface"] {
  background: transparent;
}
nana-card[part="surface"] {
  width: 160px;
  height: 80px;
  -nt-decor: decor(layer(below), anchor(top-left), offset(0px 0px), size(160px 80px), color(#ff0000), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
  -nt-decor: decor(layer(above), anchor(center), offset(0px 0px), size(40px 40px), color(#0000ff), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
}
nana-frame[part="surface"] {
  background: #00ff00;
  border: 0;
}
"#;
    let skin = simple_skin(css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let template = template(
        r#"
<template>
  <NanaCard width="160px" height="80px">
    <NanaFrame width="100px" height="50px" />
  </NanaCard>
</template>
"#,
    );
    let mut session = mount(ui, skin, template, (200, 120), false);
    let image = pixels(&mut session);
    assert!(
        count(&image, [0xff, 0x00, 0x00]) > 1_000,
        "below decor must paint"
    );
    assert!(
        count(&image, [0x00, 0xff, 0x00]) > 1_000,
        "content must remain above below-decor"
    );
    assert!(
        count(&image, [0x00, 0x00, 0xff]) > 1_000,
        "above-decor must paint over content"
    );
}

#[test]
fn decor_none_clears_a_reactive_container_style_without_rebuilding_content() {
    let css = r#"
nana-card {
  background: transparent;
  container-type: inline-size;
}
nana-card[part="surface"] {
  width: 100%;
  height: 40px;
  background: transparent;
  -nt-decor: decor(layer(below), anchor(top-left), offset(0px 0px), size(100% 100%), color(#ff0000), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
}
@container (min-width: 400px) {
  nana-card[part="surface"] {
    -nt-decor: none;
  }
}
nana-frame[part="surface"] {
  background: #00ff00;
  border: 0;
}
"#;
    let skin = simple_skin(css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let template = template(
        r#"
<template>
  <Column width="fill" height="fill">
    <NanaCard width="fill" height="80px">
      <NanaFrame width="40px" height="20px" />
    </NanaCard>
  </Column>
</template>
"#,
    );
    let mut session = mount(ui, skin, template, (320, 160), false);
    let before = pixels(&mut session);
    assert!(
        count(&before, [0xff, 0x00, 0x00]) > 1_000,
        "the initial narrow container has the body decoration"
    );
    AgentSession::set_viewport(&mut session, 520, 160, 1.0).unwrap();
    let after = pixels(&mut session);
    assert!(
        count(&after, [0xff, 0x00, 0x00]) == 0,
        "-nt-decor: none must clear the previous CSS decoration on resize"
    );
}

#[test]
fn css_transform_opacity_and_clip_survive_the_surface_projection() {
    let transform_css = r#"
nana-card,
nana-card[part="decor"] {
  background: transparent;
}
nana-card[part="decor"] {
  width: 120px;
  height: 40px;
  -nt-decor: decor(layer(below), anchor(top-left), offset(0px 0px), size(1px 1px), color(#00000000), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
  transform: translateX(40px);
  opacity: 0.5;
}
nana-frame[part="surface"] {
  background: #ff0000;
  border: 0;
}
"#;
    let run = |css: &str| {
        let skin = simple_skin(css);
        let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
        let template = template(
            r#"
<template>
  <NanaCard width="160px" height="40px">
    <template #decor>
      <NanaFrame width="40px" height="20px" />
    </template>
  </NanaCard>
</template>
"#,
        );
        let mut session = mount(ui, skin, template, (220, 100), false);
        pixels(&mut session)
    };
    let transformed = run(transform_css);
    let (min_x, _min_y, _max_x, _max_y) =
        red_bounds(&transformed, 220).expect("the CSS transform must keep the red content visible");
    assert!(
        min_x >= 35,
        "Surface::apply must not erase the compiled CSS transform; min_x={min_x}"
    );
    let sample = transformed
        .as_chunks::<4>()
        .0
        .iter()
        .find(|pixel| pixel[0] > 80 && pixel[1] < 20 && pixel[2] < 20)
        .copied()
        .expect("transformed red pixel");
    assert!(
        sample[3] < 200 && sample[0] < 230,
        "Surface::apply must not erase CSS opacity; sample={sample:?}"
    );

    let clip_css = r#"
nana-card,
nana-card[part="decor"] {
  background: transparent;
}
nana-card[part="decor"] {
  width: 160px;
  height: 40px;
  -nt-decor: decor(layer(below), anchor(top-left), offset(0px 0px), size(1px 1px), color(#00000000), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
  clip-path: inset(0 50% 0 0);
}
nana-frame[part="surface"] {
  background: #ff0000;
  border: 0;
}
"#;
    let clipped = run(clip_css);
    let (_min_x, _min_y, max_x, _max_y) = red_bounds(&clipped, 220).expect("clipped red content");
    assert!(
        max_x < 95,
        "Surface::apply must not erase the compiled CSS clip-path; max_x={max_x}"
    );
}

#[test]
fn exported_template_part_renders_below_and_above_decor_and_shader_layers() {
    let css = r#"
template[data-template="test.part-style/widget"][part="decor"] {
  width: 120px;
  height: 60px;
  background: #000000;
  -nt-decor: decor(layer(below), anchor(top-left), offset(0px 0px), size(120px 60px), color(#00ff00), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
  -nt-decor: decor(layer(above), anchor(top-left), offset(0px 0px), size(40px 40px), color(#0000ff), radius(0px), rotate(0deg), opacity(1), text(""), text-color(#000000), text-size(16px), font(accent), when(always));
  -nt-shader: effect("red_overlay") overlay;
}
"#;
    let skin = material_skin(css);
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    let view = template(
        r#"
<template>
  <Column width="fill" height="fill">
    <Box part="decor" width="120px" height="60px">
      <Text>Layer probe</Text>
    </Box>
  </Column>
</template>
"#,
    );
    let mut session = mount(ui, skin, view, (180, 100), true);
    let image = pixels(&mut session);
    let red = count(&image, [0xff, 0x00, 0x00]);
    let green = count(&image, [0x00, 0xff, 0x00]);
    let blue = count(&image, [0x00, 0x00, 0xff]);
    assert!(
        red > 1_000,
        "exported template part must mount its reactive overlay shader; red={red} green={green} blue={blue}"
    );
    assert!(
        blue > 500,
        "above decor must remain above the overlay shader"
    );
    assert_eq!(
        green, 0,
        "below decor must be covered by the opaque overlay shader"
    );
}

/// A skin draws one widget as its own object and leaves the others alone.
#[test]
fn a_widget_is_addressed_through_its_template() {
    let skin = simple_skin(
        r#"
nana-frame[part="surface"],
nana-progress[part="surface"],
nana-progress[part="fill"] {
  background: #0000ff;
  border-width: 0px;
  border-radius: 0px;
}
template[data-template="nanatype.clock"] nana-frame[part="surface"] {
  background: #ff0000;
}
template[data-template="nanatype.clock"] nana-progress[part="track"] {
  min-height: 20px;
}
template[data-template="nanatype.clock"] nana-progress[part="surface"],
template[data-template="nanatype.clock"] nana-progress[part="fill"] {
  background: #00ff00;
}
"#,
    );
    let render = |id: &str| {
        let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
        let mut view = (*template(
            r#"
<template>
  <NanaFrame width="160px" height="80px">
    <NanaProgress width="100px" :value="1" thickness="4" />
  </NanaFrame>
</template>
"#,
        ))
        .clone();
        view.id = id.into();
        let mut session = mount(ui, skin.clone(), Arc::new(view), (200, 120), false);
        pixels(&mut session)
    };
    let clock = render("nanatype.clock");
    assert!(
        count(&clock, [0xff, 0x00, 0x00]) > 1_000,
        "the clock takes its own surface"
    );
    let meter = count(&clock, [0x00, 0xff, 0x00]);
    assert!(
        meter > 100 * 15,
        "min-height must raise a 4px meter to 20px, got {meter} pixels"
    );
    let other = render("nanatype.countdown");
    assert_eq!(count(&other, [0xff, 0x00, 0x00]), 0);
    assert_eq!(count(&other, [0x00, 0xff, 0x00]), 0);
}

/// A program on a meter's track reads how far the meter has come, and one on a
/// part that paints nothing owns that part's outline.
#[test]
fn a_program_reads_the_meter_and_owns_an_unpainted_part() {
    let render = |value: f32| {
        let skin = material_skin(
            r#"
nana-frame[part="surface"] {
  background-color: #00000000;
  border-width: 0px;
  -nt-shader: effect("half") fill;
}
nana-progress[part="surface"] {
  background-color: #00000000;
  border-radius: 0px;
  -nt-shader: effect("level") overlay;
}
nana-progress[part="fill"] {
  background-color: #00000000;
}
"#,
        );
        let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
        let view = template(&format!(
            r#"
<template>
  <NanaFrame width="160px" height="80px">
    <NanaProgress width="100px" :value="{value}" thickness="20" />
  </NanaFrame>
</template>
"#
        ));
        let mut session = mount(ui, skin, view, (200, 120), true);
        pixels(&mut session)
    };
    let red = |value| count(&render(value), [0xff, 0x00, 0x00]) as f32;
    let full = red(1.);
    assert!(full > 1_500., "the track's program must draw, got {full}");
    let quarter = red(0.25) / full;
    assert!((0.2..0.3).contains(&quarter), "a quarter drew {quarter}");
    assert_eq!(red(0.), 0.);
    let frame = count(&render(0.), [0x00, 0x00, 0xff]);
    assert!(
        (5_000..7_500).contains(&frame),
        "the program covers half of an unpainted frame, got {frame}"
    );
}
