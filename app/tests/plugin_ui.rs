//! Actual GPU output, fine-grained reactive signals, and in-process QuickJS-NG
//! execution for single-file `.vue` scripted plugins.

mod common;

use nana_ui::runtime::view::signal;
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::plugins::ThemeDataAccess;
use nanatype::ui::Ui;
use nanatype::ui::scene::{BindingValue, SceneInput, render_scene};
use nanatype_plugins::{
    CanvasBuffer, DrawCommand, HostEvent, JsSandbox, PluginBindingValue, PluginScalar,
    PluginScheduler, PluginSpec, PluginUpdate, ScriptResponse,
};
use nanatype_template::{ScriptArtifact, ScriptPolicy, compile_sfc_with_policy};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

fn wait_for_shaders() {
    let started = std::time::Instant::now();
    while nanatype::ui::shader_effects::cache_stats().pending > 0 {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "compiler timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn to_scene_value(val: PluginBindingValue) -> BindingValue {
    match val {
        PluginBindingValue::Bool(b) => BindingValue::Bool(b),
        PluginBindingValue::Number(n) => BindingValue::Number(n),
        PluginBindingValue::String(s) => BindingValue::String(s),
        PluginBindingValue::List(items) => BindingValue::List(Arc::new(
            items
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .map(|(k, v)| {
                            let bv = match v {
                                PluginScalar::Bool(b) => BindingValue::Bool(b),
                                PluginScalar::Number(n) => BindingValue::Number(n),
                                PluginScalar::String(s) => BindingValue::String(s),
                            };
                            (k, bv)
                        })
                        .collect()
                })
                .collect(),
        )),
    }
}

fn apply_update(root: Ui, pkg: &str, update: PluginUpdate) {
    for (k, v) in update.state_diff {
        root.set_plugin_state(pkg, &k, v.map_or(BindingValue::None, to_scene_value));
    }
    for buf in update.canvases {
        root.set_plugin_canvas(pkg, buf);
    }
}

#[test]
fn js_canvas_is_host_rendered_updates_on_events_and_unmounts_cleanly() {
    let compiled = compile_sfc_with_policy(
        "templates/counter.vue",
        include_str!("../../docs/examples/counter-plugin/templates/counter.vue"),
        ScriptPolicy::AllowRuntime,
    )
    .unwrap();
    let ScriptArtifact::Module { source, .. } = compiled.script else {
        panic!("expected runtime module");
    };
    let mut vm = JsSandbox::new(&source).unwrap();
    let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.halo").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin, Locale::ZhCn);
    let first = vm.take_initial_dispatch().unwrap().update;
    apply_update(root, "example.counter", first);

    let template = Arc::new(compiled.spec);
    let input = SceneInput {
        stage: *root,
        skin: root.display.skin.get(),
        template,
        params: Arc::new(BTreeMap::new()),
        urls: root.display.asset_urls.get(),
        media: root.scene.media_scene,
        lyrics: root.scene.lyrics_scene,
        display: root.display.display,
        history: root.history.rows,
        size: signal([280.0, 140.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("example.counter".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(320, 180, move || render_scene(input.clone()));
    session.set_gpu_renderers(nanatype::ui::effects::renderers());
    session.set_clear(Some([0.; 4]));
    // The panel's own program must be up before the picture to compare with.
    session.screenshot_rgba().unwrap();
    wait_for_shaders();
    let (_, before) = session.screenshot_rgba().unwrap();

    for _ in 0..10 {
        let update = vm
            .event(&HostEvent::LineStart {
                id: 1,
                text: String::new(),
                markup: String::new(),
                speaker: String::new(),
            })
            .unwrap();
        apply_update(root, "example.counter", update);
    }
    let (_, after) = session.screenshot_rgba().unwrap();
    assert_ne!(
        before, after,
        "host retained canvas/text did not react to the JS event"
    );
    let (_, idle) = session.screenshot_rgba().unwrap();
    assert_eq!(after, idle, "idle plugin should retain identical paint");

    // Exercise RoundRect, Circle, Line, Polyline, and Text DrawCommands on NanaCanvas.
    let mut previous = idle;
    for command in [
        DrawCommand::RoundRect {
            rect: [0., 0., 120., 20.],
            radius: 4.,
            color: [240, 100, 0, 255],
        },
        DrawCommand::Circle {
            center: [150., 12.],
            radius: 8.,
            color: [0, 200, 180, 255],
        },
        DrawCommand::Line {
            from: [160., 3.],
            to: [220., 20.],
            width: 2.,
            color: [255, 0, 0, 255],
        },
        DrawCommand::Polyline {
            points: vec![[160., 3.], [195., 20.], [220., 3.]],
            color: [0, 200, 70, 255],
            closed: true,
            width: 0.,
        },
        DrawCommand::Text {
            pos: [8., 4.],
            text: "20x".into(),
            color: [255, 255, 255, 255],
            size: 12.,
        },
    ] {
        root.set_plugin_canvas(
            "example.counter",
            CanvasBuffer {
                id: "meter".into(),
                width: 240.0,
                height: 24.0,
                commands: vec![command],
            },
        );
        let (_, changed) = session.screenshot_rgba().unwrap();
        assert_ne!(previous, changed, "canvas edit did not repaint");
        previous = changed;
    }
    root.clear_plugin_canvases("example.counter");
    root.clear_plugin_state("example.counter");
    let (_, cleared) = session.screenshot_rgba().unwrap();
    assert_ne!(previous, cleared, "cleared canvas should repaint");
}

fn node_id(session: &mut RuntimeAgentSession, label: &str) -> Option<u64> {
    session
        .accessibility_dump()
        .iter()
        .find(|n| n.label.as_deref() == Some(label))
        .map(|n| n.id)
}

#[test]
fn same_shape_updates_keep_the_widgets_and_new_shapes_rebuild() {
    let compiled = compile_sfc_with_policy(
        "templates/panel.vue",
        r#"
<template>
  <NanaPanel id="root">
    <Col gap="6">
      <Text id="caption" role="body">{{ state.caption }}</Text>
      <NanaCanvas id="bar" width="200" height="20" />
      <NanaBadge id="go" variant="accent">Go {{ state.caption }}</NanaBadge>
      <Text v-if="state.extra" id="extra" role="caption">{{ state.extra }}</Text>
    </Col>
  </NanaPanel>
</template>
"#,
        ScriptPolicy::AllowRuntime,
    )
    .unwrap();
    let template = Arc::new(compiled.spec);
    let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.halo").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin, Locale::ZhCn);
    let set_panel = |ui: Ui, caption: &str, filled: f32, extra: Option<&str>| {
        ui.set_plugin_state(
            "example.panel",
            "caption",
            BindingValue::String(caption.into()),
        );
        ui.set_plugin_state(
            "example.panel",
            "extra",
            extra.map_or(BindingValue::None, |s| BindingValue::String(s.into())),
        );
        ui.set_plugin_canvas(
            "example.panel",
            CanvasBuffer {
                id: "bar".into(),
                width: 200.0,
                height: 20.0,
                commands: vec![DrawCommand::RoundRect {
                    rect: [0., 0., filled, 20.],
                    radius: 4.,
                    color: [60, 150, 210, 255],
                }],
            },
        );
    };
    set_panel(root, "one", 40.0, None);

    let input = SceneInput {
        stage: *root,
        skin: root.display.skin.get(),
        template,
        params: Arc::new(BTreeMap::new()),
        urls: root.display.asset_urls.get(),
        media: root.scene.media_scene,
        lyrics: root.scene.lyrics_scene,
        display: root.display.display,
        history: root.history.rows,
        size: signal([320.0, 180.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("example.panel".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(320, 180, move || render_scene(input.clone()));
    session.set_gpu_renderers(nanatype::ui::effects::renderers());
    session.set_clear(Some([0.; 4]));
    // The panel's own program must be up before the picture to compare with.
    session.screenshot_rgba().unwrap();
    wait_for_shaders();
    let (_, before) = session.screenshot_rgba().unwrap();
    let caption = node_id(&mut session, "one").expect("caption");
    let button = node_id(&mut session, "Go one").expect("badge");
    for (step, filled) in [("two", 160.), ("three", 100.)] {
        set_panel(root, step, filled, None);
        let (_, after) = session.screenshot_rgba().unwrap();
        assert_ne!(before, after, "the update did not repaint");
        assert_eq!(
            node_id(&mut session, step),
            Some(caption),
            "caption rebuilt"
        );
        assert_eq!(
            node_id(&mut session, &format!("Go {step}")),
            Some(button),
            "badge rebuilt"
        );
    }
    set_panel(root, "four", 80.0, Some("more"));
    let _ = session.screenshot_rgba().unwrap();
    assert!(node_id(&mut session, "more").is_some());

    set_panel(root, "five", 120.0, None);
    let _ = session.screenshot_rgba().unwrap();
    assert!(node_id(&mut session, "five").is_some());
    assert!(
        node_id(&mut session, "more").is_none(),
        "removed child stayed"
    );
}

/// The in-process scheduler reads example data by value from the reviewed snapshot.
#[test]
fn example_archives_install_and_declared_data_flows_by_value() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/examples");
    let dir = tempfile::tempdir().unwrap();
    let mut registry = nanatype_skin::SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    for name in ["counter-plugin", "phrase-plugin"] {
        registry
            .install(&examples.join(format!("{name}.ntpkg")))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    let reviewed = nanatype::plugins::review(&registry, "example.phrases").unwrap();
    let reads: Vec<_> = reviewed.data.disclosures().collect();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].format, nanatype_pkg::DataFormat::Json);
    // Change the installed file before starting: only the reviewed bytes may reach QuickJS.
    std::fs::write(
        dir.path().join("example.phrases/data/phrases.json"),
        r#"{"phrases":["unreviewed"]}"#,
    )
    .unwrap();

    let scheduler = PluginScheduler::new().unwrap();
    let (sender, responses) = std::sync::mpsc::channel();
    let mut spec = PluginSpec::new("example.phrases", reviewed.source.clone());
    spec.data = Some(Arc::new(ThemeDataAccess(reviewed.data)));
    scheduler
        .load_plugin(spec, move |_, response| {
            let _ = sender.send(response);
        })
        .unwrap();

    let mut texts = Vec::new();
    for index in 0..7 {
        if index > 0 {
            scheduler
                .send_event(
                    "example.phrases",
                    &HostEvent::LineStart {
                        id: index as u64,
                        text: String::new(),
                        markup: String::new(),
                        speaker: String::new(),
                    },
                )
                .unwrap();
        }
        let update = loop {
            match responses.recv_timeout(Duration::from_secs(10)).unwrap() {
                ScriptResponse::Ready { .. } => continue,
                ScriptResponse::Update { update, .. } => break update,
                other => panic!("{other:?}"),
            }
        };
        if let Some(Some(PluginBindingValue::String(phrase))) = update.state_diff.get("phrase") {
            texts.push(phrase.clone());
        }
    }
    assert_eq!(texts[0], "今天也辛苦了");
    assert_eq!(texts[1], "Thank you for watching");
    assert_eq!(texts[5], "今天也辛苦了", "wraps after the last phrase");
}

/// The in-process QuickJS-NG scheduler executes the counter example and responds to commands.
#[test]
fn in_process_js_sandbox_runs_counter_plugin_events() {
    let compiled = compile_sfc_with_policy(
        "templates/counter.vue",
        include_str!("../../docs/examples/counter-plugin/templates/counter.vue"),
        ScriptPolicy::AllowRuntime,
    )
    .unwrap();
    let ScriptArtifact::Module { source, .. } = compiled.script else {
        panic!("expected runtime module");
    };
    let scheduler = PluginScheduler::new().unwrap();
    let (sender, responses) = std::sync::mpsc::channel();
    scheduler
        .load_plugin(
            PluginSpec::new("example.counter", source),
            move |_, response| {
                let _ = sender.send(response);
            },
        )
        .unwrap();

    let next_update = || loop {
        match responses.recv_timeout(Duration::from_secs(10)).unwrap() {
            ScriptResponse::Ready { .. } => continue,
            ScriptResponse::Update { update, .. } => break update,
            other => panic!("{other:?}"),
        }
    };

    let init = next_update();
    assert_eq!(
        init.state_diff.get("count").and_then(|v| v.as_ref()),
        Some(&PluginBindingValue::Number(0.0))
    );
    assert!(!init.canvases.is_empty());

    scheduler
        .send_event(
            "example.counter",
            &HostEvent::LineStart {
                id: 1,
                text: String::new(),
                markup: String::new(),
                speaker: String::new(),
            },
        )
        .unwrap();
    let after = next_update();
    assert_eq!(
        after.state_diff.get("count").and_then(|v| v.as_ref()),
        Some(&PluginBindingValue::Number(1.0))
    );

    scheduler
        .send_event(
            "example.counter",
            &HostEvent::Command {
                id: "reset".into(),
                payload: None,
            },
        )
        .unwrap();
    let reset = next_update();
    assert_eq!(
        reset.state_diff.get("count").and_then(|v| v.as_ref()),
        Some(&PluginBindingValue::Number(0.0))
    );
}

#[test]
fn clicking_plugin_badge_dispatches_plugin_command() {
    let compiled = compile_sfc_with_policy(
        "templates/counter.vue",
        include_str!("../../docs/examples/counter-plugin/templates/counter.vue"),
        ScriptPolicy::AllowRuntime,
    )
    .unwrap();
    let ScriptArtifact::Module { source, .. } = compiled.script else {
        panic!("expected runtime module");
    };
    let mut vm = JsSandbox::new(&source).unwrap();
    let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.halo").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin, Locale::ZhCn);
    let first = vm.take_initial_dispatch().unwrap().update;
    apply_update(root, "example.counter", first);

    let input = SceneInput {
        stage: *root,
        skin: root.display.skin.get(),
        template: Arc::new(compiled.spec),
        params: Arc::new(BTreeMap::new()),
        urls: root.display.asset_urls.get(),
        media: root.scene.media_scene,
        lyrics: root.scene.lyrics_scene,
        display: root.display.display,
        history: root.history.rows,
        size: signal([280.0, 140.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("example.counter".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(320, 180, move || render_scene(input.clone()));
    session.set_clear(Some([0.; 4]));
    common::settle(&mut session);

    let dump = session.accessibility_dump();
    let reset_text = dump
        .iter()
        .find(|n| n.label.as_deref() == Some("Reset") && n.bounds.width > 0.0)
        .unwrap_or_else(|| panic!("missing Reset text node in {dump:#?}"));
    let reset_btn = dump
        .iter()
        .find(|n| n.role == "button" && n.bounds.width > 0.0)
        .unwrap_or_else(|| {
            panic!("missing accessible button node for ClickableAction in {dump:#?}")
        });
    // The accessible button wraps the badge containing "Reset".
    assert!(
        reset_btn.bounds.x <= reset_text.bounds.x + 1.0
            && reset_btn.bounds.y <= reset_text.bounds.y + 1.0
            && reset_btn.bounds.x + reset_btn.bounds.width
                >= reset_text.bounds.x + reset_text.bounds.width - 1.0
            && reset_btn.bounds.y + reset_btn.bounds.height
                >= reset_text.bounds.y + reset_text.bounds.height - 1.0,
        "button {:?} should contain Reset text {:?}",
        reset_btn.bounds,
        reset_text.bounds
    );

    let _ = common::take_msgs(&mut session);
    common::click_node(&mut session, reset_btn);
    let msgs = common::take_msgs(&mut session);
    assert!(
        msgs.iter().any(|m| matches!(
            m,
            nanatype::msg::Msg::Package(nanatype::msg::PackageMsg::PluginCommand { id, command })
                if id == "example.counter" && command == "reset"
        )),
        "expected PluginCommand(example.counter, reset), got {} messages",
        msgs.len()
    );
}

#[test]
fn use_data_synchronously_queries_text_json_and_nthz_via_host_data_query() {
    let dir = tempfile::tempdir().unwrap();
    let pkg = dir.path().join("example.multidata");
    std::fs::create_dir_all(pkg.join("templates")).unwrap();
    std::fs::create_dir_all(pkg.join("data")).unwrap();
    std::fs::write(pkg.join("data/lines.txt"), "alpha\nbeta\ngamma\n").unwrap();
    std::fs::write(pkg.join("data/items.json"), r#"{"items":[10,20,30]}"#).unwrap();
    std::fs::write(
        pkg.join("data/strokes.nthz"),
        include_bytes!("../../crates/skin/builtin/love_letter/strokes.nthz"),
    )
    .unwrap();
    std::fs::write(
        pkg.join("package.toml"),
        "format=1\nschema=6\nid='example.multidata'\nversion='1.0.0'\n\
         capabilities=['resources','template','script']\n\
         [script]\nreads=['lines','items','strokes']\n\
         [data.lines]\npath='data/lines.txt'\nformat='text'\nformat_version=1\nsource='test'\nlicense='MIT'\n\
         [data.items]\npath='data/items.json'\nformat='json'\nformat_version=1\nsource='test'\nlicense='MIT'\n\
         [data.strokes]\npath='data/strokes.nthz'\nformat='nthz'\nformat_version=1\nsource='test'\nlicense='MIT'\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("templates/view.vue"),
        r#"<script setup>
const l = useData('lines', { kind: 'lines', start: 1, count: 1 });
const j = useData('items', { kind: 'slice', pointer: '/items', start: 2, count: 1 });
const g = useData('strokes', { kind: 'glyph', char: '一' });
const state = reactive({
  line: l[0],
  item: j[0],
  hasStrokes: Array.isArray(g && g.strokes) && g.strokes.length > 0,
});
</script>
<template><NanaPanel id="p"><Text role="body">{{ state.line }}</Text></NanaPanel></template>
"#,
    )
    .unwrap();

    let registry = nanatype_skin::SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let reviewed = nanatype::plugins::review(&registry, "example.multidata").unwrap();
    let cfg = nanatype_plugins::SandboxConfig {
        data: Some(Arc::new(ThemeDataAccess(reviewed.data))),
        ..Default::default()
    };
    let mut vm = JsSandbox::with_config(&reviewed.source, cfg).unwrap();
    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(
        init.update.state_diff.get("line"),
        Some(&Some(PluginBindingValue::String("beta".into())))
    );
    assert_eq!(
        init.update.state_diff.get("item"),
        Some(&Some(PluginBindingValue::Number(30.0)))
    );
    assert_eq!(
        init.update.state_diff.get("hasStrokes"),
        Some(&Some(PluginBindingValue::Bool(true)))
    );
}

#[test]
fn cross_package_dotted_plugin_bindings_and_v_for_update_reactively() {
    let mut vm = JsSandbox::new(
        r#"
        const state = reactive({
            title: 'Initial',
            items: [{ id: 'a', label: 'Alpha' }, { id: 'b', label: 'Beta' }],
        });
        onEvent('advance', () => {
            state.title = 'Updated';
            state.items = [{ id: 'b', label: 'Beta*' }, { id: 'c', label: 'Gamma' }];
        });
        "#,
    )
    .unwrap();
    let compiled = compile_sfc_with_policy(
        "templates/consumer.vue",
        r#"
<template>
  <NanaPanel id="root">
    <Col gap="4">
      <Text id="hdr" role="body">{{ plugin.com.example.counter.title }}</Text>
      <Row v-for="item in plugin.com.example.counter.items" :key="item.id">
        <Text role="caption">{{ item.label }}</Text>
      </Row>
    </Col>
  </NanaPanel>
</template>
"#,
        ScriptPolicy::AllowRuntime,
    )
    .unwrap();
    let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.halo").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin, Locale::EnUs);
    apply_update(
        root,
        "com.example.counter",
        vm.take_initial_dispatch().unwrap().update,
    );

    let input = SceneInput {
        stage: *root,
        skin: root.display.skin.get(),
        template: Arc::new(compiled.spec),
        params: Arc::new(BTreeMap::new()),
        urls: root.display.asset_urls.get(),
        media: root.scene.media_scene,
        lyrics: root.scene.lyrics_scene,
        display: root.display.display,
        history: root.history.rows,
        size: signal([320.0, 180.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("com.example.consumer".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(320, 180, move || render_scene(input.clone()));
    common::settle(&mut session);

    let labels: Vec<String> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(labels.iter().any(|l| l == "Initial"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "Alpha"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "Beta"), "{labels:?}");

    let update = vm
        .event(&HostEvent::Custom {
            event_type: "advance".into(),
            fields: Default::default(),
        })
        .unwrap();
    apply_update(root, "com.example.counter", update);
    common::settle(&mut session);

    let labels_after: Vec<String> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        labels_after.iter().any(|l| l == "Updated"),
        "{labels_after:?}"
    );
    assert!(
        labels_after.iter().any(|l| l == "Beta*"),
        "{labels_after:?}"
    );
    assert!(
        labels_after.iter().any(|l| l == "Gamma"),
        "{labels_after:?}"
    );
    assert!(
        !labels_after.iter().any(|l| l == "Initial"),
        "{labels_after:?}"
    );
    assert!(
        !labels_after.iter().any(|l| l == "Alpha"),
        "{labels_after:?}"
    );
}

#[test]
fn skin_plus_script_override_resolves_script_package_for_and_renders() {
    let dir = tempfile::tempdir().unwrap();
    let pkg = dir.path().join("com.example.hybridskin");
    std::fs::create_dir_all(pkg.join("templates")).unwrap();
    std::fs::write(
        pkg.join("package.toml"),
        "format=1\nschema=6\nid='com.example.hybridskin'\nversion='1.0.0'\n\
         capabilities=['skin','script']\n",
    )
    .unwrap();
    std::fs::write(pkg.join("skin.toml"), "[chrome]\naccent='#0876d0'\n").unwrap();
    std::fs::write(
        pkg.join("skin.ntcss"),
        "nana-panel[part=\"surface\"] { background-color: #10203080; }\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("templates/custom_dialogue.vue"),
        r#"<script setup>
defineMeta({ overrides: "nanatype.dialogue" });
const state = reactive({ badge: "HYBRID_OK" });
</script>
<template>
  <NanaPanel id="hybrid">
    <Text id="badge" role="body">{{ state.badge }}</Text>
  </NanaPanel>
</template>
"#,
    )
    .unwrap();

    let registry = nanatype_skin::SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let skin = registry.load("com.example.hybridskin").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin.clone(), Locale::EnUs);
    assert_eq!(
        root.scene
            .script_package_for(&skin, nanatype_template::TEMPLATE_DIALOGUE),
        Some("com.example.hybridskin".to_owned())
    );

    let reviewed = nanatype::plugins::review(&registry, "com.example.hybridskin").unwrap();
    let mut vm = JsSandbox::new(&reviewed.source).unwrap();
    apply_update(
        root,
        "com.example.hybridskin",
        vm.take_initial_dispatch().unwrap().update,
    );

    let mut session = common::session()
        .themed(false)
        .mount(480, 180, move || nanatype::ui::scene::display_window(root));
    common::settle(&mut session);
    assert!(
        session
            .accessibility_dump()
            .iter()
            .any(|n| n.label.as_deref() == Some("HYBRID_OK")),
        "skin+script override display_window should bind state from owning script package"
    );
}
