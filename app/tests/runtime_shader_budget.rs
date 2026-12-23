//! Production runtime budget admission for concrete scene part trees.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use nana_ui::runtime::view::{IntoView, Signal, computed, signal};
use nana_ui::runtime::{DocumentId, RuntimeDocument};
use nana_ui_devtools::agent::RuntimeAgentSession;
use nanatype::clock;
use nanatype::ui::dialogue::{Source, dialogue_box};
use nanatype::ui::scene::{SceneInput, render_scene};
use nanatype::ui::{Ui, effects::sweep};
use nanatype_core::{DisplayView, HistoryRow, Reveal};
use nanatype_model::{
    ChatRef, ChatUser, Document, Entrance, EntranceKind, EventInfo, EventKind, HistoryItem,
    SourceId, SourceKind,
};
use nanatype_settings::Settings;
use nanatype_skin::{LoadedStyle, PreparedSkin};
use nanatype_style::{
    CompiledSkinStyle, PartRegistry, PropertyParserRegistry, ShaderBudget, StyleCompileOptions,
    StyleSource, StyleSourceFile, plan_shader_budget,
};
use nanatype_template::{
    AxisAlign, JustifyContent, KitComponent, KitDensity, NodeLayout, SizeSpec, TemplateNode,
    TemplateNodeKind, TemplateSpec, compile_sfc,
};
use nanatype_wgsl::{MaterialSpec, ShaderSpec, validate_material, validate_shader};

const STYLE: &str = r#"
nana-history[part="panel"] {
  background: #112233;
}
nana-history[part="bubble"] {
  background: #000000;
  -nt-shader: effect("mark") fill;
}
"#;

const KIT_STYLE: &str = r#"
nana-card[part="surface"] {
  background: #101010;
  -nt-shader: effect("mark") fill;
}
"#;

const MATERIAL_KIT_STYLE: &str = r#"
nana-card[part="surface"] {
  background: #101010;
  -nt-material: material("mark");
}
"#;

const HISTORY_BUDGET_STYLE: &str = r#"
nana-history[part="bubble"] {
  background: #000000;
}
nana-history[part="avatar"],
nana-history[part="bubble"] {
  -nt-shader: effect("mark") fill;
}
nana-history[part="reply-text"] {
  -nt-shader: effect("mark") overlay;
}
nana-history[part="panel"] {
  -nt-decor: decor(
    layer(above),
    anchor(top-left),
    offset(0px 0px),
    size(10px 10px),
    color(#0000ff),
    shader(effect("mark"))
  );
}
"#;

const HISTORY_EVENT_STYLE: &str = r#"
nana-history[part="bubble"] {
  background: #000000;
}
nana-history[part="bubble"],
nana-history[part="event-badge"] {
  -nt-shader: effect("mark") fill;
}
nana-history[part="event-icon"] {
  -nt-shader: effect("mark") overlay;
}
"#;

const DIALOGUE_BUDGET_STYLE: &str = r#"
nana-dialogue[part="box"] {
  background: #000000;
}
nana-dialogue[part="backdrop"],
nana-dialogue[part="box"],
nana-dialogue[part="nameplate-surface"] {
  -nt-shader: effect("mark") fill;
}
nana-dialogue[part="body"],
nana-dialogue[part="nameplate-text"],
nana-dialogue[part="continue"],
nana-dialogue[part="continue-mark"] {
  -nt-shader: effect("mark") overlay;
}
"#;

static BUDGET_TEST_LOCK: Mutex<()> = Mutex::new(());

fn budget_test_guard() -> MutexGuard<'static, ()> {
    BUDGET_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn shader_skin_with_css(budget: ShaderBudget, css: &'static str) -> Arc<PreparedSkin> {
    let registry = PartRegistry::builtin();
    let mut options = StyleCompileOptions::default();
    options.budget.shader = budget;
    let compiled = Arc::new(
        CompiledSkinStyle::compile(
            "runtime-budget/skin.ntcss",
            css,
            &registry,
            &PropertyParserRegistry::builtin(),
            options.clone(),
        )
        .expect("runtime budget stylesheet compiles"),
    );
    let program = Arc::new(
        validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }",
        )
        .expect("test shader validates"),
    );
    let material_program = Arc::new(
        validate_material(
            "fn material(i: MaterialInput) -> vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }",
            nana_ui_core::MATERIAL_ABI,
        )
        .expect("test material validates"),
    );
    let plan = plan_shader_budget(&compiled, options.budget.shader, |usage| {
        match (usage.material, usage.source) {
            (false, StyleSource::Named(name)) if name.as_ref() == "mark" => Some(program.clone()),
            (true, StyleSource::Named(name)) if name.as_ref() == "mark" => {
                Some(material_program.clone())
            }
            _ => None,
        }
    })
    .expect("static shader plan resolves");

    let base = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
        .load("nanatype.vanilla")
        .expect("builtin base skin")
        .skin;
    let mut skin = (*base).clone();
    skin.shader_programs.clear();
    skin.shaders.clear();
    skin.material_programs.clear();
    skin.materials.clear();
    skin.shader_programs.insert("mark".into(), program);
    skin.material_programs
        .insert("mark".into(), material_program);
    skin.materials.insert(
        "mark".into(),
        MaterialSpec {
            source: "mark.wgsl".into(),
            ..Default::default()
        },
    );
    skin.shaders.insert(
        "mark".into(),
        ShaderSpec {
            source: "mark.wgsl".into(),
            intensity: 1.0,
            static_fallback: true,
            ..Default::default()
        },
    );
    skin.part_registry = Arc::new(registry);
    skin.style = LoadedStyle {
        compiled,
        sources: Arc::from([StyleSourceFile {
            file: Arc::from("runtime-budget/skin.ntcss"),
            css: Arc::from(css),
        }]),
        user: None,
        resource_paths: Arc::from([]),
    };
    skin.shader_plan = Some(Arc::new(plan));
    Arc::new(skin)
}

fn rows(count: u64) -> Arc<Vec<Arc<HistoryRow>>> {
    Arc::new(
        (1..=count)
            .map(|key| {
                let text = format!("Message {key}");
                Arc::new(HistoryRow {
                    key,
                    item: HistoryItem {
                        source: SourceId::local(),
                        kind: SourceKind::Chat,
                        line: None,
                        author: format!("Viewer {key}"),
                        avatar: None,
                        doc: Document::plain(&text),
                        at: 1_700_000_000_000 + key,
                        uid: Some(format!("viewer-{key}")),
                        reply: None,
                        event: None,
                    },
                    reveal: None,
                })
            })
            .collect(),
    )
}

fn chat_rows(count: u64) -> Arc<Vec<Arc<HistoryRow>>> {
    Arc::new(
        (1..=count)
            .map(|key| {
                let text = format!("Message {key}");
                Arc::new(HistoryRow {
                    key,
                    item: HistoryItem {
                        source: SourceId::local(),
                        kind: SourceKind::Chat,
                        line: None,
                        author: format!("Viewer {key}"),
                        avatar: Some(format!("avatar-{key}.png")),
                        doc: Document::plain(&text),
                        at: 1_700_000_000_000 + key,
                        uid: Some(format!("viewer-{key}")),
                        reply: Some(Box::new(ChatRef {
                            user: ChatUser {
                                uid: format!("quoted-{key}"),
                                name: format!("Quoted {key}"),
                                avatar: None,
                            },
                            text: "Earlier message".into(),
                            kind: SourceKind::Chat,
                        })),
                        event: None,
                    },
                    reveal: None,
                })
            })
            .collect(),
    )
}

fn event_row() -> Arc<HistoryRow> {
    Arc::new(HistoryRow {
        key: 1,
        item: HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Event,
            line: None,
            author: "Supporter".into(),
            avatar: None,
            doc: Document::plain("Sent a gift"),
            at: 1_700_000_000_001,
            uid: Some("supporter".into()),
            reply: None,
            event: Some(EventInfo {
                kind: EventKind::Gift,
                amount: Some("¥10".into()),
                color: None,
            }),
        },
        reveal: None,
    })
}

fn rendered_pixels(count: u64, budget: ShaderBudget) -> Vec<u8> {
    rendered_history_with_css(rows(count), STYLE, budget)
}

fn rendered_history_with_css(
    rows: Arc<Vec<Arc<HistoryRow>>>,
    css: &'static str,
    budget: ShaderBudget,
) -> Vec<u8> {
    rendered_history_with_line(rows, css, budget, true)
}

fn rendered_history_with_line(
    rows: Arc<Vec<Arc<HistoryRow>>>,
    css: &'static str,
    budget: ShaderBudget,
    line: bool,
) -> Vec<u8> {
    let skin = shader_skin_with_css(budget, css);
    let ui = Ui::new(
        Arc::new(Settings::default()),
        skin,
        nanatype::i18n::Locale::EnUs,
    );
    ui.display
        .display
        .update(|view| Arc::make_mut(view).empty = !line);
    ui.history.rows_raw.set(rows);
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    document
        .context_mut()
        .mount_view_root(id, move || {
            nanatype::ui::scene::history_window(ui).into_any()
        })
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 520, 360).unwrap();
    session.set_gpu_renderers(sweep::renderers());
    session.flush().unwrap();
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = session.screenshot_rgba().unwrap();
    });
    session.screenshot_rgba().unwrap().1
}

fn dialogue_display(continue_indicator: bool) -> Arc<DisplayView> {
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
    Arc::new(view)
}

fn mount_dialogue_scene(budget: ShaderBudget) -> (RuntimeAgentSession, Signal<Arc<DisplayView>>) {
    let skin = shader_skin_with_css(budget, DIALOGUE_BUDGET_STYLE);
    let ui = Ui::new(
        Arc::new(Settings::default()),
        skin,
        nanatype::i18n::Locale::EnUs,
    );
    ui.display.size.set([520.0, 360.0]);
    let display = ui.display.display;
    display.set(dialogue_display(true));
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    let view = dialogue_box(ui.stage, Source::Display);
    document
        .context_mut()
        .mount_view_root(id, move || view)
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 520, 360).unwrap();
    session.set_gpu_renderers(sweep::renderers());
    (session, display)
}

fn fresh_session_pixels(session: &mut RuntimeAgentSession) -> Vec<u8> {
    session.flush().unwrap();
    session.flush().unwrap();
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = session.screenshot_rgba().unwrap();
    });
    session.flush().unwrap();
    session.screenshot_rgba().unwrap().1
}

fn card_template(cards: usize) -> TemplateSpec {
    let children = (0..cards)
        .map(|_| {
            let mut node = TemplateNode::new(TemplateNodeKind::KitComponent {
                component: KitComponent::NanaCard,
                variant: None,
                density: Some(KitDensity::Normal),
                props: BTreeMap::new(),
                slots: BTreeMap::new(),
                actions: BTreeMap::new(),
            });
            node.layout = NodeLayout {
                width: Some(SizeSpec::Px(120.0)),
                height: Some(SizeSpec::Px(80.0)),
                ..Default::default()
            };
            node
        })
        .collect();
    TemplateSpec {
        id: "runtime-budget/cards".into(),
        default_size: [520.0, 360.0],
        used_components: vec![KitComponent::NanaCard],
        root: TemplateNode::new(TemplateNodeKind::Column {
            gap: 0.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children,
        }),
        ..Default::default()
    }
}

fn rendered_card_pixels(cards: usize, budget: ShaderBudget) -> Vec<u8> {
    rendered_card_pixels_with_css(cards, budget, KIT_STYLE)
}

fn rendered_card_pixels_with_css(cards: usize, budget: ShaderBudget, css: &'static str) -> Vec<u8> {
    rendered_card_pixels_with_line(cards, budget, css, true)
}

fn rendered_card_pixels_with_line(
    cards: usize,
    budget: ShaderBudget,
    css: &'static str,
    line: bool,
) -> Vec<u8> {
    let skin = shader_skin_with_css(budget, css);
    let ui = Ui::new(
        Arc::new(Settings::default()),
        skin.clone(),
        nanatype::i18n::Locale::EnUs,
    );
    ui.display
        .display
        .update(|view| Arc::make_mut(view).empty = !line);
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    let view = render_scene(SceneInput {
        stage: ui.stage,
        skin,
        template: Arc::new(card_template(cards)),
        params: Arc::new(BTreeMap::new()),
        urls: Arc::new(HashMap::new()),
        media: ui.scene.media_scene,
        lyrics: ui.scene.lyrics_scene,
        display: ui.display.display,
        history: ui.history.rows,
        size: signal([520.0, 360.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: Source::Display,
        script_package: None,
        force_universal: false,
    });
    document
        .context_mut()
        .mount_view_root(id, move || view)
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 520, 360).unwrap();
    session.set_gpu_renderers(sweep::renderers());
    session.flush().unwrap();
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = session.screenshot_rgba().unwrap();
    });
    session.screenshot_rgba().unwrap().1
}

fn dynamic_card_template() -> Arc<TemplateSpec> {
    let mut spec = compile_sfc(
        "dynamic_cards.vue",
        r#"
<template>
  <Column width="fill" height="fill" gap="4px">
    <NanaCard v-if="overlay.is_single_line" width="120px" height="60px" />
    <NanaCard
      v-for="row in history.items"
      width="120px"
      height="60px"
    />
  </Column>
</template>
"#,
    )
    .unwrap_or_else(|errors| panic!("dynamic budget template must compile: {errors:?}"))
    .spec;
    spec.id = "runtime-budget/dynamic-cards".into();
    spec.default_size = [520.0, 360.0];
    Arc::new(spec)
}

fn dynamic_scene_pixels(session: &mut RuntimeAgentSession) -> Vec<u8> {
    session.flush().unwrap();
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = session.screenshot_rgba().unwrap();
    });
    session.screenshot_rgba().unwrap().1
}

fn mount_dynamic_scene(
    budget: ShaderBudget,
    rows_signal: Signal<Arc<Vec<Arc<HistoryRow>>>>,
    single_line: Signal<bool>,
) -> RuntimeAgentSession {
    let skin = shader_skin_with_css(budget, KIT_STYLE);
    let ui = Ui::new(
        Arc::new(Settings::default()),
        skin.clone(),
        nanatype::i18n::Locale::EnUs,
    );
    ui.display
        .display
        .update(|view| Arc::make_mut(view).empty = false);
    let history = computed(move || rows_signal.get());
    let input = SceneInput {
        stage: ui.stage,
        skin,
        template: dynamic_card_template(),
        params: Arc::new(BTreeMap::new()),
        urls: Arc::new(HashMap::new()),
        media: ui.scene.media_scene,
        lyrics: ui.scene.lyrics_scene,
        display: ui.display.display,
        history,
        size: signal([520.0, 360.0]),
        single_line,
        is_vertical: signal(false),
        dialogue_source: Source::Display,
        script_package: None,
        force_universal: false,
    };
    let id = DocumentId::new(1).unwrap();
    let mut document = RuntimeDocument::new(id);
    let view = render_scene(input);
    document
        .context_mut()
        .mount_view_root(id, move || view)
        .unwrap();
    let mut session = RuntimeAgentSession::new(document, 520, 360).unwrap();
    session.set_gpu_renderers(sweep::renderers());
    session
}

fn has_opaque_red(pixels: &[u8]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[0] > 220 && pixel[1] < 40 && pixel[2] < 40 && pixel[3] > 220)
}

fn has_red_wash(pixels: &[u8]) -> bool {
    red_wash_count(pixels) > pixels.len() / 4 / 16
}

fn red_wash_count(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| {
            pixel[3] > 200
                && pixel[0] > pixel[1].saturating_add(16)
                && pixel[0] > pixel[2].saturating_add(16)
        })
        .count()
}

#[test]
fn repeated_history_rows_are_counted_before_shader_submission() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let one_instance = ShaderBudget {
            max_part_instances: 1,
            ..Default::default()
        };
        let single = rendered_pixels(1, one_instance);
        assert!(
            has_opaque_red(&single),
            "one rendered bubble must fit a one-instance runtime budget"
        );

        let denied = rendered_pixels(2, one_instance);
        assert!(
            !has_opaque_red(&denied),
            "two concrete history bubbles must not collapse to one instance; over budget must skip GPU shader submission"
        );

        let two_instances = ShaderBudget {
            max_part_instances: 2,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_pixels(2, two_instances)),
            "two rendered bubbles fit when the concrete budget admits two instances"
        );
    });
}

#[test]
fn repeated_kit_materials_obey_the_same_scene_budget() {
    clock::capture_at(3_000, || {
        let one_instance = ShaderBudget {
            max_part_instances: 1,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_card_pixels_with_css(
                1,
                one_instance,
                MATERIAL_KIT_STYLE,
            )),
            "one material-bearing card fits a one-instance runtime budget"
        );
        assert!(
            !has_opaque_red(&rendered_card_pixels_with_css(
                2,
                one_instance,
                MATERIAL_KIT_STYLE,
            )),
            "two material-bearing cards must be denied before GPU submission"
        );
        let two_instances = ShaderBudget {
            max_part_instances: 2,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_card_pixels_with_css(
                2,
                two_instances,
                MATERIAL_KIT_STYLE,
            )),
            "two material-bearing cards fit when the concrete budget admits both"
        );
    });
}

#[test]
fn template_kit_scene_counts_real_component_instances() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let one_instance = ShaderBudget {
            max_part_instances: 1,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_card_pixels(1, one_instance)),
            "one rendered NanaCard must fit a one-instance runtime budget"
        );
        assert!(
            !has_opaque_red(&rendered_card_pixels(2, one_instance)),
            "two rendered NanaCard surfaces must exceed a one-instance runtime budget"
        );
        let two_instances = ShaderBudget {
            max_part_instances: 2,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_card_pixels(2, two_instances)),
            "two rendered NanaCard surfaces fit when the scene budget admits both"
        );
    });
}

/// A goal bar or clock stays on screen between lines, and so does its shader.
#[test]
fn component_shaders_draw_while_no_line_shows() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        assert!(has_opaque_red(&rendered_card_pixels_with_line(
            1,
            ShaderBudget::default(),
            KIT_STYLE,
            false
        )));
    });
}

/// The message log stays up between lines, and so do its shaders.
#[test]
fn history_shaders_draw_while_no_line_shows() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        assert!(has_opaque_red(&rendered_history_with_line(
            rows(1),
            STYLE,
            ShaderBudget::default(),
            false
        )));
    });
}

#[test]
fn template_admission_tracks_real_list_and_conditional_instances() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let rows_signal = signal(rows(1));
        let single_line = signal(false);
        let mut session = mount_dynamic_scene(
            ShaderBudget {
                max_part_instances: 1,
                ..Default::default()
            },
            rows_signal,
            single_line,
        );

        let one = dynamic_scene_pixels(&mut session);
        assert!(
            has_opaque_red(&one),
            "one list card fits a one-instance budget"
        );

        rows_signal.set(rows(2));
        let two = dynamic_scene_pixels(&mut session);
        assert!(
            !has_opaque_red(&two),
            "two concrete list cards must deny the retained scene without rebuilding it"
        );

        rows_signal.set(rows(1));
        single_line.set(true);
        let conditional = dynamic_scene_pixels(&mut session);
        assert!(
            !has_opaque_red(&conditional),
            "a v-if card that becomes visible must participate in the same runtime budget"
        );

        single_line.set(false);
        let recovered = dynamic_scene_pixels(&mut session);
        assert!(
            has_opaque_red(&recovered),
            "removing the conditional instance must re-admit the existing shader layer"
        );
    });
}

#[test]
fn template_admission_relaxes_and_returns_as_two_and_three_instances_scroll() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let rows_signal = signal(chat_rows(2));
        let single_line = signal(false);
        let mut session = mount_dynamic_scene(
            ShaderBudget {
                max_part_instances: 2,
                ..Default::default()
            },
            rows_signal,
            single_line,
        );
        assert!(
            has_opaque_red(&fresh_session_pixels(&mut session)),
            "two cards fit a two-instance budget"
        );
        rows_signal.set(chat_rows(3));
        assert!(
            !has_opaque_red(&fresh_session_pixels(&mut session)),
            "three cards exceed the same two-instance budget"
        );
        rows_signal.set(chat_rows(2));
        assert!(
            has_opaque_red(&fresh_session_pixels(&mut session)),
            "returning to two cards re-admits the retained layers"
        );
    });
}

#[test]
fn history_budget_counts_all_visible_row_parts_and_panel_decor() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let six = ShaderBudget {
            max_part_instances: 6,
            ..Default::default()
        };
        assert!(
            !has_opaque_red(&rendered_history_with_css(
                chat_rows(2),
                HISTORY_BUDGET_STYLE,
                six
            )),
            "two chat rows contribute avatar, reply-text and bubble instances plus the panel decor"
        );
        let seven = ShaderBudget {
            max_part_instances: 7,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_history_with_css(
                chat_rows(2),
                HISTORY_BUDGET_STYLE,
                seven
            )),
            "the complete multi-part history tree fits a seven-instance budget"
        );
    });
}

#[test]
fn history_budget_counts_event_icon_and_badge() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let two = ShaderBudget {
            max_part_instances: 2,
            ..Default::default()
        };
        assert!(
            !has_opaque_red(&rendered_history_with_css(
                Arc::new(vec![event_row()]),
                HISTORY_EVENT_STYLE,
                two
            )),
            "bubble, event-icon and event-badge are three concrete shader instances"
        );
        let three = ShaderBudget {
            max_part_instances: 3,
            ..Default::default()
        };
        assert!(
            has_opaque_red(&rendered_history_with_css(
                Arc::new(vec![event_row()]),
                HISTORY_EVENT_STYLE,
                three
            )),
            "the event row fits a three-instance budget"
        );
    });
}

#[test]
fn dialogue_admission_tracks_all_visible_parts_and_continue_state() {
    let _guard = budget_test_guard();
    clock::capture_at(3_000, || {
        let (mut session, display) = mount_dialogue_scene(ShaderBudget {
            max_part_instances: 6,
            ..Default::default()
        });
        assert!(
            !has_red_wash(&fresh_session_pixels(&mut session)),
            "backdrop, box, body, nameplate surface/text and the two continue parts exceed six"
        );
        display.set(dialogue_display(false));
        assert!(
            has_red_wash(&fresh_session_pixels(&mut session)),
            "clearing continue removes both continue instances and re-admits the retained scene"
        );
    });
}
