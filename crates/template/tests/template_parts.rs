use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_pkg::{MemoryFiles, PACKAGE_MANIFEST};
use nanatype_style::{
    Capabilities, CapabilityGroup, ContractId, PartAvailability, PartRegistry, PartRole,
    TEMPLATE_ATTRIBUTE, TEMPLATE_TAG,
};
use nanatype_template::{
    NodeStep, TemplateNodeKind, TemplatePartBinding, TemplatePartExport, TemplatePartKind,
    TemplatePartPresence, TemplateSpec, compile_sfc, load_templates_bundle, validate_template,
};

fn compile(source: &str) -> TemplateSpec {
    compile_sfc("test.vue", source)
        .unwrap_or_else(|errors| panic!("expected template to compile: {errors:?}"))
        .spec
}

fn diagnostics(source: &str) -> Vec<String> {
    match compile_sfc("test.vue", source) {
        Ok(compiled) => panic!("expected template to fail, got {:?}", compiled.spec.parts),
        Err(errors) => errors.into_iter().map(|error| error.message).collect(),
    }
}

#[test]
fn static_part_exports_build_a_template_contract_and_register() {
    let mut spec = compile(
        r#"
<template>
  <Box part="surface">
    <Row part="display">
      <Text part="title">Title</Text>
      <Image part="media" src="images/cover.png" />
    </Row>
  </Box>
</template>
"#,
    );
    spec.id = "com.example.widgets/card".into();

    let surface = spec
        .parts
        .iter()
        .find(|part| part.name == "surface")
        .expect("surface export");
    assert_eq!(surface.presence, TemplatePartPresence::Required);
    assert!(!surface.repeatable);
    assert_eq!(
        surface.bindings,
        vec![TemplatePartBinding {
            path: vec![NodeStep::Root],
            kind: TemplatePartKind::Surface,
        }]
    );

    let display = spec
        .parts
        .iter()
        .find(|part| part.name == "display")
        .expect("local display export");
    assert_eq!(display.bindings[0].kind, TemplatePartKind::Layout);

    let contract = spec.template_part_contract().expect("contract builds");
    assert_eq!(
        contract.contract,
        ContractId::template("com.example.widgets/card", 1).unwrap()
    );
    assert_eq!(contract.parts[0].id.name.as_ref(), "root");
    assert_eq!(contract.parts[0].role, PartRole::Root);
    assert_eq!(contract.parts[0].availability, PartAvailability::REQUIRED);

    let surface_part = contract
        .parts
        .iter()
        .find(|part| part.id.name.as_ref() == "surface")
        .expect("surface contract");
    assert_eq!(surface_part.role, PartRole::Surface);
    assert!(surface_part.supports(CapabilityGroup::Frame));
    assert!(surface_part.supports(CapabilityGroup::Shader));
    assert!(surface_part.supports(CapabilityGroup::Material));

    let title = contract
        .parts
        .iter()
        .find(|part| part.id.name.as_ref() == "title")
        .expect("shared title contract");
    let builtin = PartRegistry::builtin();
    let shared_title = builtin
        .part_by_name(builtin.shared_template_contract().unwrap(), "title")
        .expect("builtin shared title");
    assert_eq!(title.role, PartRole::Text);
    assert_eq!(title.capabilities, shared_title.capabilities);
    assert_eq!(title.safety, shared_title.safety);
    assert_eq!(title.states, shared_title.states);
    assert!(title.is_public_attribute(TEMPLATE_ATTRIBUTE));
    assert_eq!(contract.contract.tag.as_ref(), TEMPLATE_TAG);

    let mut registry = PartRegistry::builtin();
    let registered = spec
        .register_template_parts(&mut registry)
        .expect("template contract registers");
    assert_eq!(registered, contract.contract);
    assert_eq!(
        registry.template_contract("com.example.widgets/card"),
        Some(&contract.contract)
    );
}

#[test]
fn same_named_local_parts_are_isolated_by_template_identity() {
    let source = r#"
<template>
  <Box part="surface">
    <Text part="value">Value</Text>
  </Box>
</template>
"#;
    let mut first = compile(source);
    first.id = "com.example.one/card".into();
    let mut second = compile(source);
    second.id = "com.example.two/card".into();

    let mut registry = PartRegistry::builtin();
    let first_id = first.register_template_parts(&mut registry).unwrap();
    let second_id = second.register_template_parts(&mut registry).unwrap();
    assert_ne!(first_id, second_id);

    let first_value = registry
        .part_by_name(&first_id, "value")
        .expect("first local value");
    let second_value = registry
        .part_by_name(&second_id, "value")
        .expect("second local value");
    assert_eq!(first_value.id.name, second_value.id.name);
    assert_ne!(first_value.id.contract, second_value.id.contract);
    assert_eq!(
        registry.contract_id_by_identity("com.example.one/card"),
        Some(&first_id)
    );
    assert_eq!(
        registry.contract_id_by_identity("com.example.two/card"),
        Some(&second_id)
    );

    let override_spec = compile(source);
    let resolved = override_spec
        .register_template_parts_for_id("nanatype.now_playing", &mut registry)
        .expect("override registers under its resolved target ID");
    assert_eq!(resolved.identity.as_ref(), "nanatype.now_playing");
}

#[test]
fn loaded_package_templates_use_the_canonical_package_template_id() {
    let package = br#"
format = 1
schema = 6
id = "com.example.widgets"
version = "1.0.0"
capabilities = ["template"]
"#;
    let source = br#"
<template>
  <Box part="surface">
    <Text part="value">Value</Text>
  </Box>
</template>
"#;
    let files = MemoryFiles::new(&[
        (PACKAGE_MANIFEST, package.as_slice()),
        ("templates/counter.vue", source.as_slice()),
    ]);
    let bundle = load_templates_bundle(&files).expect("template package loads");
    let spec = bundle
        .templates
        .get("com.example.widgets/counter")
        .expect("namespaced template");
    assert_eq!(spec.id, "com.example.widgets/counter");

    let mut registry = PartRegistry::builtin();
    let contract = spec
        .register_template_parts(&mut registry)
        .expect("loaded template contract registers");
    assert_eq!(contract.identity.as_ref(), "com.example.widgets/counter");
}

#[test]
fn kit_component_part_exports_the_outer_root_and_keeps_slot_paths() {
    let mut spec = compile(
        r#"
<template>
  <NanaCard part="counter-card">
    <Text part="title">Title</Text>
  </NanaCard>
</template>
"#,
    );

    let card = spec
        .parts
        .iter()
        .find(|part| part.name == "counter-card")
        .expect("component root export");
    assert_eq!(card.bindings.len(), 1);
    assert_eq!(card.bindings[0].kind, TemplatePartKind::ComponentRoot);
    assert_eq!(card.bindings[0].path, vec![NodeStep::Root]);

    let title = spec
        .parts
        .iter()
        .find(|part| part.name == "title")
        .expect("slot child export");
    assert_eq!(
        title.bindings[0].path,
        vec![
            NodeStep::Root,
            NodeStep::KitSlot {
                slot: "default".into(),
                index: 0,
            },
        ]
    );

    let TemplateNodeKind::KitComponent { props, .. } = &spec.root.kind else {
        panic!("expected NanaCard root");
    };
    assert!(
        !props.contains_key("part"),
        "part must not leak into component props"
    );

    spec.id = "com.example.widgets/kit-part".into();
    let contract = spec.template_part_contract().unwrap();
    let card = contract
        .parts
        .iter()
        .find(|part| part.id.name.as_ref() == "counter-card")
        .unwrap();
    assert_eq!(card.role, PartRole::Slot);
    assert_eq!(card.capabilities, Capabilities::empty());
}

#[test]
fn alternative_branches_merge_and_repeated_nodes_are_repeatable() {
    let mut spec = compile(
        r#"
<template>
  <Column>
    <Text v-if="media.has_track" part="value">Playing</Text>
    <Text v-else part="value">Stopped</Text>
    <Row v-for="msg in chat.messages" part="item" />
    <Text v-for="msg in chat.messages" part="line">{{ msg.text }}</Text>
  </Column>
</template>
"#,
    );

    let value = spec
        .parts
        .iter()
        .find(|part| part.name == "value")
        .expect("merged value export");
    assert_eq!(value.presence, TemplatePartPresence::Conditional);
    assert!(!value.repeatable);
    assert_eq!(value.bindings.len(), 2);
    assert_eq!(
        value.bindings[0].path,
        vec![NodeStep::Root, NodeStep::Child(0)]
    );
    assert_eq!(
        value.bindings[1].path,
        vec![NodeStep::Root, NodeStep::Child(1)]
    );

    let item = spec
        .parts
        .iter()
        .find(|part| part.name == "item")
        .expect("shared repeatable item");
    assert!(item.repeatable);
    assert_eq!(item.presence, TemplatePartPresence::Optional);
    assert!(item.bindings[0].path.ends_with(&[NodeStep::ListItem]));

    let line = spec
        .parts
        .iter()
        .find(|part| part.name == "line")
        .expect("local repeatable line");
    assert!(line.repeatable);
    assert_eq!(line.presence, TemplatePartPresence::Optional);

    spec.id = "com.example.widgets/branches".into();
    let contract = spec.template_part_contract().unwrap();
    let line_contract = contract
        .parts
        .iter()
        .find(|part| part.id.name.as_ref() == "line")
        .unwrap();
    assert_eq!(line_contract.availability, PartAvailability::REPEATABLE);
}

#[test]
fn part_ir_round_trips_through_serialization_and_rebuilds_the_same_contract() {
    let mut spec = compile(
        r#"
<template>
  <Box part="surface">
    <Text part="title">Title</Text>
  </Box>
</template>
"#,
    );
    spec.id = "com.example.widgets/roundtrip".into();

    let json = serde_json::to_string(&spec.parts).expect("serialize part exports");
    let serialized: Vec<TemplatePartExport> =
        serde_json::from_str(&json).expect("deserialize part exports");
    assert_eq!(serialized, spec.parts);

    let rebuilt = TemplateSpec {
        id: spec.id.clone(),
        root: spec.root.clone(),
        parts: serialized,
        ..TemplateSpec::default()
    };
    assert_eq!(
        rebuilt.template_part_contract().unwrap(),
        spec.template_part_contract().unwrap()
    );

    let patched = Arc::new(spec.clone()).with_params(&BTreeMap::new());
    assert_eq!(patched.parts, spec.parts);
}

#[test]
fn rejects_dynamic_malformed_reserved_and_fragment_part_declarations() {
    let cases = [
        (
            r#"<template><Text :part="media.title">x</Text></template>"#,
            "static literal",
        ),
        (
            r#"<template><Text v-bind:part="'value'">x</Text></template>"#,
            "static literal",
        ),
        (
            r#"<template><Text part="Value">x</Text></template>"#,
            "invalid template part",
        ),
        (
            r#"<template><Text part="bad_name">x</Text></template>"#,
            "invalid template part",
        ),
        (
            r#"<template><Text part="">x</Text></template>"#,
            "invalid template part",
        ),
        (
            r#"<template><Text part>x</Text></template>"#,
            "requires a static",
        ),
        (
            r#"<template><Text part="{{ state.name }}">x</Text></template>"#,
            "invalid template part",
        ),
        (
            r#"<template><Text part="root">x</Text></template>"#,
            "implicit",
        ),
        (
            r#"<template><template part="value"><Text>x</Text></template></template>"#,
            "concrete template node",
        ),
        (
            r#"<template part="value"><Text>x</Text></template>"#,
            "SFC block itself",
        ),
        (
            r#"<template><Text part="a" part="b">x</Text></template>"#,
            "only one `part`",
        ),
        (
            r#"<template><Text part="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">x</Text></template>"#,
            "invalid template part",
        ),
    ];
    for (source, expected) in cases {
        let messages = diagnostics(source);
        assert!(
            messages.iter().any(|message| message.contains(expected)),
            "expected `{expected}` for {source}, got {messages:?}"
        );
    }
}

#[test]
fn rejects_duplicate_incompatible_and_host_root_exports() {
    let duplicate = diagnostics(
        r#"<template><Row><Text part="value">a</Text><Text part="value">b</Text></Row></template>"#,
    );
    assert!(
        duplicate
            .iter()
            .any(|message| message.contains("more than once")),
        "unexpected diagnostics: {duplicate:?}"
    );

    let shared_role = diagnostics(r#"<template><Row part="title"><Text>x</Text></Row></template>"#);
    assert!(
        shared_role
            .iter()
            .any(|message| message.contains("shared vocabulary")),
        "unexpected diagnostics: {shared_role:?}"
    );

    let component_root =
        diagnostics(r#"<template><NanaCard part="surface"><Text>x</Text></NanaCard></template>"#);
    assert!(
        component_root
            .iter()
            .any(|message| message.contains("shared vocabulary")),
        "unexpected diagnostics: {component_root:?}"
    );

    let host_root = diagnostics(
        r#"<template><DisplayTrack part="body"><Text>x</Text></DisplayTrack></template>"#,
    );
    assert!(
        host_root
            .iter()
            .any(|message| message.contains("cannot be exported")),
        "unexpected diagnostics: {host_root:?}"
    );

    let conflicting_kinds = diagnostics(
        r#"<template><Row><Row v-if="media.has_track" part="widget" /><NanaCard v-else part="widget" /></Row></template>"#,
    );
    assert!(
        conflicting_kinds
            .iter()
            .any(|message| message.contains("incompatible node kinds")),
        "unexpected diagnostics: {conflicting_kinds:?}"
    );
}

#[test]
fn validation_rejects_manually_constructed_invalid_part_exports() {
    let mut spec = TemplateSpec {
        id: "com.example/manual".into(),
        ..TemplateSpec::default()
    };
    spec.parts.push(TemplatePartExport {
        name: "root".into(),
        presence: TemplatePartPresence::Required,
        repeatable: false,
        bindings: vec![TemplatePartBinding {
            path: vec![NodeStep::Root],
            kind: TemplatePartKind::Surface,
        }],
    });

    let mut diagnostics = Vec::new();
    validate_template(
        "com.example/manual",
        &spec,
        &BTreeMap::new(),
        &mut diagnostics,
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("implicit")),
        "unexpected diagnostics: {diagnostics:?}"
    );

    let mut dangling = TemplateSpec {
        id: "com.example/dangling".into(),
        ..TemplateSpec::default()
    };
    dangling.parts.push(TemplatePartExport {
        name: "value".into(),
        presence: TemplatePartPresence::Required,
        repeatable: false,
        bindings: vec![TemplatePartBinding {
            path: vec![NodeStep::Root, NodeStep::Child(0)],
            kind: TemplatePartKind::Text,
        }],
    });
    diagnostics.clear();
    validate_template(
        "com.example/dangling",
        &dangling,
        &BTreeMap::new(),
        &mut diagnostics,
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("binding 0 is invalid")),
        "unexpected diagnostics: {diagnostics:?}"
    );
}
