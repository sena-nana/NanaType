//! UI-thread cost of host-rendered Vue SFC + QuickJS-NG plugin views at the protocol's limits.
//! `cargo test -p nanatype --release --test plugin_render_perf -- --ignored --nocapture`
mod common;

use nana_ui::runtime::view::signal;
use nana_ui_devtools::agent::AgentSession;
use nanatype::i18n::Locale;
use nanatype::ui::Ui;
use nanatype::ui::scene::{BindingValue, SceneInput, render_scene};
use nanatype_plugins::{HostEvent, JsSandbox, PluginBindingValue, PluginScalar, PluginUpdate};
use nanatype_skin::SkinRegistry;
use nanatype_template::{ScriptArtifact, ScriptPolicy, compile_sfc_with_policy};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

/// A canvas near the draw budget plus 60 text rows, shared with gpu_perf.
const HEAVY: &str = include_str!("fixtures/heavy-plugin.vue");

fn ms(samples: &mut [f64], q: f64) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[((samples.len() - 1) as f64 * q).round() as usize]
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

fn apply_update(ui: Ui, pkg: &str, update: PluginUpdate) {
    for (k, v) in update.state_diff {
        ui.set_plugin_state(pkg, &k, v.map_or(BindingValue::None, to_scene_value));
    }
    for buf in update.canvases {
        ui.set_plugin_canvas(pkg, buf);
    }
}

#[test]
#[ignore = "measurement; run in release with --ignored --nocapture"]
fn heavy_plugin_views_render_within_frame_budget() {
    let compiled =
        compile_sfc_with_policy("heavy-plugin.vue", HEAVY, ScriptPolicy::AllowRuntime).unwrap();
    let ScriptArtifact::Module { source, .. } = compiled.script else {
        panic!("expected runtime module");
    };
    let mut vm = JsSandbox::new(&source).unwrap();
    let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.halo").unwrap().skin;
    let root = Ui::new(Arc::new(Default::default()), skin, Locale::ZhCn);
    let first = vm.take_initial_dispatch().unwrap().update;
    assert!(!first.canvases.is_empty());
    apply_update(root, "example.heavy", first);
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
        size: signal([340.0, 1400.0]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("example.heavy".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(340, 1400, move || render_scene(input.clone()));
    session.set_clear(Some([0.; 4]));
    let _ = session.screenshot_rgba().unwrap();
    let (mut changed, mut idle, mut dispatch) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..60 {
        let started = Instant::now();
        let update = vm
            .event(&HostEvent::LineStart {
                id: 1,
                text: String::new(),
                markup: String::new(),
                speaker: String::new(),
            })
            .unwrap();
        dispatch.push(started.elapsed().as_secs_f64() * 1000.);
        assert!(!update.canvases.is_empty());
        let started = Instant::now();
        apply_update(root, "example.heavy", update);
        let _ = session.screenshot_rgba().unwrap();
        changed.push(started.elapsed().as_secs_f64() * 1000.);
        let started = Instant::now();
        let _ = session.screenshot_rgba().unwrap();
        idle.push(started.elapsed().as_secs_f64() * 1000.);
    }
    println!(
        "{}",
        serde_json::json!({
            "measure": "heavy_plugin_view",
            "draw_commands": 2047,
            "text_nodes": 60,
            "host_dispatch_p50_ms": ms(&mut dispatch, 0.5),
            "host_dispatch_max_ms": ms(&mut dispatch, 1.0),
            "changed_frame_p50_ms": ms(&mut changed, 0.5),
            "changed_frame_p95_ms": ms(&mut changed, 0.95),
            "idle_frame_p50_ms": ms(&mut idle, 0.5),
            "note": "offscreen frames include GPU readback; compare changed vs idle",
        })
    );
}
