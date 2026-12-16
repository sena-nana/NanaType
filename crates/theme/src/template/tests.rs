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
                .filter(|d| d.severity == crate::Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{id} validation errors: {errors:?}");
        }
    }

    #[test]
    fn condition_shorthand_and_structured_parse() {
        assert_eq!(
            Condition::parse_shorthand("media.has_cover").unwrap(),
            Condition::Truthy(BindingPath::parse("media.has_cover").unwrap())
        );
        assert_eq!(
            Condition::parse_shorthand("!media.paused").unwrap(),
            Condition::Not(Box::new(Condition::Truthy(
                BindingPath::parse("media.paused").unwrap()
            )))
        );
        assert_eq!(
            Condition::parse_shorthand("media.status == playing").unwrap(),
            Condition::Eq(
                BindingPath::parse("media.status").unwrap(),
                ConditionLiteral::String("playing".into())
            )
        );
        assert_eq!(
            Condition::parse_shorthand("param.mode != scroll").unwrap(),
            Condition::Ne(
                BindingPath::parse("param.mode").unwrap(),
                ConditionLiteral::String("scroll".into())
            )
        );
    }

    #[test]
    fn validation_rejects_bad_bindings_and_item_outside_list() {
        let mut bad = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
        bad.root = TemplateNode::Column {
            id: Some("bad".into()),
            when: None,
            layout: NodeLayout::default(),
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![
                TemplateNode::Text {
                    id: Some("t1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{media.nonexistent}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
                TemplateNode::Text {
                    id: Some("t2".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{item.text}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
                TemplateNode::KitComponent {
                    id: Some("p1".into()),
                    when: None,
                    layout: NodeLayout::default(),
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
                TemplateNode::Image {
                    id: Some("img1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    source: ImageSource::Bind(BindingPath::parse("media.title").unwrap()),
                    fit: ImageFit::Cover,
                    radius: 0.0,
                    fallback: None,
                    tint: None,
                },
                TemplateNode::Text {
                    id: Some("t3".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{media.position_ms|bogus}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
            ],
        };
        let mut diags = Vec::new();
        validate_template("test.bad", &bad, &BTreeMap::new(), &mut diags);
        assert!(diags.len() >= 5, "expected 5 errors, got: {diags:?}");
    }

    #[test]
    fn all_28_builtin_skins_validate_kit_compatibility_and_overrides() {
        let registry = crate::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let entries = registry.entries();
        assert_eq!(entries.len(), 28, "expected all 28 built-in skins");
        assert!(
            registry.template_packages().is_empty(),
            "skin-only overrides in night/parchment must not register as external template packages"
        );

        let builtins = builtin_templates();
        let specialized = [
            "nanatype.subtitle",
            "nanatype.adv",
            "nanatype.livechat",
            "nanatype.echo_void",
        ];

        for entry in entries {
            let loaded = registry
                .load(&entry.id)
                .unwrap_or_else(|e| panic!("failed to load {}: {e:?}", entry.id));
            let skin = &loaded.skin;
            assert_eq!(
                skin.meta.schema,
                crate::SKIN_SCHEMA,
                "{}: must use schema = 5",
                entry.id
            );
            assert!(
                skin.has_explicit_design_system(),
                "{}: must declare explicit [design_system]",
                entry.id
            );
            assert!(
                skin.skin_kit.is_some(),
                "{}: missing explicit [skin.kit]",
                entry.id
            );

            if !specialized.contains(&entry.id.as_str()) {
                assert_eq!(
                    skin.provided_components.len(),
                    KitComponent::ALL.len(),
                    "{}: general skin must support all 14 Skin Kit v1 components",
                    entry.id
                );
                for (tmpl_id, spec) in builtins {
                    let compat = crate::check_skin_template_compat(skin, &spec.used_components);
                    assert!(
                        compat.compatible,
                        "{} should be compatible with {tmpl_id}, got {:?}",
                        entry.id, compat.reasons
                    );
                }
            }
        }

        // Purpose-built specialized skins validate meaningfully.
        let subtitle = registry.load("nanatype.subtitle").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &subtitle,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );
        let sub_np = crate::check_skin_template_compat(
            &subtitle,
            &builtins[TEMPLATE_NOW_PLAYING].used_components,
        );
        assert!(!sub_np.compatible);
        assert!(!sub_np.missing_components.is_empty());

        let adv = registry.load("nanatype.adv").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(&adv, &builtins[TEMPLATE_DIALOGUE].used_components)
                .compatible
        );
        assert!(
            !crate::check_skin_template_compat(&adv, &builtins[TEMPLATE_VOTE].used_components)
                .compatible
        );

        let livechat = registry.load("nanatype.livechat").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_DANMAKU].used_components
            )
            .compatible
        );
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_HISTORY].used_components
            )
            .compatible
        );
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_SUPERCHAT_BOARD].used_components
            )
            .compatible
        );
        assert!(
            !crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );

        let echo_void = registry.load("nanatype.echo_void").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &echo_void,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );
        assert!(
            !crate::check_skin_template_compat(
                &echo_void,
                &builtins[TEMPLATE_TODO].used_components
            )
            .compatible
        );

        // Night & Parchment custom now_playing.vue overrides + custom kit styling.
        let night = registry.load("nanatype.night").unwrap().skin;
        let parchment = registry.load("nanatype.parchment").unwrap().skin;
        let celestial = registry.load("nanatype.celestial").unwrap().skin;
        assert!(
            night.provided_components[&KitComponent::NanaFrame]
                .surface
                .glow
                .is_some()
        );
        assert!(
            celestial.provided_components[&KitComponent::NanaFrame]
                .surface
                .inner_border_width
                > 0.0
        );

        for (id, skin) in [("night", &night), ("parchment", &parchment)] {
            let np = resolve_template(TEMPLATE_NOW_PLAYING, skin, None).unwrap();
            assert!(np.from_skin_override, "{id} should override now_playing");
            assert!(
                !np.spec.used_components.is_empty(),
                "{id} override should use Kit components"
            );
            crate::validate_override_params(
                &builtins[TEMPLATE_NOW_PLAYING].params,
                &np.spec.params,
            )
            .unwrap_or_else(|e| panic!("{id} override params invalid: {e:?}"));
            let compat = crate::check_skin_template_compat(skin, &np.spec.used_components);
            assert!(
                compat.compatible,
                "{id} override compat failed: {:?}",
                compat.reasons
            );
        }
    }

    #[test]
    fn plugin_dotted_package_binding_validates_with_rsplit_once() {
        let mut spec = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
        spec.root = TemplateNode::Column {
            id: Some("root".into()),
            when: None,
            layout: NodeLayout::default(),
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![TemplateNode::Text {
                id: Some("counter".into()),
                when: None,
                layout: NodeLayout::default(),
                text: TextTemplate::from("{plugin.com.example.counter.count}"),
                role: TextRole::Body,
                color: None,
                size: None,
                align: None,
                max_lines: None,
                ellipsis: false,
            }],
        };
        let mut diags = Vec::new();
        validate_template("test.plugin_dotted", &spec, &BTreeMap::new(), &mut diags);
        assert!(diags.is_empty(), "unexpected errors: {diags:?}");

        // Missing key segment (only `plugin.counter`) must still fail.
        if let TemplateNode::Column { children, .. } = &mut spec.root
            && let TemplateNode::Text { text, .. } = &mut children[0]
        {
            *text = TextTemplate::from("{plugin.counter}");
        }
        diags.clear();
        validate_template("test.plugin_missing_key", &spec, &BTreeMap::new(), &mut diags);
        assert!(!diags.is_empty());
    }

    #[test]
    fn validate_template_without_skin_params_defers_undeclared_param_until_skin_merge() {
        let mut spec = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
        spec.root = TemplateNode::Column {
            id: Some("root".into()),
            when: None,
            layout: NodeLayout::default(),
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![TemplateNode::Text {
                id: Some("skin_param_text".into()),
                when: None,
                layout: NodeLayout::default(),
                text: TextTemplate::from("{param.skin_only_label}"),
                role: TextRole::Body,
                color: None,
                size: None,
                align: None,
                max_lines: None,
                ellipsis: false,
            }],
        };

        let mut pre_diags = Vec::new();
        validate_template_without_skin_params("test.deferred", &spec, &mut pre_diags);
        assert!(pre_diags.is_empty(), "unexpected pre-validation errors: {pre_diags:?}");

        let mut full_diags = Vec::new();
        validate_template("test.deferred", &spec, &BTreeMap::new(), &mut full_diags);
        assert!(
            full_diags.iter().any(|d| d.message.contains("undeclared param")),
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
        assert!(full_diags.is_empty(), "expected merged skin param to validate: {full_diags:?}");
    }
