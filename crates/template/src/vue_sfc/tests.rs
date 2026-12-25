use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::ParamValue;

use nanatype_pkg::{DiagnosticTarget, PackageCapability, PackageManifest};

use crate::BindingNamespace;
use crate::design_system::ThemeColor;
use crate::skin_kit::{KitComponent, KitDensity};
use crate::template::{
    AxisAlign, Condition, JustifyContent, KitPropValue, NodeLayout, PositionMode, SizeSpec,
    TemplateNode, TemplateNodeKind,
};
use crate::template_params::{NodeStep, ParamField};

use super::*;

#[test]
fn vue_declarations_match_the_compiler_export_allowlist() {
    let declarations = include_str!("../../../../packages/nanatype-vue/nanatype-vue.d.ts");
    let mut exported: Vec<&str> = declarations
        .lines()
        .filter_map(|line| {
            line.strip_prefix("export declare const ")
                .or_else(|| line.strip_prefix("export declare function "))
        })
        .filter_map(|rest| rest.split([':', ' ', '<', '(']).next())
        .collect();
    exported.sort_unstable();
    exported.dedup();

    let mut expected = NANATYPE_VUE_VALUE_EXPORTS.to_vec();
    expected.sort_unstable();
    assert_eq!(exported, expected);
    for removed in [
        "Overlay",
        "Progress",
        "Badge",
        "Divider",
        "DialogueFrame",
        "DialogueSurface",
        "DialogueNameplate",
        "LogFrame",
        "LogRow",
        "Decor",
        "Shader",
        "Component",
    ] {
        assert!(
            !declarations.contains(&format!("const {removed}: typeof")),
            "removed @nanatype/vue name `{removed}` is still declared"
        );
    }
}

#[test]
fn declarative_sfc_compiles_with_zero_wasm_and_tracks_usage() {
    let src = r#"
<script setup>
defineMeta({
  name: { "zh-CN": "音乐卡片", "en-US": "Music Card" },
  description: "Compact media overlay",
  default_size: [440, 128],
  overscan: 8,
});

defineParams({
  show_cover: { type: "bool", default: true, name: "Show Cover" },
  card_gap: { type: "number", default: 12, min: 4, max: 32, step: 1, name: "Gap" },
  density: {
    type: "enum",
    default: "normal",
    options: [{ id: "compact" }, { id: "normal" }, { id: "roomy" }],
    name: "Density",
  },
});

definePresets({
  compact: { name: "Compact", order: 1, values: { show_cover: false, density: "compact" } },
});
</script>

<template>
  <NanaCard v-if="media.has_track" :density="param.density" variant="default" class="card">
    <template #decor>
      <NanaBadge :text="media.app_name" />
    </template>
    <div class="row body-row" :gap="param.card_gap">
      <NanaAvatar v-if="param.show_cover && media.has_cover" :src="media.cover" class="cover" />
      <Col flex-grow="1" gap="4">
        <NanaHeader :title="media.title" :subtitle="media.artist" />
        <Text v-if="media.playing" class="status-playing">PLAYING {{ media.position_ms | mm:ss }}</Text>
        <Text v-else-if="media.paused" class="status-paused">PAUSED</Text>
        <Text v-else>STOPPED</Text>
        <NanaProgress :value="media.progress" />
      </Col>
    </div>
  </NanaCard>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 12px 16px;
}
.body-row {
  align-items: center;
  justify-content: space-between;
}
.cover {
  width: 64px;
  height: 64px;
  border-radius: 10px;
}
.status-playing {
  color: var(--accent);
}
.status-paused {
  color: var(--text-muted);
}
</style>
"#;

    let compiled = compile_sfc("music.vue", src).expect("declarative SFC compiles");
    assert_eq!(compiled.script, ScriptArtifact::None);

    let spec = &compiled.spec;
    assert_eq!(spec.default_size, [440.0, 128.0]);
    assert_eq!(spec.overscan, 8.0);
    assert_eq!(spec.params.len(), 3);
    assert_eq!(spec.presets.len(), 1);

    // Used Skin Kit components collected and sorted
    assert_eq!(
        spec.used_components,
        vec![
            KitComponent::NanaCard,
            KitComponent::NanaBadge,
            KitComponent::NanaProgress,
            KitComponent::NanaAvatar,
            KitComponent::NanaHeader,
        ]
    );
    // Used namespaces statically collected
    assert_eq!(
        spec.used_namespaces,
        vec![BindingNamespace::Media, BindingNamespace::Param]
    );
    assert!(spec.used_state_keys.is_empty());

    // CSS padding: `12px 16px` => [left=16, top=12, right=16, bottom=12]
    assert_eq!(
        spec.root.layout().padding,
        crate::Edges::vh(12.0, 16.0).into()
    );
    assert_eq!(spec.root.layout().width, Some(SizeSpec::Fill));

    // Verify v-if / v-else-if / v-else conditions and style token folding
    let TemplateNodeKind::KitComponent {
        component,
        density,
        slots,
        ..
    } = &spec.root.kind
    else {
        panic!("expected NanaCard root");
    };
    assert_eq!(*component, KitComponent::NanaCard);
    assert_eq!(*density, Some(KitDensity::Normal));
    assert!(slots.contains_key("decor"));
    let TemplateNodeKind::Row {
        gap,
        align,
        justify,
        children,
        ..
    } = &slots["default"][0].kind
    else {
        panic!("expected Row in default slot");
    };
    assert_eq!(*gap, 12.0);
    assert_eq!(*align, AxisAlign::Center);
    assert_eq!(*justify, JustifyContent::SpaceBetween);

    let TemplateNodeKind::Column {
        children: col_children,
        ..
    } = &children[1].kind
    else {
        panic!("expected Column");
    };
    let TemplateNodeKind::Text { color, text, .. } = &col_children[1].kind else {
        panic!("expected playing Text");
    };
    assert_eq!(*color, Some(ThemeColor::Accent));
    assert_eq!(text.as_str(), "PLAYING {media.position_ms|mm:ss}");

    let TemplateNode {
        when,
        kind: TemplateNodeKind::Text {
            color: paused_color,
            ..
        },
        ..
    } = &col_children[2]
    else {
        panic!("expected paused Text");
    };
    assert_eq!(*paused_color, Some(ThemeColor::TextMuted));
    assert!(matches!(when, Some(Condition::All(_))));

    let TemplateNode {
        when: else_when,
        kind: TemplateNodeKind::Text { .. },
        ..
    } = &col_children[3]
    else {
        panic!("expected stopped Text");
    };
    assert!(matches!(else_when, Some(Condition::Not(_))));

    // Verify direct in-memory typed ParamSite patching without TOML serialization
    let arc_spec = Arc::new(spec.clone());
    let patched = arc_spec.with_params(&BTreeMap::from([
        ("card_gap".to_owned(), ParamValue::Number(24.7)),
        ("density".to_owned(), ParamValue::Text("compact".into())),
    ]));
    let TemplateNodeKind::KitComponent {
        density: new_density,
        slots: new_slots,
        ..
    } = &patched.root.kind
    else {
        panic!("expected NanaCard");
    };
    assert_eq!(*new_density, Some(KitDensity::Compact));
    let TemplateNodeKind::Row { gap: new_gap, .. } = &new_slots["default"][0].kind else {
        panic!("expected Row");
    };
    assert_eq!(*new_gap, 25.0);
}

#[test]
fn rejects_untranspiled_typescript_with_source_location() {
    let src =
        "<script setup lang=\"ts\">\nconst x: number = 1;\n</script>\n<template><Box /></template>";
    let errs = compile_sfc("bad_ts.vue", src).unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("strip TypeScript") && matches!(&d.target, Some(DiagnosticTarget::Source { file, line: 1, .. }) if file == "bad_ts.vue")),
        "unexpected diagnostics: {errs:?}"
    );
}

#[test]
fn fails_closed_on_runtime_script_in_declarative_mode_and_allows_in_runtime_mode() {
    let src = r#"
<script setup>
defineMeta({ name: "Interactive Counter" });
const state = reactive({
  clicks: 0,
  label: "Ready",
  doubled: computed(() => state.clicks * 2),
});
onEvent("danmaku", () => { state.clicks += 1; });
onTick(() => {});
defineCommand("reset", () => { state.clicks = 0; });
const cfg = useData("local_cfg");
drawCanvas("chart", () => {});
exportBinding("clicks", () => state.clicks);
</script>

<template>
  <NanaPanel @click="reset">
    <NanaStat :label="state.label" :value="state.clicks" />
    <Text>{{ state.doubled }}</Text>
    <NanaCanvas id="chart" />
  </NanaPanel>
</template>
"#;

    // DeclarativeOnly must fail closed with source line/column
    let errs =
        compile_sfc_with_policy("counter.vue", src, ScriptPolicy::DeclarativeOnly).unwrap_err();
    assert!(
        errs.iter().any(|d| {
            d.field == "script.runtime"
                && matches!(
                    &d.target,
                    Some(DiagnosticTarget::Source { file, line: 4, .. }) if file == "counter.vue"
                )
        }),
        "expected line 4 runtime error, got: {errs:?}"
    );

    // AllowRuntime compiles cleanly and detects all 8 runtime APIs + state keys + actions
    let compiled = compile_sfc_with_policy("counter.vue", src, ScriptPolicy::AllowRuntime)
        .expect("runtime mode compiles");
    let ScriptArtifact::Module {
        source,
        used_apis,
        declared_state_keys,
        declared_commands,
    } = &compiled.script
    else {
        panic!("expected ScriptArtifact::Module");
    };
    assert!(!source.contains("defineMeta"));
    assert_eq!(used_apis.len(), 8);
    assert!(declared_state_keys.contains(&"clicks".to_owned()));
    assert!(declared_state_keys.contains(&"label".to_owned()));
    assert!(declared_state_keys.contains(&"doubled".to_owned()));
    assert_eq!(declared_commands, &vec!["reset".to_owned()]);
    assert_eq!(compiled.spec.used_namespaces, vec![BindingNamespace::State]);
    assert_eq!(
        compiled.spec.used_state_keys,
        vec![
            "clicks".to_owned(),
            "doubled".to_owned(),
            "label".to_owned()
        ]
    );
    let TemplateNodeKind::KitComponent { actions, .. } = &compiled.spec.root.kind else {
        panic!("expected NanaPanel");
    };
    assert_eq!(actions.get("click").map(String::as_str), Some("reset"));
}

#[test]
fn v_for_list_compiles_with_key_expr_and_alias_rewriting() {
    let src = r#"
<template>
  <NanaFrame>
    <NanaListItem
      v-for="msg in chat.superchats"
      :key="msg.id"
      :title="msg.user"
      :subtitle="msg.text"
    >
      <template #trailing>
        <NanaBadge class="tier-badge">{{ msg.amount }}</NanaBadge>
      </template>
    </NanaListItem>
  </NanaFrame>
</template>
"#;
    let compiled = compile_sfc("sc.vue", src).expect("list template compiles");
    assert_eq!(
        compiled.spec.used_components,
        vec![
            KitComponent::NanaFrame,
            KitComponent::NanaBadge,
            KitComponent::NanaListItem,
        ]
    );
    assert_eq!(
        compiled.spec.used_namespaces,
        vec![BindingNamespace::Item, BindingNamespace::Chat]
    );
    let TemplateNodeKind::KitComponent { slots, .. } = &compiled.spec.root.kind else {
        panic!("expected NanaFrame");
    };
    let TemplateNodeKind::List {
        bind,
        key_expr,
        item,
        ..
    } = &slots["default"][0].kind
    else {
        panic!("expected List");
    };
    assert_eq!(bind.as_str(), "chat.superchats");
    assert_eq!(key_expr.as_deref(), Some("item.id"));
    let TemplateNodeKind::KitComponent {
        component,
        props,
        slots: item_slots,
        ..
    } = &item.kind
    else {
        panic!("expected NanaListItem");
    };
    assert_eq!(*component, KitComponent::NanaListItem);
    assert_eq!(
        props.get("title"),
        Some(&KitPropValue::Bind(
            crate::BindingPath::parse("item.user").unwrap()
        ))
    );
    let TemplateNodeKind::KitComponent {
        props: badge_props,
        slots: badge_slots,
        ..
    } = &item_slots["trailing"][0].kind
    else {
        panic!("expected NanaBadge in trailing slot");
    };
    assert!(badge_props.is_empty());
    let TemplateNodeKind::Text { text, .. } = &badge_slots["default"][0].kind else {
        panic!("expected Text inside badge");
    };
    assert_eq!(text.as_str(), "{item.amount}");
}

#[test]
fn all_12_kit_components_and_layout_primitives_compile() {
    let src = r#"
<template>
  <NanaFrame>
    <NanaPanel>
      <NanaHeader title="Stream" />
      <NanaAlert variant="warning" title="Notice" />
      <NanaCard>
        <Row gap="8">
          <NanaAvatar :src="media.cover" />
          <NanaStat label="Count" :value="stream.counter.value" />
          <Spacer />
          <NanaBadge text="LIVE" />
        </Row>
        <NanaDivider />
        <NanaListItem title="Item" />
        <NanaProgress :value="media.progress" />
        <NanaCanvas />
      </NanaCard>
    </NanaPanel>
  </NanaFrame>
</template>
"#;
    let compiled = compile_sfc("all_kit.vue", src).expect("all 12 kit components compile");
    assert_eq!(compiled.spec.used_components.len(), 12);
    for comp in KitComponent::ALL {
        assert!(
            compiled.spec.used_components.contains(&comp),
            "missing component {comp:?}"
        );
    }
}

#[test]
fn style_compiler_accepts_layout_tokens_and_rejects_hardcoded_colors_and_complex_selectors() {
    let valid = r#"
<template>
  <Box class="panel">
    <Text class="tier">Tier 3</Text>
    <Image src="cover.png" class="thumb" />
  </Box>
</template>
<style scoped>
.panel {
  width: 320px;
  min-width: 200px;
  max-width: 500px;
  height: 120px;
  min-height: 80px;
  max-height: 400px;
  padding: 8px 12px 10px 14px;
  margin: 4px;
  flex-grow: 1;
  flex-shrink: 0;
  overflow: hidden;
  position: absolute;
  inset: 1px 2px 3px 4px;
  z-index: 5;
  opacity: 0.9;
}
.tier {
  color: var(--sc-tier-3);
}
.thumb {
  border-radius: 16px;
}
</style>
"#;
    let compiled = compile_sfc("styled.vue", valid).expect("valid scoped style compiles");
    assert_eq!(
        compiled.spec.root.layout(),
        &NodeLayout {
            width: Some(SizeSpec::Px(320.0)),
            height: Some(SizeSpec::Px(120.0)),
            min_width: Some(200.0),
            max_width: Some(500.0),
            min_height: Some(80.0),
            max_height: Some(400.0),
            flex_grow: Some(1.0),
            flex_shrink: Some(0.0),
            // CSS padding: 8 12 10 14 => [left=14, top=8, right=12, bottom=10]
            padding: crate::Edges::trbl(8.0, 12.0, 10.0, 14.0).into(),
            margin: crate::Edges::all(4.0).into(),
            position: PositionMode::Absolute,
            anchor: None,
            offset: None,
            inset: crate::Edges::trbl(1.0, 2.0, 3.0, 4.0).into(),
            z_index: 5,
            opacity: 0.9,
            rotate: 0.0,
            clip: true,
        }
    );

    let bad_cases = [
        ("hardcoded color", ".a { color: #ff0000; }", "style.color"),
        (
            "background color",
            ".a { background-color: #112233; }",
            "style.background-color",
        ),
        (
            "border color",
            ".a { border-color: red; }",
            "style.border-color",
        ),
        (
            "pseudo-class",
            ".a:hover { opacity: 0.5; }",
            "style.selector",
        ),
        (
            "descendant combinator",
            ".a .b { gap: 4px; }",
            "style.selector",
        ),
        ("element chain", "div.a { gap: 4px; }", "style.selector"),
        ("id selector", "#foo { gap: 4px; }", "style.selector"),
        (
            "unknown css var",
            ".a { color: var(--custom-color); }",
            "style.color",
        ),
    ];

    for (label, css, expected_field) in bad_cases {
        let sfc =
            format!("<template><Box class=\"a\" /></template>\n<style scoped>\n{css}\n</style>");
        let errs = compile_sfc("bad.vue", &sfc).unwrap_err();
        assert!(
            errs.iter().any(|d| d.field == expected_field
                && matches!(d.target, Some(DiagnosticTarget::Source { line: 3, .. }))),
            "{label}: expected `{expected_field}` at line 3, got: {errs:?}"
        );
    }
}

#[test]
fn relative_and_static_positions_are_told_apart() {
    for (css, wanted) in [
        ("position: relative", PositionMode::Relative),
        ("position: static", PositionMode::Flow),
        ("gap: 4px", PositionMode::Flow),
    ] {
        let sfc = format!(
            "<template><Col class=\"a\" /></template>\n<style scoped>\n.a {{ {css}; }}\n</style>"
        );
        let spec = compile_sfc("position.vue", &sfc).unwrap().spec;
        assert_eq!(spec.root.layout().position, wanted, "{css}");
    }
}

#[test]
fn typed_param_site_patches_without_toml_and_clamps_values() {
    let src = r#"
<script setup>
defineParams({
  size: { type: "number", default: 20, min: 10, max: 40 },
  align: { type: "enum", default: "start", options: [{ id: "start" }, { id: "center" }, { id: "end" }] },
});
</script>
<template>
  <Col :align="param.align">
    <Text :size="param.size">Hello</Text>
  </Col>
</template>
"#;
    let mut spec = compile_sfc("params.vue", src).unwrap().spec;
    let binding = spec.typed_param_binding.clone().unwrap();
    assert_eq!(binding.sites.len(), 2);
    assert_eq!(
        binding.sites[1],
        crate::template_params::ParamSite {
            path: vec![NodeStep::Root, NodeStep::Child(0)],
            field: ParamField::TextSize,
            param: "size".into(),
            integer: true,
        }
    );

    let changed = binding.apply_in_place(
        &mut spec,
        &BTreeMap::from([
            ("size".to_owned(), ParamValue::Number(99.4)),
            ("align".to_owned(), ParamValue::Text("center".into())),
        ]),
    );
    assert!(changed);
    let TemplateNodeKind::Column {
        align, children, ..
    } = &spec.root.kind
    else {
        panic!("expected Column");
    };
    assert_eq!(*align, AxisAlign::Center);
    let TemplateNodeKind::Text { size, .. } = &children[0].kind else {
        panic!("expected Text");
    };
    assert_eq!(*size, Some(40.0));
}

#[test]
fn package_capability_script_parses_and_validates() {
    let raw = "\
format = 1
schema = 6
id = \"user.vue_widget\"
version = \"1.0.0\"
capabilities = [\"template\", \"script\"]
";
    let manifest = PackageManifest::parse(raw).unwrap();
    assert_eq!(
        manifest.capabilities,
        vec![PackageCapability::Template, PackageCapability::Script]
    );
    assert_eq!(PackageCapability::Script.as_str(), "script");
}

#[test]
fn rejects_non_literal_script_macros_and_orphan_v_else() {
    let bad_macro = r#"
<script setup>
const n = "x";
defineMeta({ name: n });
</script>
<template><Box /></template>
"#;
    let errs = compile_sfc_with_policy("bad_macro.vue", bad_macro, ScriptPolicy::AllowRuntime)
        .unwrap_err();
    assert!(errs.iter().any(|d| d.field == "script.macro"));

    let bad_else = "<template>\n  <Text v-else>Orphan</Text>\n</template>";
    let errs = compile_sfc("bad_else.vue", bad_else).unwrap_err();
    assert!(
        errs.iter()
            .any(|d| matches!(d.target, Some(DiagnosticTarget::Source { line: 2, .. })))
    );
}

#[test]
fn load_templates_bundle_loads_vue_sfcs_and_validates_override_params() {
    use crate::template::load_templates_bundle;
    use nanatype_pkg::MemoryFiles;

    let ok_vue = br#"
<script setup>
defineMeta({
  overrides: "nanatype.now_playing",
  default_size: [460, 128]
})
defineParams({
  show_cover: { type: "bool", default: true },
  show_lyrics: { type: "bool", default: true },
  show_progress: { type: "bool", default: true },
  cover_shape: {
    type: "enum",
    default: "rounded",
    options: [
      { id: "rounded", name: "Rounded" },
      { id: "circle", name: "Circle" }
    ]
  },
  compact: { type: "bool", default: false }
})
</script>
<template>
  <NanaFrame>
    <NanaHeader :title="media.title" :subtitle="media.artist" />
  </NanaFrame>
</template>
"#;
    let files = MemoryFiles::new(&[("templates/custom.now_playing.vue", ok_vue)]);
    let bundle = load_templates_bundle(&files).unwrap();
    let spec = bundle.templates.get("custom.now_playing").unwrap();
    assert_eq!(
        spec.used_components,
        vec![KitComponent::NanaFrame, KitComponent::NanaHeader]
    );

    // Override missing required base params from `nanatype.now_playing` must fail closed.
    let bad_vue = br#"
<script setup>
defineMeta({
  overrides: "nanatype.now_playing",
  default_size: [460, 128]
})
defineParams({
  show_cover: { type: "bool", default: true }
})
</script>
<template>
  <NanaFrame />
</template>
"#;
    let bad_files = MemoryFiles::new(&[("templates/bad.now_playing.vue", bad_vue)]);
    let errs = load_templates_bundle(&bad_files).unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.field == "templates.bad.now_playing.overrides"),
        "expected override param validation error, got {errs:?}"
    );
}

#[test]
fn load_templates_bundle_namespaces_ids_from_package_manifest() {
    use crate::template::load_templates_bundle;
    use nanatype_pkg::{MemoryFiles, PACKAGE_MANIFEST};

    let pkg = b"format = 1\nschema = 6\nid = \"example.widgets\"\nversion = \"1.0.0\"\ncapabilities = [\"template\"]\n";
    let card_vue = br#"<script setup>
defineMeta({ name: "Widget", default_size: [300, 120] });
</script>
<template><NanaCard /></template>
"#;
    let files = MemoryFiles::new(&[(PACKAGE_MANIFEST, pkg), ("templates/card.vue", card_vue)]);
    let bundle = load_templates_bundle(&files).unwrap();
    assert_eq!(bundle.pkg_id.as_deref(), Some("example.widgets"));
    let spec = bundle.templates.get("example.widgets/card").unwrap();
    assert_eq!(spec.id, "example.widgets/card");
}

#[test]
fn single_line_display_track_marks_the_subtitle_line_template_only() {
    use crate::{TEMPLATE_DIALOGUE, TEMPLATE_SUBTITLE_LINE, TemplateNodeKind, builtin_templates};

    let builtins = builtin_templates();
    let subtitle = builtins.get(TEMPLATE_SUBTITLE_LINE).unwrap();
    assert!(matches!(
        &subtitle.root.kind,
        TemplateNodeKind::DisplayTrack { single_line: true, children } if children.len() == 1
    ));
    assert!(subtitle.single_line_display());
    assert!(subtitle.uses_display_track());
    assert!(subtitle.used_components.is_empty());
    assert!(!builtins[TEMPLATE_DIALOGUE].single_line_display());
    for (id, spec) in builtins {
        if id != TEMPLATE_SUBTITLE_LINE {
            assert!(!spec.single_line_display(), "{id}");
        }
    }

    let compiled = compile_sfc(
        "nested.vue",
        "<template><Box><display-track single_line /></Box></template>",
    )
    .unwrap();
    assert!(compiled.spec.single_line_display());
}

#[test]
fn builtin_declarative_primitives_compile_while_removed_tags_are_rejected() {
    use crate::{
        LogFeedKind, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TemplateNodeKind,
        builtin_templates, validate_template,
    };

    let builtins = builtin_templates();
    let dialogue = builtins.get(TEMPLATE_DIALOGUE).unwrap();
    assert!(matches!(
        &dialogue.root.kind,
        TemplateNodeKind::DisplayTrack { children, .. }
            if matches!(
                children.as_slice(),
                [node] if matches!(
                    &node.kind,
                    TemplateNodeKind::RichTextReveal {
                        bind,
                        follow_overflow: true,
                        ..
                    } if bind.as_str() == "dialogue.document"
                )
            )
    ));
    assert!(dialogue.used_components.is_empty());
    assert!(dialogue.uses_display_track());
    assert!(dialogue.uses_rich_text_reveal());
    let mut diags = Vec::new();
    validate_template("test.dialogue", dialogue, &BTreeMap::new(), &mut diags);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != nanatype_pkg::Severity::Error),
        "{diags:?}"
    );

    let history = builtins.get(TEMPLATE_HISTORY).unwrap();
    assert!(matches!(
        &history.root.kind,
        TemplateNodeKind::LogFeed {
            feed: LogFeedKind::History,
            searchable: true,
            ..
        }
    ));
    assert!(history.used_components.is_empty());
    assert!(history.uses_log_feed());

    let danmaku = builtins.get(TEMPLATE_DANMAKU).unwrap();
    assert!(matches!(
        &danmaku.root.kind,
        TemplateNodeKind::LogFeed {
            feed: LogFeedKind::Danmaku,
            searchable: true,
            ..
        }
    ));
    assert!(danmaku.used_components.is_empty());
    assert!(danmaku.uses_log_feed());

    for removed in [
        "<template><DialogueFrame /></template>",
        "<template><LogFrame /></template>",
        "<template><Decor image=\"a.png\" /></template>",
        "<template><Shader shader=\"aurora\" /></template>",
        "<template><Component plugin=\"a.b\" name=\"c\" /></template>",
        "<template><Progress :value=\"media.progress\" /></template>",
        "<template><Badge>hi</Badge></template>",
        "<template><Divider /></template>",
        "<template><Overlay /></template>",
    ] {
        let errs = compile_sfc("legacy.vue", removed).unwrap_err();
        assert!(
            errs.iter().any(|e| e.field == "template.tag"),
            "expected removed tag `{removed}` to error cleanly: {errs:?}"
        );
    }
}

#[test]
fn define_meta_fit_defaults_to_reflow_and_accepts_scale() {
    use crate::TemplateFit;

    let plain =
        "<script setup>\ndefineMeta({ name: \"Card\" });\n</script>\n<template><Box /></template>";
    let spec = compile_sfc("plain.vue", plain).unwrap().spec;
    assert_eq!(spec.fit, TemplateFit::Reflow);

    let scaled = "<script setup>\ndefineMeta({ name: \"Card\", fit: \"scale\" });\n</script>\n<template><Box /></template>";
    let spec = compile_sfc("scaled.vue", scaled).unwrap().spec;
    assert_eq!(spec.fit, TemplateFit::Scale);

    let bad = "<script setup>\ndefineMeta({ name: \"Card\", fit: \"stretch\" });\n</script>\n<template><Box /></template>";
    let errs = compile_sfc("bad.vue", bad).unwrap_err();
    assert!(errs.iter().any(|d| d.field == "script.defineMeta.fit"));
}

#[test]
fn oxc_script_handles_regex_nested_templates_const_define_params_and_dynamic_reactive_keys() {
    let decl_only = r#"<script setup>
defineMeta({ name: { "en-US": "DeclOnly" }, default_size: [300, 120] });
const p = defineParams({
  gap: { type: "number", default: 8, min: 0, max: 32 },
});
</script>
<template>
  <Col :gap="param.gap"><Text>ok</Text></Col>
</template>
"#;
    let compiled = compile_sfc("decl.vue", decl_only).expect("const defineParams declarative");
    assert_eq!(compiled.script, ScriptArtifact::None);
    assert_eq!(compiled.spec.script, ScriptArtifact::None);
    assert!(compiled.spec.params.contains_key("gap"));

    let runtime_src = r#"<script setup>
defineMeta({ name: { "en-US": "RuntimeEdge" }, default_size: [360, 140] });
const p = defineParams({
  step: { type: "number", default: 2, min: 1, max: 10 },
});
const pattern = /defineMeta|["'`]|\/\/not-a-comment/;
const fmt = (x) => `inner(${x})`;
const state = reactive({
  dynamicCount: [1, 2, 3].length + p.step,
  nestedLabel: `outer ${fmt(`sub-${pattern.source}`)}`,
});
const summary = computed(() => `${state.nestedLabel}:${state.dynamicCount}`);
exportBinding("summary", summary);
</script>
<template>
  <NanaCard><Text>{{ state.summary }}</Text></NanaCard>
</template>
"#;
    let compiled = compile_sfc_with_policy("runtime.vue", runtime_src, ScriptPolicy::AllowRuntime)
        .expect("runtime edge cases compile cleanly");
    assert_eq!(compiled.script, compiled.spec.script);
    let ScriptArtifact::Module {
        source,
        used_apis,
        declared_state_keys,
        ..
    } = &compiled.spec.script
    else {
        panic!("expected cached ScriptArtifact::Module on TemplateSpec");
    };
    assert!(
        !source.contains("defineMeta("),
        "defineMeta stripped: {source}"
    );
    assert!(
        !source.contains("defineParams("),
        "const p = defineParams(...) stripped: {source}"
    );
    assert!(source.contains("pattern"), "runtime code kept: {source}");
    assert!(used_apis.contains(&ScriptApi::Reactive));
    assert!(used_apis.contains(&ScriptApi::Computed));
    assert!(declared_state_keys.contains(&"dynamicCount".to_owned()));
    assert!(declared_state_keys.contains(&"nestedLabel".to_owned()));
    assert!(declared_state_keys.contains(&"summary".to_owned()));
}

#[test]
fn strips_nanatype_vue_imports_and_rejects_unsupported_esm() {
    let ok_sfc = r#"<script setup>
import { defineMeta, reactive } from '@nanatype/vue';
defineMeta({ name: { "en-US": "ImportedMacros" }, default_size: [320, 120] });
const s = reactive({ count: 1 });
</script>
<template>
  <Col><Text>{{ state.count }}</Text></Col>
</template>
"#;
    let compiled = compile_sfc_with_policy("ok_import.vue", ok_sfc, ScriptPolicy::AllowRuntime)
        .expect("named @nanatype/vue import should strip cleanly");
    let ScriptArtifact::Module { source, .. } = &compiled.script else {
        panic!("expected runtime module");
    };
    assert!(
        !source.contains("@nanatype/vue"),
        "@nanatype/vue import must be stripped from runtime script: {source}"
    );
    assert!(source.contains("reactive("));

    let bad_ext_import = r#"<script setup>
import { foo } from './helper.js';
</script>
<template><Box><Text>hi</Text></Box></template>
"#;
    let errs = compile_sfc_with_policy("bad_ext.vue", bad_ext_import, ScriptPolicy::AllowRuntime)
        .unwrap_err();
    assert!(errs.iter().any(|d| d.field == "script.esm"));

    let bad_export = r#"<script setup>
export const x = 1;
</script>
<template><Box><Text>hi</Text></Box></template>
"#;
    let errs = compile_sfc_with_policy("bad_export.vue", bad_export, ScriptPolicy::AllowRuntime)
        .unwrap_err();
    assert!(errs.iter().any(|d| d.field == "script.esm"));

    let bad_dyn_import = r#"<script setup>
const m = import('./lazy.js');
</script>
<template><Box><Text>hi</Text></Box></template>
"#;
    let errs = compile_sfc_with_policy("bad_dyn.vue", bad_dyn_import, ScriptPolicy::AllowRuntime)
        .unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("dynamic `import()`"))
    );
}

#[test]
fn sfc_allows_skin_params_when_compiled_standalone_and_rejects_removed_box_list_attrs() {
    let sfc_with_skin_param = r#"<script setup>
defineMeta({ name: { "en-US": "SkinParamTest" }, default_size: [300, 120] });
</script>
<template>
  <Col><Text>{{ param.skin_declared_label }}</Text></Col>
</template>
"#;
    let compiled = compile_sfc("skin_param.vue", sfc_with_skin_param)
        .expect("standalone SFC compilation should defer undeclared skin param checks");
    let mut diags = Vec::new();
    crate::validate_template("skin_param", &compiled.spec, &BTreeMap::new(), &mut diags);
    assert!(diags.iter().any(|d| d.message.contains("undeclared param")));

    let bad_box_child = r#"<template><Box child="legacy"><Text>hi</Text></Box></template>"#;
    let errs = compile_sfc("bad_box_child.vue", bad_box_child).unwrap_err();
    assert!(errs.iter().any(|d| d.field == "template.box.child"));

    let bad_box_tail = r#"<template><Box tail="bottom"><Text>hi</Text></Box></template>"#;
    let errs = compile_sfc("bad_box_tail.vue", bad_box_tail).unwrap_err();
    assert!(errs.iter().any(|d| d.field == "template.box.tail"));

    let bad_list_empty = r#"<template><Row v-for="m in chat.messages" empty="none"><Text>{{ item.text }}</Text></Row></template>"#;
    let errs = compile_sfc("bad_list_empty.vue", bad_list_empty).unwrap_err();
    assert!(errs.iter().any(|d| d.field == "template.list.empty"));

    let bad_image_blur = r#"<template><Image src="bind:media.cover" blur="8" /></template>"#;
    let errs = compile_sfc("bad_image_blur.vue", bad_image_blur).unwrap_err();
    assert!(errs.iter().any(|d| d.field == "template.image.blur"));
}

#[test]
fn rejects_strict_script_setup_hazards_and_unsupported_template_events() {
    for (case, src) in [
        (
            "primitive reactive",
            "<script setup>\nconst n = reactive(0);\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "array reactive",
            "<script setup>\nconst a = reactive([1, 2]);\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "unexported standalone computed",
            "<script setup>\nconst state = reactive({ n: 1 });\nconst c = computed(() => state.n * 2);\n</script><template><Box><Text>{{ state.n }}</Text></Box></template>",
        ),
        (
            "computed inside class method",
            "<script setup>\nclass H { f() { return computed(() => 1); } }\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "primitive reactive inside class static block",
            "<script setup>\nclass H { static { reactive('bad'); } }\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "primitive reactive behind optional chaining",
            "<script setup>\nconst state = reactive?.(0);\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "aliased @nanatype/vue import",
            "<script setup>\nimport { reactive as r } from '@nanatype/vue';\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "unknown @nanatype/vue import",
            "<script setup>\nimport { notARealApi } from '@nanatype/vue';\n</script><template><Box><Text>hi</Text></Box></template>",
        ),
        (
            "@click on non-KitComponent element",
            "<template><Box @click=\"go\"><Text>hi</Text></Box></template>",
        ),
        (
            "v-on:click on non-KitComponent element",
            "<template><Row v-on:click=\"go\"><Text>hi</Text></Row></template>",
        ),
        (
            "unsupported event on KitComponent",
            "<template><NanaBadge @dblclick=\"go\">hi</NanaBadge></template>",
        ),
    ] {
        let errs =
            compile_sfc_with_policy("bad.vue", src, ScriptPolicy::AllowRuntime).expect_err(case);
        assert!(!errs.is_empty(), "{case}");
    }

    // Inline exportBinding with computed compiles cleanly.
    let inline_export = r#"<script setup>
const state = reactive({ n: 1 });
exportBinding("doubled", computed(() => state.n * 2));
</script>
<template><NanaCard><Text>{{ state.doubled }}</Text></NanaCard></template>
"#;
    let compiled =
        compile_sfc_with_policy("ok_inline.vue", inline_export, ScriptPolicy::AllowRuntime)
            .expect("inline exportBinding computed compiles");
    assert!(matches!(
        &compiled.script,
        ScriptArtifact::Module { declared_state_keys, .. }
            if declared_state_keys == &vec!["doubled".to_owned(), "n".to_owned()]
    ));
}
