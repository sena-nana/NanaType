use super::*;
use crate::KitComponent;
use crate::design_system::TextRole;

#[test]
fn builtin_templates_all_validate_cleanly() {
    let templates = builtin_templates();
    assert_eq!(templates.len(), BUILTIN_TEMPLATE_SOURCES.len());
    let empty = BTreeMap::new();
    for (id, spec) in templates {
        assert_eq!(spec.id, *id);
        let mut diags = Vec::new();
        validate_template(id, spec, &empty, &mut diags);
        let errors: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == nanatype_pkg::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{id} validation errors: {errors:?}");
    }
}

#[test]
fn condition_structured_variants_and_namespace_collection() {
    let truthy = Condition::Truthy(BindingPath::parse("media.has_cover").unwrap());
    let negated = Condition::Not(Box::new(Condition::Truthy(
        BindingPath::parse("media.paused").unwrap(),
    )));
    let eq = Condition::Eq(
        BindingPath::parse("media.status").unwrap(),
        ConditionLiteral::String("playing".into()),
    );
    let ne = Condition::Ne(
        BindingPath::parse("param.mode").unwrap(),
        ConditionLiteral::String("scroll".into()),
    );
    let combined = Condition::All(vec![truthy, negated, eq, ne]);
    assert_eq!(combined.depth(), 3);
}

#[test]
fn validation_rejects_bad_bindings_and_item_outside_list() {
    let mut bad = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
    bad.root = TemplateNode {
        id: Some("bad".into()),
        when: None,
        layout: NodeLayout::default(),
        kind: TemplateNodeKind::Column {
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![
                TemplateNode {
                    id: Some("t1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Text {
                        text: TextTemplate::from("{media.nonexistent}"),
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                        light: false,
                    },
                },
                TemplateNode {
                    id: Some("t2".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Text {
                        text: TextTemplate::from("{item.text}"),
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                        light: false,
                    },
                },
                TemplateNode {
                    id: Some("p1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::KitComponent {
                        component: KitComponent::NanaProgress,
                        variant: None,
                        density: None,
                        props: BTreeMap::from([(
                            "value".to_owned(),
                            KitPropValue::Bind(BindingPath::parse("media.title").unwrap()),
                        )]),
                        slots: BTreeMap::new(),
                        actions: BTreeMap::new(),
                    },
                },
                TemplateNode {
                    id: Some("img1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Image {
                        source: ImageSource::Bind(BindingPath::parse("media.title").unwrap()),
                        fit: ImageFit::Cover,
                        radius: 0.0,
                        fallback: None,
                        tint: None,
                    },
                },
                TemplateNode {
                    id: Some("t3".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Text {
                        text: TextTemplate::from("{media.position_ms|bogus}"),
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                        light: false,
                    },
                },
            ],
        },
    };
    let mut diags = Vec::new();
    validate_template("test.bad", &bad, &BTreeMap::new(), &mut diags);
    assert!(diags.len() >= 5, "expected 5 errors, got: {diags:?}");
}

#[test]
fn plugin_dotted_package_binding_validates_with_rsplit_once() {
    let mut spec = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
    spec.root = TemplateNode {
        id: Some("root".into()),
        when: None,
        layout: NodeLayout::default(),
        kind: TemplateNodeKind::Column {
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![TemplateNode {
                id: Some("counter".into()),
                when: None,
                layout: NodeLayout::default(),
                kind: TemplateNodeKind::Text {
                    text: TextTemplate::from("{plugin.com.example.counter.count}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                    light: false,
                },
            }],
        },
    };
    let mut diags = Vec::new();
    validate_template("test.plugin_dotted", &spec, &BTreeMap::new(), &mut diags);
    assert!(diags.is_empty(), "unexpected errors: {diags:?}");

    // Namespaced external template ID `<pkg_id>/<stem>` validates cleanly.
    validate_template(
        "com.example.counter/card",
        &spec,
        &BTreeMap::new(),
        &mut diags,
    );
    assert!(
        diags.is_empty(),
        "unexpected errors for namespaced id: {diags:?}"
    );

    // Missing key segment (only `plugin.counter`) must still fail.
    if let TemplateNodeKind::Column { children, .. } = &mut spec.root.kind
        && let TemplateNodeKind::Text { text, .. } = &mut children[0].kind
    {
        *text = TextTemplate::from("{plugin.counter}");
    }
    diags.clear();
    validate_template(
        "test.plugin_missing_key",
        &spec,
        &BTreeMap::new(),
        &mut diags,
    );
    assert!(!diags.is_empty());
}

#[test]
fn validate_template_without_skin_params_defers_undeclared_param_until_skin_merge() {
    let mut spec = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
    spec.root = TemplateNode {
        id: Some("root".into()),
        when: None,
        layout: NodeLayout::default(),
        kind: TemplateNodeKind::Column {
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![TemplateNode {
                id: Some("skin_param_text".into()),
                when: None,
                layout: NodeLayout::default(),
                kind: TemplateNodeKind::Text {
                    text: TextTemplate::from("{param.skin_only_label}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                    light: false,
                },
            }],
        },
    };

    let mut pre_diags = Vec::new();
    validate_template_without_skin_params("test.deferred", &spec, &mut pre_diags);
    assert!(
        pre_diags.is_empty(),
        "unexpected pre-validation errors: {pre_diags:?}"
    );

    let mut full_diags = Vec::new();
    validate_template("test.deferred", &spec, &BTreeMap::new(), &mut full_diags);
    assert!(
        full_diags
            .iter()
            .any(|d| d.message.contains("undeclared param")),
        "expected undeclared param error without skin param, got {full_diags:?}"
    );

    let skin_params = BTreeMap::from([(
        "skin_only_label".to_owned(),
        crate::params::ParamSpec {
            kind: crate::params::ParamType::Text,
            ..Default::default()
        },
    )]);
    full_diags.clear();
    validate_template("test.deferred", &spec, &skin_params, &mut full_diags);
    assert!(
        full_diags.is_empty(),
        "expected merged skin param to validate: {full_diags:?}"
    );
}
