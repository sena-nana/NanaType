mod common;

use std::sync::Arc;
use std::time::Duration;

use nana_ui::runtime::view::IntoView;
use nana_ui::runtime::{DocumentId, RuntimeDocument};
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::dialogue::{BoxCtx, Source, dialogue_box, preview_box};
use nanatype_core::{DisplayExit, DisplayView, Reveal, SegmentReveal};
use nanatype_model::{Document, Entrance, EntranceKind};
use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;

fn leak(value: &str) -> &'static [u8] {
    Box::leak(value.as_bytes().to_vec().into_boxed_slice())
}

fn skin(css: &str, manifest: Option<&str>) -> Arc<PreparedSkin> {
    let package = leak(
        r##"
format = 1
schema = 6
id = "test.dialogue-geometry"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"##,
    );
    let mut paths = vec![("package.toml", package), ("skin.ntcss", leak(css))];
    if let Some(manifest) = manifest {
        paths.push(("skin.toml", leak(manifest)));
    }
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&paths));
    nanatype_skin::load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("dialogue geometry skin loads")
        .skin
}

fn mount(
    viewport: (u32, u32),
    view: impl FnOnce() -> nana_ui::runtime::view::AnyView + 'static,
) -> RuntimeAgentSession {
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    document.context_mut().mount_view_root(id, view).unwrap();
    let mut session = RuntimeAgentSession::new(document, viewport.0, viewport.1).unwrap();
    session.set_clear(Some([0.0; 4]));
    session.set_gpu_renderers(nanatype::ui::effects::renderers());
    session
}

fn stable_screenshot(
    viewport: (u32, u32),
    view: impl FnOnce() -> nana_ui::runtime::view::AnyView + 'static,
) -> Vec<u8> {
    let mut session = mount(viewport, view);
    // First layout publishes the root's measured size; the second frame paints
    // the CSS cascade selected for that viewport.
    session.flush().unwrap();
    let _ = session.screenshot_rgba().unwrap();
    session.flush().unwrap();
    let _ = session.screenshot_rgba().unwrap();
    session.flush().unwrap();
    session.screenshot_rgba().unwrap().1
}

fn preview_pixels(skin: Arc<PreparedSkin>, viewport: (u32, u32)) -> Vec<u8> {
    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), Locale::EnUs);
    ui.display.size.set([viewport.0 as f32, viewport.1 as f32]);
    let ctx = BoxCtx {
        skin,
        urls: Arc::default(),
        source: Source::Preview,
        preview_name: "Nana".into(),
    };
    stable_screenshot(viewport, move || {
        let line = Document::plain("Hello");
        preview_box(ui.stage, ctx.clone(), &line)
    })
}

fn display_ui(skin: Arc<PreparedSkin>, continue_indicator: bool) -> Ui {
    let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::EnUs);
    let doc = Document::plain("Hello");
    let units = doc.unit_count() as u32;
    let mut view = DisplayView::empty(Entrance {
        kind: EntranceKind::None,
        ms: 0,
    });
    view.revision = 1;
    view.doc = Arc::new(doc);
    view.speaker.name = "Nana".into();
    view.reveal = Reveal::full(units);
    view.continue_indicator = continue_indicator;
    view.empty = false;
    ui.display.display.set(Arc::new(view));
    ui
}

fn display_pixels(
    skin: Arc<PreparedSkin>,
    viewport: (u32, u32),
    continue_indicator: bool,
) -> Vec<u8> {
    let ui = display_ui(skin, continue_indicator);
    ui.display.size.set([viewport.0 as f32, viewport.1 as f32]);
    stable_screenshot(viewport, move || dialogue_box(ui.stage, Source::Display))
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
    count: usize,
}

impl Bounds {
    fn width(self) -> u32 {
        self.max_x.saturating_sub(self.min_x) + 1
    }

    fn height(self) -> u32 {
        self.max_y.saturating_sub(self.min_y) + 1
    }
}

fn bounds(pixels: &[u8], width: u32, mut matches: impl FnMut([u8; 4]) -> bool) -> Option<Bounds> {
    let mut out: Option<Bounds> = None;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if !matches(*pixel) {
            continue;
        }
        let x = index as u32 % width;
        let y = index as u32 / width;
        out = Some(match out {
            None => Bounds {
                min_x: x,
                min_y: y,
                max_x: x,
                max_y: y,
                count: 1,
            },
            Some(mut b) => {
                b.min_x = b.min_x.min(x);
                b.min_y = b.min_y.min(y);
                b.max_x = b.max_x.max(x);
                b.max_y = b.max_y.max(y);
                b.count += 1;
                b
            }
        });
    }
    out
}

fn red(p: [u8; 4]) -> bool {
    p[0] > 220 && p[1] < 50 && p[2] < 50 && p[3] > 200
}

fn green(p: [u8; 4]) -> bool {
    p[1] > 220 && p[0] < 50 && p[2] < 50 && p[3] > 200
}

fn magenta(p: [u8; 4]) -> bool {
    p[0] > 220 && p[2] > 220 && p[1] < 60 && p[3] > 200
}

fn cyan(p: [u8; 4]) -> bool {
    p[1] > 180 && p[2] > 180 && p[0] < 80 && p[3] > 150
}

fn near(actual: i64, expected: i64, tolerance: i64) -> bool {
    (actual - expected).abs() <= tolerance
}

#[test]
fn box_margin_width_and_media_container_queries_come_from_compiled_css() {
    let skin = skin(
        r##"
nana-dialogue[part="root"] {
  container-name: chat-box;
  container-type: inline-size;
}
nana-dialogue[data-source="preview"][part="box"] {
  background: #ff0000;
  border-radius: 0;
  width: 240px;
  margin: 18px 30px 12px 46px;
}
@media (max-width: 360px) {
  nana-dialogue[data-source="preview"][part="box"] {
    width: 180px;
  }
}
@container chat-box (max-width: 300px) {
  nana-dialogue[data-source="preview"][part="box"] {
    width: 120px;
  }
}
"##,
        Some(
            r##"
[dialogue]
overscan = 0.0
region = [360.0, 180.0]

[dialogue.nameplate]
visible = false
"##,
        ),
    );

    for (viewport, expected_width) in [(420, 240), (350, 180), (280, 120)] {
        let pixels = preview_pixels(skin.clone(), (viewport, 180));
        let bbox = bounds(&pixels, viewport, red).expect("box background is painted");
        assert!(
            near(bbox.width() as i64, expected_width, 3),
            "{viewport}px viewport: CSS box width; bbox={bbox:?}"
        );
        let available = viewport as i64 - 46 - 30;
        let expected_x = 46 + (available - expected_width) / 2;
        assert!(
            near(bbox.min_x as i64, expected_x, 4),
            "{viewport}px viewport: CSS margin centering; bbox={bbox:?}"
        );
        assert!(
            near(bbox.height() as i64, 150, 3),
            "{viewport}px viewport: CSS top/bottom margins; bbox={bbox:?}"
        );
    }
}

#[test]
fn nameplate_anchor_offset_padding_rotate_and_visibility_follow_css() {
    let manifest = r##"
[dialogue]
overscan = 0.0
region = [360.0, 180.0]

[dialogue.nameplate]
visible = false
anchor = "top_left"
offset = [0.0, 0.0]
"##;
    let base_css = r##"
nana-dialogue[data-source="preview"][part="nameplate"] {
  display: flex;
  align-self: end;
  justify-self: end;
  transform: translate(-24px, -18px) rotate(ROTATEdeg);
}
nana-dialogue[data-source="preview"][part="nameplate-surface"] {
  background: #ff00ff;
  padding: 16px 28px;
  border-radius: 0;
}
nana-dialogue[data-source="preview"][part="nameplate-text"] {
  color: #00ffff;
  font-size: 18px;
}
"##;

    let flat = preview_pixels(
        skin(&base_css.replace("ROTATE", "0"), Some(manifest)),
        (360, 180),
    );
    let flat_bounds = bounds(&flat, 360, magenta).expect("CSS nameplate background is painted");
    assert!(
        flat_bounds.width() > 70 && flat_bounds.height() > 40,
        "CSS padding makes the plate: {flat_bounds:?}"
    );
    assert!(
        near(flat_bounds.max_x as i64, 336, 5) && near(flat_bounds.max_y as i64, 162, 5),
        "CSS bottom-right anchor + translate offset controls the plate: {flat_bounds:?}"
    );
    assert!(
        bounds(&flat, 360, cyan).is_some(),
        "CSS nameplate-text color is rendered"
    );

    let rotated = preview_pixels(
        skin(&base_css.replace("ROTATE", "30"), Some(manifest)),
        (360, 180),
    );
    let rotated_bounds = bounds(&rotated, 360, magenta).expect("rotated CSS nameplate is painted");
    assert!(
        rotated_bounds.height() > flat_bounds.height() + 8,
        "CSS rotate must change the rendered plate geometry: flat={flat_bounds:?} rotated={rotated_bounds:?}"
    );
}

#[test]
fn portrait_position_visibility_and_responsive_size_follow_css() {
    let manifest = r##"
[dialogue]
overscan = 0.0
region = [360.0, 180.0]

[dialogue.portrait]
visible = false
side = "right"
"##;
    let css = r##"
nana-dialogue[data-source="display"][part="portrait"] {
  display: flex;
  width: 80px;
  height: 50px;
  left: 30px;
  top: 40px;
  background: #00ff00;
  border-radius: 0;
}
@media (max-width: 300px) {
  nana-dialogue[data-source="display"][part="portrait"] {
    width: 44px;
    height: 30px;
    left: 12px;
    top: 16px;
  }
}
"##;
    let wide = display_pixels(skin(css, Some(manifest)), (360, 180), false);
    let bbox = bounds(&wide, 360, green).expect("CSS portrait is shown with its fill");
    assert!(
        near(bbox.width() as i64, 80, 3)
            && near(bbox.height() as i64, 50, 3)
            && near(bbox.min_x as i64, 30, 3)
            && near(bbox.min_y as i64, 40, 3),
        "CSS portrait size/position replaces TOML: {bbox:?}"
    );

    let narrow = display_pixels(skin(css, Some(manifest)), (280, 160), false);
    let narrow_bbox = bounds(&narrow, 280, green).expect("responsive portrait is shown");
    assert!(
        near(narrow_bbox.width() as i64, 44, 3)
            && near(narrow_bbox.height() as i64, 30, 3)
            && near(narrow_bbox.min_x as i64, 12, 3)
            && near(narrow_bbox.min_y as i64, 16, 3),
        "@media must drive portrait geometry: {narrow_bbox:?}"
    );

    let hidden_css = r##"
nana-dialogue[data-source="display"][part="portrait"] {
  display: none;
  width: 80px;
  height: 50px;
  left: 30px;
  top: 40px;
  background: #00ff00;
}
"##;
    let hidden_manifest = manifest.replace("visible = false", "visible = true");
    let hidden = display_pixels(skin(hidden_css, Some(&hidden_manifest)), (360, 180), false);
    assert!(
        bounds(&hidden, 360, green).is_none(),
        "CSS display:none must hide the optional portrait part"
    );
}

#[test]
fn continue_anchor_offset_and_motion_follow_css() {
    let manifest = r##"
[dialogue]
overscan = 0.0
region = [360.0, 180.0]

[dialogue.continue]
glyph = "V"
anchor = "top_left"
offset = [0.0, 0.0]
motion = "none"
bob_px = 0.0
"##;
    let css = r##"
nana-dialogue[data-source="display"][part="continue"] {
  align-self: end;
  justify-self: end;
  transform: translate(-30px, -20px);
  -nt-motion: none;
}
nana-dialogue[data-source="display"][part="continue-mark"] {
  color: #00ff00;
  font-size: 28px;
}
"##;
    let pixels = display_pixels(skin(css, Some(manifest)), (360, 180), true);
    let bbox = bounds(&pixels, 360, green).expect("CSS continue glyph is painted");
    assert!(
        near(bbox.max_x as i64, 330, 7) && near(bbox.max_y as i64, 160, 8),
        "CSS bottom-right anchor + translate offset controls continue: {bbox:?}"
    );
    assert!(
        bounds(&pixels, 360, red).is_none(),
        "nothing else paints the glyph"
    );

    let motion_skin = skin(
        r##"
nana-dialogue[data-source="display"][part="continue"] {
  align-self: end;
  justify-self: end;
  transform: translate(-30px, -20px);
  -nt-motion: blink 200ms;
}
nana-dialogue[data-source="display"][part="continue-mark"] {
  color: #00ff00;
  font-size: 28px;
}
"##,
        Some(manifest),
    );
    let static_skin = skin(css, Some(manifest));
    let capture_after = |skin: Arc<PreparedSkin>| -> Vec<u8> {
        let ui = display_ui(skin, true);
        ui.display.size.set([360.0, 180.0]);
        let mut session = common::session().mount_at(1_000, 360, 180, move || {
            dialogue_box(ui.stage, Source::Display).into_any()
        });
        session.set_clear(Some([0.0; 4]));
        session.flush().unwrap();
        let t = Duration::from_millis(110);
        session.document_mut().context_mut().advance_animations(t);
        session.document_mut().sync_presentation_clock(t);
        session.flush().unwrap();
        session.screenshot_rgba().unwrap().1
    };
    let dim = capture_after(motion_skin);
    let bright = capture_after(static_skin);
    let energy = |pixels: &[u8]| -> u64 {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[1] > pixel[0] && pixel[1] > pixel[2])
            .map(|pixel| u64::from(pixel[1]) + u64::from(pixel[3]))
            .sum()
    };
    assert!(
        energy(&bright) > energy(&dim) * 2,
        "CSS -nt-motion blink must suppress the continue glyph at half period: bright={} dim={}",
        energy(&bright),
        energy(&dim)
    );
}

/// `background` of the box for every value of the states a line goes through.
#[test]
fn the_box_follows_the_states_of_the_line() {
    let skin = skin(
        r##"
nana-dialogue[part="box"] { background: #808080; }
nana-dialogue[data-phase="typing"][part="box"] { background: #ff0000; }
nana-dialogue[data-phase="settled"][part="box"] { background: #00ff00; }
nana-dialogue[data-phase="exiting"][data-exit="fade"][part="box"] { background: #00ffff; }
nana-dialogue[data-overflowing="true"][part="box"] { background: #ff00ff; }
nana-dialogue[data-overflowing="true"][part="body"] { font-size: 11px; }
"##,
        None,
    );
    let viewport = (320, 160);
    let ui = display_ui(skin, false);
    let stage = ui.stage;
    let show = |edit: &dyn Fn(&mut DisplayView)| {
        let mut view = (*stage.display.display.get_untracked()).clone();
        edit(&mut view);
        view.revision += 1;
        stage.display.display.set(Arc::new(view));
    };
    stage.display.now.set(1_000);
    show(&|view| {
        view.reveal = Reveal {
            visible_from: 0,
            shown: 0,
            hidden_from: 5,
            segment: Some(SegmentReveal {
                origin_ms: 1_000,
                start: 0,
                reveal_ms: vec![0, 100, 200, 300, 400].into(),
            }),
            unit_times: None,
        };
    });
    let mut session = mount(viewport, move || dialogue_box(stage, Source::Display));
    let mut count = |matches: fn([u8; 4]) -> bool| {
        for _ in 0..2 {
            session.flush().unwrap();
            session.screenshot_rgba().unwrap();
        }
        let pixels = session.screenshot_rgba().unwrap().1;
        bounds(&pixels, viewport.0, matches).map_or(0, |b| b.count)
    };
    assert!(count(red) > 5_000, "typing");

    // The glyphs have no intro, yet the skin still gets the frame it settles in.
    assert!(nanatype::ui::dialogue::frame_demand(stage, 1_390).tick_clock);
    let node = stage.display.text_node.get_untracked();
    stage.display.now.set(1_400);
    assert!(count(green) > 5_000, "settled");
    assert!(!nanatype::ui::dialogue::frame_demand(stage, 2_000).tick_clock);
    assert_eq!(
        stage.display.text_node.get_untracked(),
        node,
        "a state the body does not style keeps its text node"
    );

    stage.display.text_overflowing.set(true);
    assert!(count(magenta) > 5_000, "overflowing");
    assert_ne!(
        stage.display.text_node.get_untracked(),
        node,
        "the body is restyled too"
    );
    stage.display.text_overflowing.set(false);

    stage.display.now.set(3_000);
    show(&|view| {
        view.exit = Some(DisplayExit::Fade {
            at_ms: 3_000,
            ms: 60_000,
        });
    });
    assert!(count(cyan) > 5_000, "exiting");
}

#[test]
fn a_skin_without_line_states_asks_for_no_frames_of_its_own() {
    let ui = display_ui(
        skin("nana-dialogue[part=\"box\"] { color: red; }", None),
        false,
    );
    let stage = ui.stage;
    let mut view = (*stage.display.display.get_untracked()).clone();
    view.reveal.segment = Some(SegmentReveal {
        origin_ms: 1_000,
        start: 0,
        reveal_ms: vec![0, 400].into(),
    });
    view.reveal.shown = 0;
    stage.display.display.set(Arc::new(view));
    stage
        .display
        .track
        .see(stage.display.display.get_untracked(), 0);
    assert!(!nanatype::ui::dialogue::frame_demand(stage, 1_100).tick_clock);
}

/// The skins whose box answers the line: it changes while a line types and as
/// it leaves, and a `transition` eases it there rather than jumping. Measured
/// on coverage alone, which the lettering inside the box does not touch.
#[test]
fn builtin_boxes_move_with_the_line() {
    fn coverage(pixels: &[u8]) -> f64 {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f64::from(p[3]))
            .sum()
    }
    /// The height the sheet's weight rests at, from the top of the window.
    fn depth(pixels: &[u8]) -> f64 {
        let moment: f64 = pixels
            .as_chunks::<{ 640 * 4 }>()
            .0
            .iter()
            .enumerate()
            .map(|(y, row)| y as f64 * coverage(row))
            .sum();
        moment / coverage(pixels)
    }
    // Each measure falls from typing to settled to exiting.
    type Measure = fn(&[u8]) -> f64;
    let skins: [(&str, bool, Measure); 3] = [
        ("terminal", false, coverage),
        ("bubble", true, coverage),
        ("love_letter", true, |pixels| -depth(pixels)),
    ];
    for (id, eases, measure) in skins {
        let skin = common::skin(&format!("nanatype.{id}"));
        let viewport = (640, 240);
        let ui = display_ui(skin, false);
        let stage = ui.stage;
        let show = |edit: &dyn Fn(&mut DisplayView)| {
            let mut view = (*stage.display.display.get_untracked()).clone();
            edit(&mut view);
            view.revision += 1;
            stage.display.display.set(Arc::new(view));
        };
        stage.display.now.set(1_000);
        show(&|view| {
            view.reveal = Reveal {
                visible_from: 0,
                shown: 0,
                hidden_from: 5,
                segment: Some(SegmentReveal {
                    origin_ms: 1_000,
                    start: 0,
                    reveal_ms: vec![0, 100, 200, 300, 400].into(),
                }),
                unit_times: None,
            };
        });
        let mut session = mount(viewport, move || dialogue_box(stage, Source::Display));
        let mut clock = Duration::ZERO;
        let mut frame = |advance: u64| {
            clock += Duration::from_millis(advance);
            session.flush().unwrap();
            session
                .document_mut()
                .context_mut()
                .advance_animations(clock);
            session.document_mut().sync_presentation_clock(clock);
            session.flush().unwrap();
            session.screenshot_rgba().unwrap().1
        };
        // The artwork decodes off the UI thread.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while coverage(&frame(0)) < 5e6 {
            assert!(std::time::Instant::now() < deadline, "{id}: no artwork");
            std::thread::sleep(Duration::from_millis(10));
        }
        let typing = frame(1_000);
        stage.display.now.set(4_000);
        frame(0);
        let easing = frame(90);
        let settled = frame(1_000);
        show(&|view| {
            view.exit = Some(DisplayExit::Fade {
                at_ms: 4_000,
                ms: 60_000,
            });
        });
        frame(0);
        let exiting = frame(1_000);
        let [t, e, s, x] = [&typing, &easing, &settled, &exiting].map(|p| measure(p));
        assert!(t > s && s > x, "{id}: {t} > {s} > {x}");
        if eases {
            assert!(t > e && e > s, "{id} eases: {t} > {e} > {s}");
        }
    }
}

/// The box's transform and opacity take the whole frame, once.
#[test]
fn the_box_transform_and_opacity_apply_once() {
    let viewport = (320, 160);
    let plain =
        r##"nana-dialogue[part="box"] { background: #ff0000; border-width: 0; box-shadow: none; "##;
    for source in [Source::Display, Source::Preview] {
        let render = |more: &str| {
            let skin = skin(&format!("{plain}{more} }}"), None);
            match source {
                Source::Display => display_pixels(skin, viewport, false),
                Source::Preview => preview_pixels(skin, viewport),
            }
        };
        let at = |pixels: &[u8]| bounds(pixels, viewport.0, |p| p[0] > 60 && p[1] < 40).unwrap();
        let still = at(&render(""));
        let moved = at(&render("transform: translate(10px, 0);"));
        assert!(
            near(i64::from(moved.min_x), i64::from(still.min_x) + 10, 1),
            "{source:?}: {still:?} -> {moved:?}"
        );
        let faded = render("opacity: 0.5;");
        let center = ((viewport.1 / 2 * viewport.0 + viewport.0 / 2) * 4) as usize;
        let alpha = faded[center + 3];
        assert!(near(i64::from(alpha), 128, 3), "{source:?}: {alpha}");
    }
}

/// `background-color` eases on the box itself.
#[test]
fn the_box_background_eases() {
    let skin = skin(
        r##"
nana-dialogue[part="box"] { background-color: #00ff00; transition: background-color 400ms linear; }
nana-dialogue[data-overflowing="true"][part="box"] { background-color: #ff0000; }
"##,
        None,
    );
    let viewport = (320, 160);
    let stage = display_ui(skin, false).stage;
    let mut session = mount(viewport, move || dialogue_box(stage, Source::Display));
    let mut clock = Duration::ZERO;
    let mut center = |advance: u64| {
        clock += Duration::from_millis(advance);
        session.flush().unwrap();
        session
            .document_mut()
            .context_mut()
            .advance_animations(clock);
        session.document_mut().sync_presentation_clock(clock);
        session.flush().unwrap();
        let at = ((viewport.1 / 2 * viewport.0 + viewport.0 / 2) * 4) as usize;
        let pixels = session.screenshot_rgba().unwrap().1;
        [pixels[at], pixels[at + 1]]
    };
    center(0);
    assert_eq!(center(1_000), [0, 255]);
    stage.display.text_overflowing.set(true);
    center(0);
    let [red, green] = center(200);
    assert!(red > 40 && green > 40, "halfway: {red} {green}");
    assert_eq!(center(1_000), [255, 0]);
}
