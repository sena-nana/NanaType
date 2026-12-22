use std::sync::Arc;

use nanatype_pkg::{MemoryFiles, SkinFiles, SkinOrigin};
use nanatype_skin::load;
use nanatype_style::{PartId, PartNode, PartTree, StyleResolveEnv};

const FRAME: &[u8] = include_bytes!("../builtin/vanilla/still.png");
const SHADER: &[u8] =
    br#"fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(i.accent.rgb, 1.0); }"#;

fn leak(value: String) -> &'static [u8] {
    Box::leak(value.into_bytes().into_boxed_slice())
}

fn package_with(css: &str, with_frame: bool) -> Arc<dyn SkinFiles> {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.ntcss"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "template"]
"#
        .into(),
    );
    let skin = leak(
        r#"
[meta]
schema = 6
id = "test.ntcss"
version = "1.0.0"

[shaders.holo]
source = "holo.wgsl"
"#
        .into(),
    );
    let template = leak(
        r#"
<template>
  <Text part="title">Title</Text>
</template>
"#
        .into(),
    );
    let css = leak(css.to_owned());
    let mut files = vec![
        ("package.toml", package),
        ("skin.toml", skin),
        ("skin.ntcss", css),
        ("templates/widget.vue", template),
        ("holo.wgsl", SHADER),
    ];
    if with_frame {
        files.push(("frame.png", FRAME));
    }
    Arc::new(MemoryFiles::new(&files))
}

#[test]
fn ntcss_closure_registers_template_parts_resources_and_shader_plan() {
    let files = package_with(
        r#"
:root { --card: #123456; }
nana-card[part="surface"] {
  background: var(--card);
  -nt-frame: nine-slice("frame.png", 8px);
}
nana-dialogue[part="box"] {
  -nt-shader: effect("holo") overlay;
}
template[data-template="test.ntcss/widget"][part="title"] {
  width: 140px;
}
"#,
        true,
    );
    let loaded = load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("package with skin.ntcss loads");
    let skin = loaded.skin;
    let compiled = skin.compiled_style();
    assert!(
        compiled
            .resource_refs()
            .iter()
            .any(|resource| resource.path.as_ref() == "frame.png")
    );
    assert!(skin.shader_plan.is_some());
    assert!(
        skin.referenced_files()
            .iter()
            .any(|(_, path, _)| *path == "frame.png")
    );

    let contract = skin
        .part_registry
        .template_contract("test.ntcss/widget")
        .expect("template contract registered before style compile");
    let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
    root.push_child(PartNode::new(PartId::new(contract.clone(), "title")));
    let tree = PartTree::new(root);
    let resolved = compiled
        .resolve_path(&tree, &[0], &StyleResolveEnv::default())
        .unwrap()
        .expect("title rule resolves");
    assert_eq!(
        resolved.layout.width,
        Some(nanatype_style::LengthSpec::Px(140.0))
    );
}

#[test]
fn registry_prepare_entry_builds_the_compiled_style_shader_plan() {
    let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let skin = registry.load("nanatype.crayon").unwrap().skin;
    assert!(
        skin.shader_plan.is_some(),
        "the lazy registry prepare path must rebuild the CSS shader plan"
    );
}

#[test]
fn ntcss_resource_references_are_checked_in_the_owning_layer() {
    let files = package_with(
        r#"nana-card[part="surface"] { -nt-frame: nine-slice("missing.png", 8px); }"#,
        false,
    );
    let errors = load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect_err("missing CSS resource is rejected");
    assert!(errors.iter().any(|error| error.field == "skin.ntcss"));
}

#[test]
fn skin_ntcss_loads_without_a_skin_toml_visual_manifest() {
    let package = leak(
        r#"
format = 1
schema = 6
id = "test.css-only"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#
        .into(),
    );
    let css = leak(r#"nana-card[part="surface"] { background: #123456; }"#.into());
    let files: Arc<dyn SkinFiles> = Arc::new(MemoryFiles::new(&[
        ("package.toml", package),
        ("skin.ntcss", css),
    ]));
    let loaded = load(files, SkinOrigin::Builtin, &(), env!("CARGO_PKG_VERSION"))
        .expect("skin.ntcss is the visual source and skin.toml is optional");
    assert_eq!(loaded.skin.style.sources.len(), 1);
    assert!(
        nanatype_skin::check_skin_template_compat(
            &loaded.skin,
            &[nanatype_template::KitComponent::NanaCard],
        )
        .compatible
    );
    let all = nanatype_skin::check_skin_template_compat(
        &loaded.skin,
        &nanatype_template::KitComponent::ALL,
    );
    assert!(!all.compatible);
    assert!(
        all.missing_components
            .contains(&nanatype_template::KitComponent::NanaPanel)
    );
}

#[test]
fn inherited_ntcss_export_qualifies_base_resources_and_reloads_offline() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.css");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(
        base.join("package.toml"),
        r#"
format = 1
schema = 6
id = "base.css"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "resources"]

[name]
en-US = "Base CSS"
"#,
    )
    .unwrap();
    std::fs::write(
        base.join("skin.ntcss"),
        r#"nana-card[part="surface"] { -nt-frame: nine-slice("paper.png", 8px); }"#,
    )
    .unwrap();
    std::fs::write(base.join("paper.png"), FRAME).unwrap();

    let child = dir.path().join("child.css");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(
        child.join("package.toml"),
        r#"
format = 1
schema = 6
id = "child.css"
version = "1.0.0"
min_app = "1.0.0"
base = "base.css"
capabilities = ["skin"]

[name]
en-US = "Child CSS"

[dependencies]
"base.css" = "1.0.0"
"#,
    )
    .unwrap();
    std::fs::write(
        child.join("skin.ntcss"),
        r#"nana-card[part="surface"] { border-width: 2px; }"#,
    )
    .unwrap();

    let registry = nanatype_skin::SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    assert!(
        registry
            .entries()
            .iter()
            .any(|entry| entry.id == "base.css" && entry.loads()),
        "base entry errors: {:?}",
        registry
            .entries()
            .iter()
            .filter(|entry| entry.id == "base.css")
            .map(|entry| &entry.errors)
            .collect::<Vec<_>>()
    );
    let archive = dir.path().join("child.css.ntpkg");
    registry.export("child.css", &archive).unwrap();
    let inspected = nanatype_skin::SkinRegistry::new(None, "1.0.0")
        .inspect_archive(&archive)
        .expect("exported CSS closure reloads offline");
    let style = &inspected.skin.style;
    assert!(
        style
            .resource_paths
            .iter()
            .any(|path| path == "pkg:base.css/paper.png")
    );
    assert!(
        inspected
            .skin
            .referenced_files()
            .iter()
            .any(|(_, path, _)| *path == "pkg:base.css/paper.png")
    );

    let inherited = dir.path().join("child.inherit");
    std::fs::create_dir_all(&inherited).unwrap();
    std::fs::write(
        inherited.join("package.toml"),
        r#"
format = 1
schema = 6
id = "child.inherit"
version = "1.0.0"
min_app = "1.0.0"
base = "base.css"
capabilities = ["skin"]

[name]
en-US = "Inherited CSS"

[dependencies]
"base.css" = "1.0.0"
"#,
    )
    .unwrap();
    let registry = nanatype_skin::SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let inherited_archive = dir.path().join("child.inherit.ntpkg");
    registry
        .export("child.inherit", &inherited_archive)
        .expect("a child without its own stylesheet can still export");
    let inspected = nanatype_skin::SkinRegistry::new(None, "1.0.0")
        .inspect_archive(&inherited_archive)
        .expect("the single inherited stylesheet is flattened into the archive");
    let style = &inspected.skin.style;
    assert!(
        style
            .sources
            .iter()
            .any(|source| source.css.contains("nine-slice")),
        "the inherited stylesheet content must survive export"
    );
    assert!(
        style
            .resource_paths
            .iter()
            .any(|path| path == "pkg:base.css/paper.png")
    );
}
