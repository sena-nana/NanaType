use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use nana_ui_core::LengthSpec;
use nanatype_style::{
    CompiledSkinStyle, ComponentValue, ContainerContext, ContourKind, ContractError, ContractId,
    DecorAnchor, MediaEnv, MotifKind, NanaPropertyParser, NanaStyleOp, ParentRule,
    ParsedNanaProperty, PartAvailability, PartContract, PartId, PartNode, PartRegistry, PartRole,
    PartTree, PropertyParseContext, PropertyParseError, PropertyParserRegistry,
    SHARED_TEMPLATE_IDENTITY, ShaderTarget, StyleDiagnosticCode, StyleOp, StyleResolveEnv,
    StyleResourceKind, StyleResourceRole, StyleSourceFile, TEMPLATE_TAG,
};

fn part_id(registry: &PartRegistry, tag: &str, part: &str) -> PartId {
    let contract = registry
        .contract_id_by_tag(tag)
        .unwrap_or_else(|| panic!("builtin contract {tag}"));
    PartId::new(contract.clone(), part)
}

fn compile(css: &str) -> Result<CompiledSkinStyle, Vec<nanatype_style::StyleDiagnostic>> {
    CompiledSkinStyle::compile(
        "skin.ntcss",
        css,
        &PartRegistry::builtin(),
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
}

fn card_tree(registry: &PartRegistry, variant: &str) -> PartTree {
    let mut root =
        PartNode::new(part_id(registry, "nana-card", "root")).with_state("variant", variant);
    root.push_child(PartNode::new(part_id(registry, "nana-card", "surface")));
    PartTree::new(root)
}

fn dialogue_minimal_tree(registry: &PartRegistry) -> PartTree {
    let mut root =
        PartNode::new(part_id(registry, "nana-dialogue", "root")).with_state("source", "display");
    let mut box_node = PartNode::new(part_id(registry, "nana-dialogue", "box"));
    let mut content = PartNode::new(part_id(registry, "nana-dialogue", "content"));
    content.push_child(PartNode::new(part_id(registry, "nana-dialogue", "body")));
    box_node.push_child(content);
    root.push_child(box_node);
    PartTree::new(root)
}

fn history_tree(registry: &PartRegistry, rows: usize) -> PartTree {
    let mut root = PartNode::new(part_id(registry, "nana-history", "root"));
    let mut panel = PartNode::new(part_id(registry, "nana-history", "panel"));
    let mut list = PartNode::new(part_id(registry, "nana-history", "list"));
    for _ in 0..rows {
        let mut row =
            PartNode::new(part_id(registry, "nana-history", "row")).with_state("event", "gift");
        row.push_child(PartNode::new(part_id(registry, "nana-history", "bubble")));
        list.push_child(row);
    }
    panel.push_child(list);
    root.push_child(panel);
    PartTree::new(root)
}

fn register_template(registry: &mut PartRegistry, template_id: &str) -> ContractId {
    let contract = ContractId::template(template_id, 1).unwrap();
    let parts = [
        PartContract::new(
            contract.part("root"),
            PartRole::Root,
            PartAvailability::REQUIRED,
        )
        .as_root(),
        PartContract::new(
            contract.part("title"),
            PartRole::Text,
            PartAvailability::CONDITIONAL,
        )
        .with_any_parent(),
        PartContract::new(
            contract.part("value"),
            PartRole::Text,
            PartAvailability::CONDITIONAL,
        )
        .with_any_parent(),
    ];
    registry.register_contract(contract.clone(), parts).unwrap();
    contract
}

fn template_tree(_registry: &PartRegistry, contract: &ContractId) -> PartTree {
    let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
    root.push_child(PartNode::new(PartId::new(contract.clone(), "title")));
    root.push_child(PartNode::new(PartId::new(contract.clone(), "value")));
    PartTree::new(root)
}

fn register_template_with_parts(
    registry: &mut PartRegistry,
    template_id: &str,
    extra: &[(&str, PartRole, PartAvailability)],
) -> ContractId {
    let contract = ContractId::template(template_id, 1).unwrap();
    let mut parts = vec![
        PartContract::new(
            contract.part("root"),
            PartRole::Root,
            PartAvailability::REQUIRED,
        )
        .as_root(),
    ];
    for (name, role, availability) in extra {
        parts.push(PartContract::new(contract.part(*name), *role, *availability).with_any_parent());
    }
    registry.register_contract(contract.clone(), parts).unwrap();
    contract
}

#[test]
fn default_registry_implements_normative_dialogue_and_history_examples() {
    let registry = PartRegistry::builtin();
    let tags: Vec<_> = registry.contract_tags().collect();
    assert_eq!(tags.len(), 15);
    assert!(registry.contract_id_by_tag("display-track").is_none());
    assert!(registry.contract_id_by_tag("log-feed").is_none());

    let dialogue = registry.contract_id_by_tag("nana-dialogue").unwrap();
    let content = registry.part_by_name(dialogue, "content").unwrap();
    assert_eq!(content.availability, PartAvailability::REQUIRED);
    let decor = registry.part_by_name(dialogue, "decor").unwrap();
    assert!(decor.availability.repeatable);
    assert_eq!(
        decor.parent,
        ParentRule::OneOf([Arc::<str>::from("root"), Arc::<str>::from("box")].into())
    );

    let history = registry.contract_id_by_tag("nana-history").unwrap();
    let row = registry.part_by_name(history, "row").unwrap();
    assert!(row.availability.repeatable);
    assert_eq!(
        registry
            .part_by_name(history, "bubble")
            .unwrap()
            .availability,
        PartAvailability::REQUIRED
    );

    let style = CompiledSkinStyle::compile(
        "parts.css",
        r#"
        nana-dialogue[data-source="display"][part="box"] {
          width: 180px;
          -nt-frame: url("frame.png");
        }
        nana-history[data-event="gift"][part="bubble"] {
          background-color: #123456;
          -nt-material: paper;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();

    let dialogue_tree = dialogue_minimal_tree(&registry);
    let box_style = style
        .resolve_path(&dialogue_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        box_style.layout.width,
        Some(LengthSpec::Px(180.0)),
        "{box_style:#?}"
    );
    assert!(
        box_style
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Frame(_)))
    );

    let history_tree = history_tree(&registry, 1);
    let bubble_style = style
        .resolve_path(&history_tree, &[0, 0, 0, 0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(
        bubble_style
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Material(_)))
    );
}

#[test]
fn documented_frame_decor_material_and_shader_forms_lower_to_typed_ops() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "documented.ntcss",
        r#"
        nana-dialogue[part="box"] {
          -nt-frame: nine-slice("images/frame.png", 12px);
          -nt-material: material("paper");
          -nt-shader: effect("hologram") overlay;
        }
        nana-dialogue[part="decor"] {
          -nt-decor: image("images/ornament.png") top-right / 24px 0.75;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();

    let tree = dialogue_minimal_tree(&registry);
    let box_style = style
        .resolve_path(&tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(box_style.nana_ops.iter().any(|op| matches!(
        op,
        NanaStyleOp::Frame(frame)
            if frame.slice == Some([LengthSpec::Px(12.0); 4])
    )));
    assert!(box_style.nana_ops.iter().any(|op| matches!(
        op,
        NanaStyleOp::Shader(shader)
            if matches!(shader.source, nanatype_style::StyleSource::Named(ref name) if name.as_ref() == "hologram")
                && shader.target == ShaderTarget::Overlay
    )));
    assert!(box_style.nana_ops.iter().any(|op| matches!(
        op,
        NanaStyleOp::Material(material)
            if matches!(material.source, nanatype_style::StyleSource::Named(ref name) if name.as_ref() == "paper")
    )));

    let decor = PartNode::new(part_id(&registry, "nana-dialogue", "decor"));
    let mut root = dialogue_minimal_tree(&registry).root;
    root.push_child(decor);
    let tree = PartTree::new(root);
    let decor_path = tree.paths_to_part(&part_id(&registry, "nana-dialogue", "decor"))[0].clone();
    let decor_style = style
        .resolve_path(&tree, &decor_path, &Default::default())
        .unwrap()
        .unwrap();
    assert!(decor_style.nana_ops.iter().any(|op| matches!(
        op,
        NanaStyleOp::Decor(decor)
            if decor.anchor == Some(DecorAnchor::TopRight)
                && decor.size == Some(LengthSpec::Px(24.0))
                && decor.opacity == Some(0.75)
    )));
}

#[test]
fn shader_layers_require_exact_part_grants() {
    let registry = PartRegistry::builtin();
    let errors = CompiledSkinStyle::compile(
        "denied.ntcss",
        r#"nana-dialogue[part="box"] { -nt-shader: effect("hologram") artwork; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.code == StyleDiagnosticCode::CapabilityDenied)
    );

    CompiledSkinStyle::compile(
        "granted.ntcss",
        r#"nana-dialogue[part="decor"] { -nt-shader: effect("hologram") artwork; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
}

#[test]
fn contract_compatibility_tracks_every_public_field() {
    let registry = PartRegistry::builtin();
    let shared = registry
        .part_by_name(registry.shared_template_contract().unwrap(), "title")
        .unwrap()
        .clone();
    let mut missing_states = shared.clone();
    missing_states.states = Arc::from([]);
    assert!(!shared.is_compatible_with(&missing_states));

    let mut missing_grant = shared.clone();
    missing_grant.shader_grants = nanatype_style::ShaderGrants::NONE;
    assert!(!shared.is_compatible_with(&missing_grant));

    let mut different_availability = shared.clone();
    different_availability.availability = PartAvailability::REQUIRED;
    assert!(!shared.is_compatible_with(&different_availability));

    let mut private_attribute = shared.clone();
    private_attribute.public_attributes = Arc::from([]);
    assert!(!shared.is_compatible_with(&private_attribute));
}

#[test]
fn safety_rejects_clipping_zero_size_filters_and_singular_transforms() {
    let registry = PartRegistry::builtin();
    let cases = [
        r#"nana-dialogue[part="body"] { clip-path: inset(50%); }"#,
        r#"nana-dialogue[part="body"] { width: 0px; }"#,
        r#"nana-dialogue[part="body"] { filter: brightness(0); }"#,
        r#"nana-dialogue[part="body"] { transform: scale(0); }"#,
        r#"nana-dialogue[part="body"] { height: 1px; overflow: hidden; }"#,
        r#"nana-dialogue[part="body"] { width: 0em; }"#,
        r#"nana-dialogue[part="body"] { font-size: 0; }"#,
        r#"nana-dialogue[part="body"] { line-height: 0; }"#,
    ];
    for (index, css) in cases.into_iter().enumerate() {
        let errors = CompiledSkinStyle::compile(
            format!("unsafe-{index}.ntcss"),
            css,
            &registry,
            &PropertyParserRegistry::builtin(),
            Default::default(),
        )
        .expect_err("unsafe rule must be rejected");
        assert!(
            errors
                .iter()
                .any(|error| error.code == StyleDiagnosticCode::SemanticSafety),
            "{css}: {errors:#?}"
        );
    }
}

#[test]
fn font_faces_and_root_variable_urls_enter_the_resource_closure() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "resources.ntcss",
        r#"
        @font-face {
          font-family: "Skin Face";
          src: url("fonts/face.ttf");
        }
        :root {
          --asset: url("images/pointer.png");
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    assert!(style.resource_refs().iter().any(|resource| {
        resource.kind == StyleResourceKind::Font
            && resource.role == StyleResourceRole::Font
            && resource.path.as_ref() == "fonts/face.ttf"
    }));
    assert!(style.resource_refs().iter().any(|resource| {
        resource.kind == StyleResourceKind::Image
            && resource.role == StyleResourceRole::Other
            && resource.path.as_ref() == "images/pointer.png"
    }));
}

#[test]
fn multi_source_compilation_preserves_origin_files_and_local_spans() {
    let registry = PartRegistry::builtin();
    let sources = [
        nanatype_style::StyleSourceFile {
            file: Arc::from("base/skin.ntcss"),
            css: Arc::from(
                r#"
                @font-face {
                  font-family: "Skin";
                  src: url("base/font.ttf");
                }
                :root { --base-asset: url("base/background.png"); }
                nana-dialogue[part="box"] {
                  -nt-frame: nine-slice("base/frame.png", 8px);
                }
                "#,
            ),
        },
        nanatype_style::StyleSourceFile {
            file: Arc::from("child/skin.ntcss"),
            css: Arc::from(r#"nana-dialogue[part="body"] { color: #ffffff; }"#),
        },
    ];
    let style = CompiledSkinStyle::compile_sources(
        &sources,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let resource = style
        .resource_refs()
        .iter()
        .find(|resource| resource.path.as_ref() == "base/frame.png")
        .unwrap();
    assert_eq!(resource.file.as_ref(), "base/skin.ntcss");
    assert!(resource.span.end <= sources[0].css.len());
    for path in ["base/font.ttf", "base/background.png"] {
        let resource = style
            .resource_refs()
            .iter()
            .find(|resource| resource.path.as_ref() == path)
            .unwrap_or_else(|| panic!("missing resource {path}"));
        assert_eq!(resource.file.as_ref(), "base/skin.ntcss");
        assert!(resource.span.end <= sources[0].css.len());
    }

    let broken = [
        sources[0].clone(),
        nanatype_style::StyleSourceFile {
            file: Arc::from("child/skin.ntcss"),
            css: Arc::from(r#"nana-dialogue[part="missing"] { color: #fff; }"#),
        },
    ];
    let errors = CompiledSkinStyle::compile_sources(
        &broken,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.file.as_ref() == "child/skin.ntcss")
    );
}

#[test]
fn shader_budget_plan_counts_program_slots_and_fails_closed() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "shaders.ntcss",
        r#"
        nana-dialogue[part="box"] {
          -nt-shader: effect("first") fill;
          -nt-shader: effect("second") overlay;
        }
        nana-dialogue[part="decor"] {
          -nt-shader: effect("same") artwork;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let first = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(1.0, i.accent.g, 0.0, 1.0); }",
        )
        .unwrap(),
    );
    let second = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(0.0, i.accent.g, 1.0, 1.0); }",
        )
        .unwrap(),
    );
    let same = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(i.accent.rgb, 1.0); }",
        )
        .unwrap(),
    );
    let resolve = |usage: nanatype_style::ShaderProgramUse<'_>| match usage.source {
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "first" => Some(first.clone()),
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "second" => {
            Some(second.clone())
        }
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "same" => Some(same.clone()),
        _ => None,
    };
    let plan = nanatype_style::plan_shader_budget(
        &style,
        nanatype_style::ShaderBudget::default(),
        resolve,
    )
    .unwrap();
    assert_eq!(plan.programs().len(), 3);
    assert_eq!(
        plan.textures().len(),
        6,
        "every resident program owns both ABI texture slots"
    );
    assert_eq!(
        plan.texture_bytes(),
        24,
        "two 1×1 RGBA8 placeholders are allocated per program"
    );
    assert_eq!(plan.static_declaration_count(), 3);
    assert_eq!(plan.static_shader_declaration_count(), 3);
    assert_eq!(plan.static_material_declaration_count(), 0);
    assert_eq!(plan.static_part_count(), 2);
    assert_eq!(plan.static_shader_layer_count(), 3);
    assert_eq!(
        plan.static_layers(&part_id(&registry, "nana-dialogue", "box")),
        2
    );
    assert_eq!(plan.runtime_part_instances(), None);
    assert_eq!(plan.runtime_passes(), None);

    let errors = nanatype_style::plan_shader_budget(
        &style,
        nanatype_style::ShaderBudget {
            max_layers_per_part: 1,
            max_resident_programs: 2,
            ..Default::default()
        },
        resolve,
    )
    .unwrap_err();
    assert!(errors.iter().any(|error| matches!(
        error,
        nanatype_style::ShaderBudgetError::TooManyPrograms { .. }
    )));
    assert!(!errors.iter().any(|error| matches!(
        error,
        nanatype_style::ShaderBudgetError::TooManyLayers { .. }
    )));
}

#[test]
fn shader_budget_counts_shader_and_material_bindings_inside_decor() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "decor-shaders.ntcss",
        r#"
        nana-dialogue[part="decor"] {
          -nt-decor: decor(
            shader(effect("ornament")),
            material(paper),
            border-material(ink)
          );
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let program = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(i.accent.g, 0.0, 1.0, 1.0); }",
        )
        .unwrap(),
    );
    let plan =
        nanatype_style::plan_shader_budget(&style, nanatype_style::ShaderBudget::default(), |_| {
            Some(program.clone())
        })
        .unwrap();
    assert_eq!(plan.static_declaration_count(), 3);
    assert_eq!(plan.static_shader_declaration_count(), 1);
    assert_eq!(plan.static_material_declaration_count(), 2);
    assert_eq!(
        plan.static_part_count(),
        1,
        "nested decor bindings belong to the decor part"
    );

    let contract = registry
        .contract_id_by_tag("nana-dialogue")
        .expect("dialogue contract");
    let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
    root.push_child(PartNode::new(PartId::new(contract.clone(), "decor")));
    let tree = PartTree::new(root);
    let runtime = plan
        .evaluate_runtime_budget(
            &style,
            &tree,
            &StyleResolveEnv::default(),
            nanatype_style::ShaderBudget::default(),
        )
        .unwrap();
    assert_eq!(runtime.runtime_part_instances(), Some(1));
    assert_eq!(runtime.runtime_shader_layers(), Some(1));
    assert_eq!(runtime.runtime_material_layers(), Some(2));
    assert_eq!(runtime.runtime_passes(), Some(3));
    assert_eq!(runtime.runtime_max_layers_per_instance(), Some(1));
    assert_eq!(
        runtime
            .runtime_passes_by_program()
            .expect("runtime pass map")
            .values()
            .sum::<usize>(),
        3
    );
}

#[test]
fn runtime_shader_budget_counts_repeated_part_instances_layers_and_passes() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "history-shaders.ntcss",
        r#"
        nana-history[part="bubble"] {
          -nt-shader: effect("bubble") fill;
          -nt-material: material("paper");
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let effect = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(1.0, i.accent.g, 0.0, 1.0); }",
        )
        .unwrap(),
    );
    let material = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(0.0, i.accent.g, 1.0, 1.0); }",
        )
        .unwrap(),
    );
    let resolve = |usage: nanatype_style::ShaderProgramUse<'_>| match usage.source {
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "bubble" => {
            Some(effect.clone())
        }
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "paper" => {
            Some(material.clone())
        }
        _ => None,
    };
    let static_plan = nanatype_style::plan_shader_budget(
        &style,
        nanatype_style::ShaderBudget::default(),
        resolve,
    )
    .unwrap();
    assert_eq!(static_plan.static_shader_declaration_count(), 1);
    assert_eq!(static_plan.static_material_declaration_count(), 1);
    assert_eq!(static_plan.static_part_count(), 1);
    assert_eq!(static_plan.runtime_part_instances(), None);

    let tree = history_tree(&registry, 200);
    let bubble = part_id(&registry, "nana-history", "bubble");
    let env = StyleResolveEnv::default();

    let errors = static_plan
        .clone()
        .evaluate_runtime_budget(
            &style,
            &tree,
            &env,
            nanatype_style::ShaderBudget {
                max_layers_per_part: 0,
                max_passes: 399,
                max_part_instances: 199,
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(errors.iter().any(|error| matches!(
        error,
        nanatype_style::ShaderBudgetError::TooManyInstances {
            count: 200,
            limit: 199
        }
    )));
    assert!(errors.iter().any(|error| matches!(
        error,
        nanatype_style::ShaderBudgetError::TooManyPasses {
            count: 400,
            limit: 399
        }
    )));
    assert!(errors.iter().any(|error| matches!(
        error,
        nanatype_style::ShaderBudgetError::TooManyLayers {
            part,
            count: 1,
            limit: 0,
            ..
        } if part == &bubble
    )));

    let plan = static_plan
        .evaluate_runtime_budget(
            &style,
            &tree,
            &env,
            nanatype_style::ShaderBudget {
                max_layers_per_part: 1,
                max_passes: 400,
                max_part_instances: 200,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(plan.runtime_part_instances(), Some(200));
    assert_eq!(plan.runtime_shader_layers(), Some(200));
    assert_eq!(plan.runtime_material_layers(), Some(200));
    assert_eq!(plan.runtime_passes(), Some(400));
    assert_eq!(plan.runtime_max_layers_per_instance(), Some(1));
    assert_eq!(
        plan.runtime_instances_by_part()
            .and_then(|instances| instances.get(&bubble)),
        Some(&200)
    );
    assert_eq!(
        plan.runtime_passes_by_program()
            .and_then(|passes| passes.get(&effect.id())),
        Some(&200)
    );
    assert_eq!(
        plan.runtime_passes_by_program()
            .and_then(|passes| passes.get(&material.id())),
        Some(&200)
    );
}

#[test]
fn runtime_shader_budget_uses_winning_media_rule_not_static_union() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "responsive-shaders.ntcss",
        r#"
        @media (max-width: 500px) {
          nana-history[part="bubble"] {
            -nt-shader: effect("narrow") fill;
          }
        }
        @media (min-width: 800px) {
          nana-history[part="bubble"] {
            -nt-shader: effect("wide") overlay;
          }
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let narrow = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(1.0, i.accent.g, 0.0, 1.0); }",
        )
        .unwrap(),
    );
    let wide = Arc::new(
        nanatype_wgsl::validate_shader(
            "fn effect(i: EffectInput) -> vec4<f32> { return vec4<f32>(0.0, i.accent.g, 1.0, 1.0); }",
        )
        .unwrap(),
    );
    let resolve = |usage: nanatype_style::ShaderProgramUse<'_>| match usage.source {
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "narrow" => {
            Some(narrow.clone())
        }
        nanatype_style::StyleSource::Named(name) if name.as_ref() == "wide" => Some(wide.clone()),
        _ => None,
    };
    let plan = nanatype_style::plan_shader_budget(
        &style,
        nanatype_style::ShaderBudget::default(),
        resolve,
    )
    .unwrap();
    let bubble = part_id(&registry, "nana-history", "bubble");
    assert_eq!(plan.static_shader_declaration_count(), 2);
    assert_eq!(plan.static_shader_layer_count(), 2);
    assert_eq!(plan.static_layers(&bubble), 2);

    let tree = history_tree(&registry, 3);
    let budget = nanatype_style::ShaderBudget {
        max_layers_per_part: 1,
        max_passes: 3,
        max_part_instances: 3,
        ..Default::default()
    };
    let desktop = plan
        .clone()
        .evaluate_runtime_budget(
            &style,
            &tree,
            &StyleResolveEnv {
                media: MediaEnv::desktop(900.0, 700.0, false),
                ..Default::default()
            },
            budget,
        )
        .unwrap();
    assert_eq!(desktop.runtime_shader_layers(), Some(3));
    assert_eq!(desktop.runtime_passes(), Some(3));
    assert_eq!(
        desktop
            .runtime_passes_by_program()
            .and_then(|passes| passes.get(&wide.id())),
        Some(&3)
    );
    assert_eq!(
        desktop
            .runtime_passes_by_program()
            .and_then(|passes| passes.get(&narrow.id())),
        None
    );

    let mobile = plan
        .evaluate_runtime_budget(
            &style,
            &tree,
            &StyleResolveEnv {
                media: MediaEnv::desktop(400.0, 700.0, false),
                ..Default::default()
            },
            budget,
        )
        .unwrap();
    assert_eq!(mobile.runtime_shader_layers(), Some(3));
    assert_eq!(mobile.runtime_passes(), Some(3));
    assert_eq!(
        mobile
            .runtime_passes_by_program()
            .and_then(|passes| passes.get(&narrow.id())),
        Some(&3)
    );
    assert_eq!(
        mobile
            .runtime_passes_by_program()
            .and_then(|passes| passes.get(&wide.id())),
        None
    );
}

#[test]
fn template_identities_resolve_independently_with_shared_vocabulary_fallback() {
    let mut registry = PartRegistry::builtin();
    let first = register_template(&mut registry, "pkg.example/widgets/counter");
    let second = register_template(&mut registry, "pkg.example/widgets/history");
    assert_eq!(first.tag.as_ref(), "template");
    assert_eq!(second.tag.as_ref(), "template");
    assert_ne!(first.identity, second.identity);

    let style = CompiledSkinStyle::compile(
        "templates.css",
        r#"
        template[data-template="pkg.example/widgets/counter"][part="title"] {
          width: 10px;
        }
        template[data-template="pkg.example/widgets/history"][part="title"] {
          width: 20px;
        }
        template[part="title"] {
          opacity: 0.5;
        }
        template[part="title"],
        template[data-template="pkg.example/widgets/counter"][part="title"] {
          -nt-material: paper;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();

    let first_tree = template_tree(&registry, &first);
    let first_title = style
        .resolve_path(&first_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        first_title.layout.width,
        Some(LengthSpec::Px(10.0)),
        "groups={} candidates={} {first_title:#?}",
        style.application_count(),
        style.candidate_count()
    );
    assert!(first_title.style_ops.contains(&StyleOp::Opacity(Some(0.5))));
    assert_eq!(
        first_title
            .nana_ops
            .iter()
            .filter(|op| matches!(op, NanaStyleOp::Material(_)))
            .count(),
        1
    );

    let second_tree = template_tree(&registry, &second);
    let second_title = style
        .resolve_path(&second_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(second_title.layout.width, Some(LengthSpec::Px(20.0)));
    assert!(
        second_title
            .style_ops
            .contains(&StyleOp::Opacity(Some(0.5)))
    );
    assert_eq!(
        second_title
            .nana_ops
            .iter()
            .filter(|op| matches!(op, NanaStyleOp::Material(_)))
            .count(),
        1
    );
}

#[test]
fn shared_template_vocabulary_requires_compatible_local_part_surface() {
    let mut registry = PartRegistry::builtin();
    let bad = ContractId::template("pkg.example/incompatible", 1).unwrap();
    let incompatible_parts = [
        PartContract::new(bad.part("root"), PartRole::Root, PartAvailability::REQUIRED).as_root(),
        PartContract::new(
            bad.part("title"),
            PartRole::Decoration,
            PartAvailability::CONDITIONAL,
        )
        .with_any_parent(),
    ];
    assert!(matches!(
        registry.register_contract(bad.clone(), incompatible_parts.clone()),
        Err(ContractError::IncompatibleSharedPart { .. })
    ));

    // Registering the shared vocabulary after an incompatible template also
    // rejects the registry state.
    let mut registry = PartRegistry::empty();
    registry
        .register_contract(bad.clone(), incompatible_parts)
        .unwrap();
    let shared = ContractId::new(TEMPLATE_TAG, SHARED_TEMPLATE_IDENTITY, 1);
    let shared_parts = [
        PartContract::new(
            shared.part("root"),
            PartRole::Root,
            PartAvailability::REQUIRED,
        )
        .as_root(),
        PartContract::new(
            shared.part("title"),
            PartRole::Text,
            PartAvailability::CONDITIONAL,
        )
        .with_any_parent(),
    ];
    assert!(matches!(
        registry.register_contract(shared, shared_parts),
        Err(ContractError::IncompatibleSharedPart { .. })
    ));
}

#[test]
fn selector_lists_apply_once_at_highest_specificity_and_preserve_nt_order() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "selector-list.css",
        r#"
        @keyframes pulse {
          from { opacity: 0; }
          to { opacity: 1; }
        }
        nana-card[part="surface"],
        nana-card[data-variant="accent"][part="surface"] {
          -nt-decor: url("one.png");
          animation: pulse 1s;
          -nt-motion: bob;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(style.application_count(), 1);
    assert_eq!(style.candidate_count(), 2);

    let resolved = style
        .resolve_path(&card_tree(&registry, "accent"), &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        resolved
            .nana_ops
            .iter()
            .filter(|op| matches!(op, NanaStyleOp::Decor(_)))
            .count(),
        1
    );
    assert!(matches!(
        resolved.nana_ops.as_slice(),
        [
            NanaStyleOp::Decor(_),
            NanaStyleOp::Motion(standard),
            NanaStyleOp::Motion(preset)
        ] if !standard.animations.is_empty()
            && standard.preset.is_none()
            && preset.preset.as_deref() == Some("bob")
            && preset.animations.is_empty()
    ));

    let reverse = CompiledSkinStyle::compile(
        "reverse.css",
        r#"
        @keyframes pulse {
          from { opacity: 0; }
          to { opacity: 1; }
        }
        nana-card[part="surface"] {
          -nt-motion: bob;
          animation: pulse 1s;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap()
    .resolve_path(&card_tree(&registry, "default"), &[0], &Default::default())
    .unwrap()
    .unwrap();
    assert!(matches!(
        reverse.nana_ops.as_slice(),
        [NanaStyleOp::Motion(preset), NanaStyleOp::Motion(standard)]
            if preset.preset.as_deref() == Some("bob")
                && !standard.animations.is_empty()
    ));

    let interleaved = compile(
        r#"
        @keyframes pulse {
          from { opacity: 0; }
          to { opacity: 1; }
        }
        nana-card[part="surface"] {
          animation: pulse 1s;
          -nt-motion: bob;
          transition-duration: 200ms;
        }
        "#,
    )
    .unwrap()
    .resolve_path(&card_tree(&registry, "default"), &[0], &Default::default())
    .unwrap()
    .unwrap();
    assert!(matches!(
        interleaved.nana_ops.as_slice(),
        [
            NanaStyleOp::Motion(animation),
            NanaStyleOp::Motion(preset),
            NanaStyleOp::Motion(transition)
        ] if !animation.animations.is_empty()
            && preset.preset.as_deref() == Some("bob")
            && !transition.transitions.is_empty()
    ));

    let specificity = compile(
        r#"
        nana-card[part="surface"],
        nana-card[data-variant="accent"][part="surface"] {
          width: 30px;
        }
        nana-card[part="surface"] {
          width: 20px;
        }
        "#,
    )
    .unwrap();
    let accent = specificity
        .resolve_path(&card_tree(&registry, "accent"), &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(accent.layout.width, Some(LengthSpec::Px(30.0)));
}

#[test]
fn standard_properties_flow_through_nanaui_and_safety_guards_apply() {
    let registry = PartRegistry::builtin();
    CompiledSkinStyle::compile(
        "standard.css",
        r#"
        nana-dialogue[part="box"] {
          font-size: 18px;
          grid-template-columns: 1fr 1fr;
          transform: translateX(1px);
          background-color: #123456;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect("standard NanaUI properties do not use NanaType family gating");

    for css in [
        r#"nana-dialogue[part="box"] { display: none; }"#,
        r#"nana-dialogue[part="box"] { visibility: hidden; }"#,
        r#"nana-dialogue[part="box"] { opacity: 0; }"#,
        r#"nana-dialogue[part="box"] { opacity: 0%; }"#,
        r#"nana-history[part="search-field"] { pointer-events: none; }"#,
        r#"nana-history[part="bubble"] { cursor: pointer; }"#,
        r#"nana-dialogue[part="box"] { outline: none; }"#,
        r#"nana-dialogue[part="box"] { outline-width: 0; }"#,
        r#"nana-dialogue[part="box"] { outline-color: transparent; }"#,
        r#"nana-dialogue[part="box"] { outline: 0px solid red; }"#,
        r#"nana-dialogue[part="box"] { outline: calc(0px + 0px) solid red; }"#,
        r#"nana-dialogue[part="box"] { outline: 2px solid #00000000; }"#,
        r#"nana-dialogue[part="box"] { outline: 2px solid rgba(0, 0, 0, 0); }"#,
        r#"nana-dialogue[part="body"] { color: #00000000; }"#,
        r#"nana-dialogue[part="body"] { color: rgba(0, 0, 0, 0); }"#,
        r#":root { --hide: none; } nana-dialogue[part="box"] { display: var(--hide); }"#,
        r#":root { --clear: #00000000; } nana-dialogue[part="body"] { color: var(--clear); }"#,
        r#":root { --zero: calc(0px + 0px); } nana-dialogue[part="box"] { outline: var(--zero) solid red; }"#,
    ] {
        let errors = CompiledSkinStyle::compile(
            "unsafe.css",
            css,
            &registry,
            &PropertyParserRegistry::builtin(),
            Default::default(),
        )
        .unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.code == StyleDiagnosticCode::SemanticSafety),
            "{css}: {errors:#?}"
        );
    }

    CompiledSkinStyle::compile(
        "hideable.css",
        r#"nana-dialogue[part="decor"] { opacity: 0; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect("decorative hideable parts may be hidden");

    CompiledSkinStyle::compile(
        "safe_style.css",
        r#"
        nana-dialogue[part="box"] {
          opacity: 50%;
          outline: 2px solid rgba(0, 0, 0, 1);
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect("visible opacity and focus indicator remain valid");

    CompiledSkinStyle::compile(
        "content.css",
        r#"nana-dialogue[part="body"] { content: "replacement"; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect_err("NanaUI must reject generated semantic content");

    let capability = CompiledSkinStyle::compile(
        "capability.css",
        r#"nana-dialogue[part="content"] { -nt-frame: url("frame.png"); }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap_err();
    assert!(
        capability
            .iter()
            .any(|error| error.code == StyleDiagnosticCode::CapabilityDenied)
    );

    let unknown = CompiledSkinStyle::compile(
        "unknown.css",
        r#"nana-card[part="surface"] { definitely-not-css: 1; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap_err();
    assert!(unknown.iter().any(|error| matches!(
        error.code,
        StyleDiagnosticCode::Css(nana_ui_css::DiagCode::UnknownProperty)
    )));
}

#[test]
fn outline_cascades_validate_complete_resolved_focus_state() {
    let registry = PartRegistry::builtin();
    let split = CompiledSkinStyle::compile(
        "outline-split.css",
        r#"
        nana-dialogue[part="box"] {
          outline: 2px solid red;
        }
        nana-dialogue[part="box"]:hover {
          outline-color: blue;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect("outline color-only state rules are valid when combined with a base outline");

    let tree = dialogue_minimal_tree(&registry);
    let base = split
        .resolve_path(&tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(base.layout.paint.outline.is_active());

    let mut hovered_tree = dialogue_minimal_tree(&registry);
    hovered_tree.root.children[0]
        .states
        .insert("hover".into(), "true".into());
    let hovered = split
        .resolve_path(&hovered_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(hovered.layout.paint.outline.is_active());
    let outline_rgb = hovered
        .layout
        .paint_colors
        .outline
        .expect("hover outline color")
        .to_srgb();
    assert!(
        outline_rgb[2] > outline_rgb[0],
        "hover rule must leave blue"
    );

    let incomplete = CompiledSkinStyle::compile(
        "outline-incomplete.css",
        r#"
        nana-dialogue[part="box"] {
          outline-style: solid;
        }
        nana-dialogue[part="box"] {
          outline-color: blue;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .expect("each isolated group is not required to contain a complete outline");
    let error = incomplete
        .resolve_path(&tree, &[0], &Default::default())
        .expect_err("combined zero-width outline must fail final safety validation");
    assert_eq!(error.code, StyleDiagnosticCode::SemanticSafety);
    assert!(error.message.contains("no visible outline"));
}

#[test]
fn selector_surface_rejects_private_classes_ids_attributes_and_pseudos() {
    let cases = [
        (
            "nana-card.active[part=\"surface\"] { width: 1px; }",
            "class",
        ),
        ("nana-card#private[part=\"surface\"] { width: 1px; }", "ID"),
        ("*[part=\"surface\"] { width: 1px; }", "universal"),
        ("[part=\"surface\"] { width: 1px; }", "contract tag"),
        (
            "nana-card[role=\"button\"] { width: 1px; }",
            "not part of the public",
        ),
        (
            "nana-dialogue[data-private=\"yes\"][part=\"box\"] { width: 1px; }",
            "not declared",
        ),
        (
            "nana-card[part=\"surface\"]::before { width: 1px; }",
            "pseudo-elements",
        ),
        (
            "nana-card[part=\"surface\"]:first-child { width: 1px; }",
            "pseudo-classes",
        ),
        (
            "nana-card[part=\"surface\"]:disabled { width: 1px; }",
            "not backed by a declared state",
        ),
    ];
    for (css, expected) in cases {
        let errors = compile(css).unwrap_err();
        assert!(
            errors.iter().any(|error| error.message.contains(expected)),
            "{css}: expected {expected:?}, got {errors:#?}"
        );
    }

    compile(
        r#"
        nana-card[part="surface"]:hover { width: 1px; }
        nana-dialogue[data-source="display"][part="box"] { width: 1px; }
        nana-history[data-event="gift"][part="bubble"] { width: 1px; }
        template[part="title"] { width: 1px; }
        "#,
    )
    .expect("declared states, part, and shared template vocabulary are public");
}

#[test]
fn normative_contract_validation_enforces_required_children_and_repeatability() {
    let registry = PartRegistry::builtin();
    assert!(
        registry
            .validate_tree(&dialogue_minimal_tree(&registry))
            .is_ok()
    );
    assert!(registry.validate_tree(&history_tree(&registry, 2)).is_ok());

    let missing_dialogue_body = PartTree::new({
        let mut root = PartNode::new(part_id(&registry, "nana-dialogue", "root"));
        let mut box_node = PartNode::new(part_id(&registry, "nana-dialogue", "box"));
        box_node.push_child(PartNode::new(part_id(
            &registry,
            "nana-dialogue",
            "content",
        )));
        root.push_child(box_node);
        root
    });
    let errors = registry
        .validate_tree(&missing_dialogue_body)
        .expect_err("body is required under every content part");
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("required child part `body`"))
    );

    let missing_second_bubble = PartTree::new({
        let mut root = PartNode::new(part_id(&registry, "nana-history", "root"));
        let mut panel = PartNode::new(part_id(&registry, "nana-history", "panel"));
        let mut list = PartNode::new(part_id(&registry, "nana-history", "list"));
        let mut first_row = PartNode::new(part_id(&registry, "nana-history", "row"));
        first_row.push_child(PartNode::new(part_id(&registry, "nana-history", "bubble")));
        list.push_child(first_row);
        list.push_child(PartNode::new(part_id(&registry, "nana-history", "row")));
        panel.push_child(list);
        root.push_child(panel);
        root
    });
    let errors = registry
        .validate_tree(&missing_second_bubble)
        .expect_err("every row instance requires a bubble");
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("required child part `bubble`"))
    );

    let duplicate_single_part = PartTree::new({
        let mut root = PartNode::new(part_id(&registry, "nana-history", "root"));
        let mut panel = PartNode::new(part_id(&registry, "nana-history", "panel"));
        panel.push_child(PartNode::new(part_id(&registry, "nana-history", "title")));
        panel.push_child(PartNode::new(part_id(&registry, "nana-history", "title")));
        root.push_child(panel);
        root
    });
    let errors = registry
        .validate_tree(&duplicate_single_part)
        .expect_err("row/list required parts are also missing and title is non-repeatable");
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("non-repeatable child part `title`"))
    );
}

#[test]
fn repeatable_history_rows_resolve_by_stable_paths() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "rows.css",
        r#"
        nana-history[part="row"] { width: 10px; }
        nana-history[data-source="chat"][part="row"] { width: 20px; }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let mut tree = history_tree(&registry, 2);
    tree.root.children[0].children[0].children[0]
        .states
        .insert("source".into(), "chat".into());

    let first = style
        .resolve_path(&tree, &[0, 0, 0], &Default::default())
        .unwrap()
        .unwrap();
    let second = style
        .resolve_path(&tree, &[0, 0, 1], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(first.layout.width, Some(LengthSpec::Px(20.0)));
    assert_eq!(second.layout.width, Some(LengthSpec::Px(10.0)));
}

#[test]
fn root_variables_and_nanaui_at_rules_remain_supported() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "rules.css",
        r#"
        :root {
          --box-width: 160px;
          --box-height: 90px;
          --motif-name: blossom;
        }
        @keyframes pulse {
          from { opacity: 0; }
          to { opacity: 1; }
        }
        @supports (display: grid) {
          nana-dialogue[part="box"] { width: var(--box-width); }
        }
        @media (min-width: 800px) {
          nana-dialogue[part="box"] { height: var(--box-height); }
        }
        @container (min-width: 400px) {
          nana-dialogue[part="box"] { -nt-motif: var(--motif-name); }
        }
        @container (min-height: 600px) {
          nana-dialogue[part="box"] { -nt-motif: leaf; }
        }
        nana-dialogue[part="box"] {
          animation: pulse 1s;
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    assert!(style.keyframes().contains_key("pulse"));
    let pulse = style
        .compiled_keyframes()
        .get("pulse")
        .expect("keyframes are lowered once with the declarations");
    assert_eq!(pulse.len(), 1);
    assert_eq!(pulse[0].property, nana_ui_core::AnimatableProperty::Opacity);
    assert_eq!(pulse[0].stops.len(), 2);
    assert_eq!(
        pulse[0].stops[0].value,
        nana_ui_core::MotionValue::Scalar(0.0)
    );
    assert_eq!(
        pulse[0].stops[1].value,
        nana_ui_core::MotionValue::Scalar(1.0)
    );

    let tree = dialogue_minimal_tree(&registry);
    let env = StyleResolveEnv {
        media: MediaEnv::desktop(900.0, 700.0, false),
        container: Some(ContainerContext {
            name: None,
            container_type: nana_ui_core::ContainerType::Size,
            width: 500.0,
            height: 700.0,
        }),
        ..Default::default()
    };
    let resolved = style.resolve_path(&tree, &[0], &env).unwrap().unwrap();
    assert_eq!(resolved.layout.width, Some(LengthSpec::Px(160.0)));
    assert_eq!(resolved.layout.height, Some(LengthSpec::Px(90.0)));
    assert!(
        resolved
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Motif(motif) if motif.kind == MotifKind::Leaf))
    );
    assert!(
        resolved
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Motion(motion) if !motion.animations.is_empty()))
    );

    let non_root =
        compile("nana-dialogue[part=\"box\"] { --local: red; width: 10px; }").unwrap_err();
    assert!(
        non_root
            .iter()
            .any(|error| error.code == StyleDiagnosticCode::UnsupportedVariableScope)
    );
}

#[test]
fn named_container_queries_select_the_nearest_matching_ancestor_and_axis() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "containers.css",
        r#"
        @container shell (min-width: 300px) {
          nana-card[part="surface"] { width: 300px; }
        }
        @container shell (min-height: 100px) {
          nana-card[part="surface"] { height: 90px; }
        }
        @container local (min-width: 300px) {
          nana-card[part="surface"] { height: 70px; }
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let env = StyleResolveEnv {
        media: MediaEnv::desktop(900.0, 700.0, false),
        container: Some(ContainerContext {
            name: Some(Arc::from("local")),
            container_type: nana_ui_core::ContainerType::InlineSize,
            width: 200.0,
            height: 200.0,
        }),
        container_ancestors: vec![ContainerContext {
            name: Some(Arc::from("shell")),
            container_type: nana_ui_core::ContainerType::InlineSize,
            width: 320.0,
            height: 200.0,
        }],
    };
    let resolved = style
        .resolve_path(&card_tree(&registry, "default"), &[0], &env)
        .unwrap()
        .unwrap();
    assert_eq!(resolved.layout.width, Some(LengthSpec::Px(300.0)));
    assert_eq!(
        resolved.layout.height, None,
        "inline-size containers must not answer block-axis or height queries"
    );
}

#[test]
fn resource_refs_retain_package_metadata() {
    let style = compile(
        r#"
        nana-dialogue[part="box"] {
          background-image: url("bg.png");
          -nt-frame: url("frame.png") 4px;
          -nt-decor: url("decor.png") 0.5;
        }
        "#,
    )
    .unwrap();
    let resources = style.resource_refs();
    assert_eq!(resources.len(), 3, "{resources:#?}");
    assert!(resources.iter().any(|resource| {
        resource.kind == StyleResourceKind::Image
            && resource.role == StyleResourceRole::BackgroundImage
            && resource.path.as_ref() == "bg.png"
            && resource.property.as_ref() == "background-image"
    }));
    assert!(resources.iter().any(|resource| {
        resource.role == StyleResourceRole::Frame
            && resource.dependency_key() == (StyleResourceKind::Image, "frame.png")
    }));
    assert!(
        resources
            .iter()
            .any(|resource| resource.role == StyleResourceRole::Decor)
    );
}

struct HostParser;

impl NanaPropertyParser for HostParser {
    fn parse(
        &self,
        _context: &PropertyParseContext<'_>,
        values: &[ComponentValue],
    ) -> Result<ParsedNanaProperty, PropertyParseError> {
        if values
            .iter()
            .any(|value| value.as_ident() == Some("host-value"))
        {
            Ok(ParsedNanaProperty {
                op: NanaStyleOp::Contour(nanatype_style::ContourStyle {
                    kind: ContourKind::Cloud,
                }),
                resources: Vec::new(),
            })
        } else {
            Err(PropertyParseError::new(
                values
                    .first()
                    .map_or(Default::default(), ComponentValue::span),
                "expected `host-value`",
            ))
        }
    }
}

#[test]
fn host_registry_extends_nt_properties_on_capable_parts() {
    let mut parsers = PropertyParserRegistry::empty();
    parsers.register("-nt-host", HostParser).unwrap();
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "host.css",
        r#"nana-dialogue[part="box"] { -nt-host: host-value; }"#,
        &registry,
        &parsers,
        Default::default(),
    )
    .unwrap();
    let resolved = style
        .resolve_path(&dialogue_minimal_tree(&registry), &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(matches!(
        resolved.nana_ops.as_slice(),
        [NanaStyleOp::Contour(contour)] if contour.kind == ContourKind::Cloud
    ));
}

#[test]
fn compiled_style_rebinds_late_registered_template_contracts_without_reparsing_css() {
    let builtin = PartRegistry::builtin();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let mut parsers = PropertyParserRegistry::builtin();
    parsers
        .register(
            "-nt-probe",
            move |_context: &PropertyParseContext<'_>, _values: &[ComponentValue]| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(ParsedNanaProperty {
                    op: NanaStyleOp::Motion(nanatype_style::MotionStyle {
                        preset: Some(Arc::from("probe")),
                        ..nanatype_style::MotionStyle::default()
                    }),
                    resources: Vec::new(),
                })
            },
        )
        .unwrap();

    let css = String::from(
        r#"
        :root { --late-width: 64px; }
        template[data-template="pkg.example/late"][part="title"] {
          width: var(--late-width);
          -nt-probe: on;
          background-image: url("images/late.png");
        }
        template[part="title"] { opacity: 0.5; }
        "#,
    );
    let style = CompiledSkinStyle::compile(
        "late-template.ntcss",
        &css,
        &builtin,
        &parsers,
        Default::default(),
    )
    .unwrap();
    drop(css);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "declarations compile exactly once"
    );
    assert_eq!(
        style.application_count(),
        1,
        "only the shared template rule binds at initial compile"
    );
    assert_eq!(
        style.pending_template_contracts().collect::<Vec<_>>(),
        vec!["pkg.example/late"]
    );
    assert!(
        style
            .resource_refs()
            .iter()
            .any(|resource| resource.path.as_ref() == "images/late.png"),
        "pending template rules still enter the resource closure"
    );

    let mut registry = builtin;
    let late = register_template_with_parts(
        &mut registry,
        "pkg.example/late",
        &[("title", PartRole::Text, PartAvailability::CONDITIONAL)],
    );
    let rebound = style
        .with_registry(&registry)
        .expect("late-registered template contract binds");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "rebinding must not re-run declaration lowering"
    );
    assert_eq!(rebound.application_count(), 2);
    assert_eq!(rebound.pending_template_contracts().count(), 0);
    assert!(
        rebound
            .resource_refs()
            .iter()
            .any(|resource| resource.path.as_ref() == "images/late.png")
    );
    assert_eq!(
        style.pending_template_contracts().collect::<Vec<_>>(),
        vec!["pkg.example/late"],
        "with_registry leaves the original binding untouched"
    );

    let tree = template_tree(&registry, &late);
    let title = rebound
        .resolve_path(&tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(title.layout.width, Some(LengthSpec::Px(64.0)));
    assert!(title.style_ops.contains(&StyleOp::Opacity(Some(0.5))));
    assert!(
        title.nana_ops.iter().any(|op| matches!(
            op,
            NanaStyleOp::Motion(motion) if motion.preset.as_deref() == Some("probe")
        )),
        "compiled operation survives rebinding: {title:#?}"
    );

    let mut in_place = style;
    in_place.rebind_registry(&registry).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(in_place.pending_template_contracts().count(), 0);
    let title = in_place
        .resolve_path(&tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(title.layout.width, Some(LengthSpec::Px(64.0)));
}

#[test]
fn rebound_template_rules_stay_isolated_and_shared_rules_never_match_local_parts() {
    let builtin = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "templates.ntcss",
        r#"
        template[part="title"] { opacity: 0.5; }
        template[data-template="pkg.example/late"][part="caption"] { width: 90px; }
        "#,
        &builtin,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(
        style.pending_template_contracts().collect::<Vec<_>>(),
        vec!["pkg.example/late"]
    );

    let mut registry = builtin;
    let late = register_template_with_parts(
        &mut registry,
        "pkg.example/late",
        &[
            ("title", PartRole::Text, PartAvailability::CONDITIONAL),
            ("caption", PartRole::Text, PartAvailability::CONDITIONAL),
        ],
    );
    let other = register_template_with_parts(
        &mut registry,
        "pkg.example/other",
        &[
            ("title", PartRole::Text, PartAvailability::CONDITIONAL),
            ("caption", PartRole::Text, PartAvailability::CONDITIONAL),
        ],
    );
    let rebound = style.with_registry(&registry).unwrap();
    assert_eq!(rebound.application_count(), 2);

    let build = |contract: &ContractId| {
        let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
        root.push_child(PartNode::new(PartId::new(contract.clone(), "title")));
        root.push_child(PartNode::new(PartId::new(contract.clone(), "caption")));
        PartTree::new(root)
    };

    let late_tree = build(&late);
    let late_title = rebound
        .resolve_path(&late_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(late_title.style_ops.contains(&StyleOp::Opacity(Some(0.5))));
    let late_caption = rebound
        .resolve_path(&late_tree, &[1], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(late_caption.layout.width, Some(LengthSpec::Px(90.0)));
    assert!(
        !late_caption
            .style_ops
            .contains(&StyleOp::Opacity(Some(0.5))),
        "shared title rule must not bleed into a template-local part"
    );

    let other_tree = build(&other);
    let other_title = rebound
        .resolve_path(&other_tree, &[0], &Default::default())
        .unwrap()
        .unwrap();
    assert!(
        other_title.style_ops.contains(&StyleOp::Opacity(Some(0.5))),
        "shared vocabulary fallback applies to any compatible template"
    );
    assert_eq!(other_title.layout.width, None);
    let other_caption = rebound
        .resolve_path(&other_tree, &[1], &Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        other_caption.layout.width, None,
        "explicit data-template rules must not cross-match another template"
    );
    assert!(other_caption.style_ops.is_empty());

    let errors = CompiledSkinStyle::compile(
        "shared-local.ntcss",
        r#"template[part="caption"] { width: 1px; }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap_err();
    assert!(errors.iter().any(|error| {
        error.code == StyleDiagnosticCode::InvalidPart
            && error.message.contains("has no public part `caption`")
    }));
}

#[test]
fn presentation_overlay_policies_survive_registry_rebinding() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "rebind-policies.ntcss",
        r#"
        nana-dialogue[part="box"] {
          -nt-shader: effect("network") fill;
          -nt-decor: decor(
            layer(above),
            anchor(top-left),
            offset(2px 3px),
            size(12px 14px),
            opacity(1)
          );
        }
        "#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();

    let tree = dialogue_minimal_tree(&registry);
    let resolve = |style: &CompiledSkinStyle| {
        style
            .resolve_path(&tree, &[0], &Default::default())
            .unwrap()
            .unwrap()
    };

    let original = resolve(&style.with_registry(&registry).unwrap());
    assert!(
        original
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Shader(_)))
    );
    assert!(
        original
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::DecorSpec(_)))
    );

    let without_shader = resolve(
        &style
            .without_shader_overlays()
            .with_registry(&registry)
            .unwrap(),
    );
    assert!(
        without_shader
            .nana_ops
            .iter()
            .all(|op| !matches!(op, NanaStyleOp::Shader(_)))
    );
    assert!(
        without_shader
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::DecorSpec(_)))
    );

    let without_decor = resolve(
        &style
            .without_decor_overlays()
            .with_registry(&registry)
            .unwrap(),
    );
    assert!(
        without_decor
            .nana_ops
            .iter()
            .all(|op| !matches!(op, NanaStyleOp::DecorSpec(_)))
    );
    assert!(
        without_decor
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Shader(_)))
    );

    let transformed = resolve(
        &style
            .transform_decor_overlays(|spec| {
                let mut transformed = spec.clone();
                transformed.opacity = Some(0.25);
                transformed
            })
            .with_registry(&registry)
            .unwrap(),
    );
    let decor = transformed
        .nana_ops
        .iter()
        .find_map(|op| match op {
            NanaStyleOp::DecorSpec(spec) => Some(spec),
            _ => None,
        })
        .expect("transformed decor");
    assert_eq!(decor.opacity, Some(0.25));
}

#[test]
fn rebind_rejects_contracts_that_violate_capabilities_safety_or_part_surface() {
    let mut registry = PartRegistry::builtin();
    let _late = register_template_with_parts(
        &mut registry,
        "pkg.example/bad",
        &[
            ("title", PartRole::Text, PartAvailability::CONDITIONAL),
            ("caption", PartRole::Text, PartAvailability::CONDITIONAL),
        ],
    );

    let capability = CompiledSkinStyle::compile(
        "bad-capability.ntcss",
        r#"template[data-template="pkg.example/bad"][part="caption"] {
          -nt-shader: effect("holo") artwork;
        }"#,
        &PartRegistry::builtin(),
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let errors = capability.with_registry(&registry).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.code == StyleDiagnosticCode::CapabilityDenied),
        "{errors:#?}"
    );

    let mut safety = CompiledSkinStyle::compile(
        "bad-safety.ntcss",
        r#"template[data-template="pkg.example/bad"][part="title"] { height: 0px; }"#,
        &PartRegistry::builtin(),
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let errors = safety.rebind_registry(&registry).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.code == StyleDiagnosticCode::SemanticSafety),
        "{errors:#?}"
    );
    assert_eq!(
        safety.pending_template_contracts().collect::<Vec<_>>(),
        vec!["pkg.example/bad"],
        "failed rebind leaves the existing binding intact"
    );

    let missing = CompiledSkinStyle::compile(
        "bad-part.ntcss",
        r#"template[data-template="pkg.example/bad"][part="missing"] { width: 1px; }"#,
        &PartRegistry::builtin(),
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let errors = missing.with_registry(&registry).unwrap_err();
    assert!(errors.iter().any(|error| {
        error.code == StyleDiagnosticCode::InvalidPart
            && error.message.contains("has no public part `missing`")
    }));

    let sources = [
        StyleSourceFile {
            file: Arc::from("base/skin.ntcss"),
            css: Arc::from(r#"nana-card[part="surface"] { width: 1px; }"#),
        },
        StyleSourceFile {
            file: Arc::from("child/skin.ntcss"),
            css: Arc::from(
                r#"
                template[data-template="pkg.example/bad"][part="title"] { height: 0px; }
                "#,
            ),
        },
    ];
    let multi = CompiledSkinStyle::compile_sources(
        &sources,
        &PartRegistry::builtin(),
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let errors = multi.with_registry(&registry).unwrap_err();
    assert!(
        errors.iter().any(|error| {
            error.code == StyleDiagnosticCode::SemanticSafety
                && error.file.as_ref() == "child/skin.ntcss"
        }),
        "rebind diagnostics map to the original declaring file: {errors:#?}"
    );
}

#[test]
fn frame_property_rejects_options_pinned_nanaui_cannot_draw() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "frame-options.ntcss",
        r#"nana-card[part="surface"] {
          -nt-frame: nine-slice("frame.png", 4px, 6px, 8px, 10px)
            no-fill scale(1) no-repeat layout-inset;
        }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let frame = style
        .nana_declarations()
        .find_map(|(_, op)| match op {
            nanatype_style::NanaStyleOp::Frame(frame) => Some(frame),
            _ => None,
        })
        .expect("frame operation");
    assert!(!frame.fill);
    assert_eq!(frame.scale, 1.0);
    assert!(!frame.repeat);
    assert!(frame.layout_inset);
    assert_eq!(
        frame.slice,
        Some([
            LengthSpec::Px(4.0),
            LengthSpec::Px(6.0),
            LengthSpec::Px(8.0),
            LengthSpec::Px(10.0),
        ])
    );
    for option in ["repeat", "scale(2)"] {
        let css = format!(
            r#"nana-card[part="surface"] {{
              -nt-frame: nine-slice("frame.png", 4px) {option};
            }}"#
        );
        let errors = CompiledSkinStyle::compile(
            "unsupported-frame.ntcss",
            &css,
            &registry,
            &PropertyParserRegistry::builtin(),
            Default::default(),
        )
        .expect_err("unsupported frame option must not become a silent no-op");
        assert!(errors.iter().any(|error| {
            error.code == StyleDiagnosticCode::InvalidValue
                && error.message.contains("pinned NanaUI")
        }));
    }

    let cleared = CompiledSkinStyle::compile(
        "clear-ops.ntcss",
        r#"nana-card[part="surface"] {
          -nt-frame: none;
          -nt-material: none;
          -nt-shader: none;
        }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    assert!(cleared.resource_refs().is_empty());
    assert!(cleared.nana_declarations().any(|(_, op)| {
        matches!(
            op,
            nanatype_style::NanaStyleOp::Frame(frame) if frame.resource.is_none()
        )
    }));
    assert!(cleared.nana_declarations().any(|(_, op)| {
        matches!(
            op,
            nanatype_style::NanaStyleOp::Material(material)
                if material.source == nanatype_style::StyleSource::None
        )
    }));
    assert!(cleared.nana_declarations().any(|(_, op)| {
        matches!(
            op,
            nanatype_style::NanaStyleOp::Shader(shader)
                if shader.source == nanatype_style::StyleSource::None
        )
    }));
}

#[test]
fn full_decor_property_preserves_procedural_visual_semantics() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "decor-spec.ntcss",
        r#"nana-dialogue[part="decor"] {
          -nt-decor: decor(
            image("ornament.png"),
            motif(paper),
            layer(above),
            anchor(bottom-right),
            offset(-12px 8px),
            size(32px 40px),
            color(#112233cc),
            radius(3px),
            border(#44556680 1.5px dashed),
            gradient(linear-gradient(90deg, #11223380 0%, #44556600 100%)),
            shadow(0px, 2px, 4px, 0px, #00000066, outset),
            polygon(0% 0%, 100% 0%, 100% 100%, 0% 100%),
            rotate(15deg),
            opacity(0.75),
            text("印"),
            text-color(#abcdef),
            text-size(11px),
            font(name),
            when(speaker),
            motion(float, 12s, 1.5, 0.25),
            aspect-ratio(0.8),
            max-fraction(0.3 0.18),
            min-window(240px 360px)
          );
        }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();
    let decor = style
        .nana_declarations()
        .find_map(|(_, op)| match op {
            nanatype_style::NanaStyleOp::DecorSpec(decor) => Some(decor),
            _ => None,
        })
        .expect("full decor operation");
    assert_eq!(
        decor.resource.as_ref().unwrap().path.as_ref(),
        "ornament.png"
    );
    assert_eq!(decor.motif, Some(nanatype_style::MotifKind::Paper));
    assert_eq!(decor.layer, nanatype_style::DecorLayerStyle::Above);
    assert_eq!(decor.anchor, Some(nanatype_style::DecorAnchor::BottomRight));
    assert_eq!(decor.offset, [LengthSpec::Px(-12.0), LengthSpec::Px(8.0)]);
    assert_eq!(decor.size, [LengthSpec::Px(32.0), LengthSpec::Px(40.0)]);
    assert_eq!(decor.shadows.len(), 1);
    assert_eq!(decor.polygon.len(), 4);
    assert_eq!(decor.text, "印");
    assert_eq!(decor.font, nanatype_style::DecorFontStyle::Name);
    assert_eq!(decor.when, nanatype_style::DecorWhenStyle::Speaker);
    let motion = decor.motion.expect("motion");
    assert_eq!(motion.period_s, 12.0);
    assert_eq!(motion.amplitude, 1.5);
    assert_eq!(motion.phase, 0.25);
    assert_eq!(decor.aspect_ratio, Some(0.8));
    assert_eq!(decor.max_fraction, Some([0.3, 0.18]));
    assert_eq!(decor.min_window, Some([240.0, 360.0]));
    assert!(
        style
            .resource_refs()
            .iter()
            .any(|resource| resource.path.as_ref() == "ornament.png")
    );

    for text in ["a".repeat(65), "line\nbreak".to_owned()] {
        let css = format!(
            r#"nana-dialogue[part="decor"] {{ -nt-decor: decor(text("{}")); }}"#,
            text.replace('\n', "\\a ")
        );
        let errors = CompiledSkinStyle::compile(
            "unsafe-decor-text.ntcss",
            &css,
            &registry,
            &PropertyParserRegistry::builtin(),
            Default::default(),
        )
        .expect_err("ornament glyphs must remain bounded single-line decoration");
        assert!(errors.iter().any(|error| {
            error.code == StyleDiagnosticCode::InvalidValue
                && error.message.contains("at most 64 bytes")
        }));
    }
}

#[test]
fn repeated_extension_declarations_accumulate_within_the_winning_rule_only() {
    let registry = PartRegistry::builtin();
    let style = CompiledSkinStyle::compile(
        "decor-list.ntcss",
        r#"nana-dialogue[part="decor"] {
          -nt-decor: decor(offset(1px 0px));
          -nt-decor: decor(offset(2px 0px));
          -nt-shader: effect("base") fill;
          -nt-shader: effect("foreground") overlay;
        }
        nana-dialogue[data-source="preview"][part="decor"] {
          -nt-decor: decor(offset(3px 0px));
          -nt-shader: none;
        }"#,
        &registry,
        &PropertyParserRegistry::builtin(),
        Default::default(),
    )
    .unwrap();

    let contract = registry
        .contract_id_by_tag("nana-dialogue")
        .expect("dialogue contract");
    let tree = |source: &str| {
        let mut root =
            PartNode::new(PartId::new(contract.clone(), "root")).with_state("source", source);
        root.push_child(PartNode::new(PartId::new(contract.clone(), "decor")));
        PartTree::new(root)
    };
    let display = style
        .resolve_path(&tree("display"), &[0], &StyleResolveEnv::default())
        .unwrap()
        .unwrap();
    let decor_offsets = display
        .nana_ops
        .iter()
        .filter_map(|op| match op {
            NanaStyleOp::DecorSpec(decor) => match decor.offset[0] {
                LengthSpec::Px(value) => Some(value),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(decor_offsets, vec![1.0, 2.0]);
    let shader_layers = display
        .nana_ops
        .iter()
        .filter_map(|op| match op {
            NanaStyleOp::Shader(shader) => Some(shader.target),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shader_layers,
        vec![ShaderTarget::Fill, ShaderTarget::Overlay]
    );

    let preview = style
        .resolve_path(&tree("preview"), &[0], &StyleResolveEnv::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        preview
            .nana_ops
            .iter()
            .filter(|op| matches!(op, NanaStyleOp::DecorSpec(_)))
            .count(),
        1
    );
    assert!(preview.nana_ops.iter().any(|op| {
        matches!(
            op,
            NanaStyleOp::Shader(shader) if shader.source == nanatype_style::StyleSource::None
        )
    }));
}
