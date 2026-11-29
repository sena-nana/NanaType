//! Regression tests and full-window visual screenshots for the Artist-Friendly UX
//! milestones (ViewMode defaults & reactive switching, 2-step New Skin Wizard,
//! Design Workspace in Artist Mode + Nine-Slice Modal, Assets Library,
//! Package Info, 3-tier Publish Checklist, and 960x600 / 1280x800 layout room).

mod common;

use nana_ui::runtime::view::entity_ref;
use nana_ui::runtime::{AccessibilityAction, AccessibilityActionRequest, StableNodeId};
use nana_ui_devtools::agent::RuntimeAgentSession;
use nanatype_editor::{
    msg::Msg,
    session::{self, Action, Mode},
    ui::{
        self, Ui,
        schema::{NineSliceTarget, ViewMode},
    },
};
use nanatype_frame::packages::package_rows;
use nanatype_i18n::Locale;
use nanatype_settings::Settings;
use nanatype_theme::{
    MANIFEST, SkinRegistry,
    editor::{CURATED_SKIN_TEMPLATES, ProjectKind, SkinStart},
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

const BRAIN_SHOTS_DIR: &str =
    r"C:\Users\Administrator\.gemini\antigravity\brain\f3aac1b3-6e32-40c8-80a8-2f4a0367e3bf";

fn init_test_media() {
    static MEDIA_DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    let dir = MEDIA_DIR.get_or_init(|| tempfile::tempdir().unwrap());
    nanatype_frame::media::init(dir.path());
}

fn shot_path(name: &str) -> PathBuf {
    let dir = PathBuf::from(BRAIN_SHOTS_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn flush_n(agent: &mut RuntimeAgentSession, n: usize) {
    for _ in 0..n {
        agent.flush().unwrap();
    }
}

fn settle_animations(agent: &mut RuntimeAgentSession) {
    static CLOCK_MS: AtomicU64 = AtomicU64::new(1000);
    for _ in 0..3 {
        let now = CLOCK_MS.fetch_add(1000, Ordering::Relaxed);
        agent
            .document_mut()
            .context_mut()
            .advance_animations(std::time::Duration::from_millis(now));
        agent.flush().unwrap();
    }
}

#[derive(Debug, Clone)]
struct NodeInfo {
    id: u64,
    disabled: bool,
    width: f32,
}

fn find_node(agent: &RuntimeAgentSession, suffix: &str) -> Option<NodeInfo> {
    agent
        .accessibility_dump()
        .into_iter()
        .find(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(suffix)))
        .map(|n| NodeInfo {
            id: n.id,
            disabled: n.disabled,
            width: n.bounds.width,
        })
}

fn activate_key_via_keyboard(agent: &mut RuntimeAgentSession, suffix: &str, physical: &str) {
    let node = find_node(agent, suffix)
        .unwrap_or_else(|| panic!("expected node ending with {suffix}"));
    assert!(!node.disabled, "node {suffix} should not be disabled");
    let doc = agent.document().document();
    agent
        .document_mut()
        .context_mut()
        .apply_accessibility_action(
            doc,
            AccessibilityActionRequest {
                target: StableNodeId::new(node.id).unwrap(),
                action: AccessibilityAction::Focus,
            },
        )
        .unwrap();
    agent.flush().unwrap();
    let logical = if physical == "Space" { " " } else { physical };
    agent.key_press(logical, physical, Default::default()).unwrap();
    flush_n(agent, 4);
}

fn validate_and_view(
    registry: &SkinRegistry,
    session: &mut session::Session,
) -> Arc<session::EditorView> {
    if let Some((ticket, project)) = session.validation_due() {
        session.validated(ticket, Arc::new(session::validate(registry, &project)));
    }
    Arc::new(session.view(None, false))
}

fn tiny_png_bytes() -> Vec<u8> {
    // 1x1 RGBA PNG encoded via image crate / minimal valid PNG bytes.
    // Let's build a 32x32 RGBA image with a visible border using `image`.
    let mut img = image::RgbaImage::new(32, 32);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let border = x < 4 || x >= 28 || y < 4 || y >= 28;
        *px = if border {
            image::Rgba([92, 108, 220, 255])
        } else {
            image::Rgba([244, 246, 255, 220])
        };
    }
    let mut buf = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut buf);
    img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
    buf
}

fn make_rich_skin_session(registry: &SkinRegistry) -> session::Session {
    let mut session =
        session::copy_installed(registry, "nanatype.parchment", "artist.ux.sample").unwrap();
    session.import("assets/frame.png", tiny_png_bytes()).unwrap();
    let mut skin_toml = std::str::from_utf8(&session.project.files[MANIFEST])
        .unwrap()
        .to_owned();
    if !skin_toml.contains("[dialogue.box.frame]") {
        skin_toml.push_str(
            "\n[dialogue.box.frame]\nimage = \"assets/frame.png\"\nslice = [6, 6, 6, 6]\n",
        );
    }
    session.edit(MANIFEST, &skin_toml).unwrap();
    session
}

#[test]
fn artist_vs_developer_default_view_mode_and_reactive_switching() {
    init_test_media();
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");

    // 1. Skin & Sounds default to Artist; Lua defaults to Developer.
    for (kind, id, expected) in [
        (ProjectKind::Skin, "artist.skin", ViewMode::Artist),
        (ProjectKind::Sounds, "artist.sounds", ViewMode::Artist),
        (ProjectKind::Resources, "artist.res", ViewMode::Artist),
        (ProjectKind::Lua, "dev.lua", ViewMode::Developer),
    ] {
        let mut s = session::create(kind, id).unwrap();
        let view = validate_and_view(&registry, &mut s);
        let ui = Ui::new(
            Arc::new(Settings::default()),
            Arc::new(Default::default()),
            Locale::ZhCn,
        );
        ui.proj().package_editor.set(Some(view));
        assert_eq!(
            ui::shell::view_mode(ui),
            expected,
            "{kind:?} must default to {expected:?}"
        );
    }

    // 2. Activity Rail hides Data in Artist mode when empty, and toggling
    //    `editor-view-mode-toggle` updates Rail, Design, Files, and Properties reactively.
    let mut skin_session = make_rich_skin_session(&registry);
    let view = validate_and_view(&registry, &mut skin_session);
    let ui = Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::ZhCn,
    );
    ui.proj().package_editor.set(Some(view));
    ui.proj().mode.set(Mode::Design);
    ui.proj()
        .properties_path
        .set(vec!["dialogue".into(), "box".into()]);

    let mut agent = common::session().themed(false).mount(1280, 800, move || {
        ui::window::editor_window(ui, entity_ref())
    });
    flush_n(&mut agent, 4);

    assert!(!ui::shell::is_developer(ui));
    // Data tab hidden in Artist mode when no [data]/[pipelines] exist.
    let data_rail = find_node(&agent, "package-editor-mode:pkgedit-mode-data");
    assert!(
        data_rail.as_ref().is_none_or(|n| n.width == 0.0),
        "Data rail button should be hidden in Artist mode: {data_rail:?}"
    );
    // Properties inspector in Artist mode does NOT render raw Add field button.
    assert!(
        find_node(&agent, "editor-properties-add").is_none(),
        "Artist mode inspector should hide raw Add field"
    );

    // Toggle to Developer Mode via keyboard on the toolbar toggle button.
    activate_key_via_keyboard(&mut agent, "editor-view-mode-toggle", "Enter");
    assert!(ui::shell::is_developer(ui));

    // Data tab becomes visible and inspector reactively switches to Developer mode.
    let data_rail_dev = find_node(&agent, "package-editor-mode:pkgedit-mode-data")
        .expect("Data rail button in Developer mode");
    assert!(data_rail_dev.width > 0.0);
    assert!(
        find_node(&agent, "editor-properties-add").is_some(),
        "Developer mode inspector should show Add field"
    );

    // Switch to Mode::Files: Developer shows File Tree; toggling back to Artist shows Assets Library.
    ui.proj().mode.set(Mode::Files);
    flush_n(&mut agent, 4);
    assert!(
        find_node(&agent, "package-editor-assets-library").is_none(),
        "Developer Files mode should show code/file tree"
    );

    activate_key_via_keyboard(&mut agent, "editor-view-mode-toggle", "Enter");
    assert!(!ui::shell::is_developer(ui));
    assert!(
        find_node(&agent, "package-editor-assets-library").is_some(),
        "Artist Files mode should reactively switch to Assets Library"
    );
}

#[test]
fn launcher_and_two_step_skin_wizard_templates_and_screenshot() {
    init_test_media();
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
    let rows = Arc::new(package_rows(&registry));

    let ui = Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::ZhCn,
    );
    ui.global.packages.set(rows);

    let mut agent = common::session().themed(false).mount(1280, 800, move || {
        ui::window::editor_window(ui, entity_ref())
    });
    flush_n(&mut agent, 4);

    // Launcher search & New Package button present.
    assert!(find_node(&agent, "launcher-package-search").is_some());
    assert!(find_node(&agent, "package-editor-new").is_some());

    // Open Wizard Step 1.
    activate_key_via_keyboard(&mut agent, "package-editor-new", "Enter");
    for g in ["Skin", "Sounds", "Resources", "Plugin"] {
        assert!(
            find_node(&agent, &format!("editor-wizard-goal-{g}")).is_some(),
            "wizard step 1 missing goal {g}"
        );
    }

    // Advance to Step 2.
    activate_key_via_keyboard(&mut agent, "editor-wizard-next", "Enter");
    assert!(
        find_node(&agent, "editor-wizard-tpl-blank").is_some(),
        "wizard step 2 missing Blank Canvas"
    );
    for tpl in CURATED_SKIN_TEMPLATES {
        assert!(
            find_node(&agent, &format!("editor-wizard-tpl:{tpl}")).is_some(),
            "wizard step 2 missing curated template {tpl}"
        );
    }

    // Pick a curated template so Inherit / Standalone Copy toggle appears too.
    activate_key_via_keyboard(&mut agent, "editor-wizard-tpl:nanatype.halo", "Enter");
    settle_animations(&mut agent);
    agent.screenshot_png(shot_path("wizard.png")).unwrap();

    // Verify backend SkinStart::Blank, Inherit, and Copy all create valid sessions.
    for start in [
        SkinStart::Blank,
        SkinStart::Inherit {
            base_id: "nanatype.halo".into(),
        },
        SkinStart::Copy {
            base_id: "nanatype.halo".into(),
        },
    ] {
        let mut s = session::create_skin(&registry, start, "测试皮肤", "Nana", "CC-BY-4.0", None)
            .unwrap();
        let report = session::validate(&registry, &s.project);
        assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
        s.validated(1, Arc::new(report));
    }
}

#[test]
fn design_artist_mode_and_nine_slice_modal_with_screenshots() {
    init_test_media();
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
    let mut session = make_rich_skin_session(&registry);
    let view = validate_and_view(&registry, &mut session);

    let ui = Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::ZhCn,
    );
    ui.proj().package_editor.set(Some(view));
    ui.proj().mode.set(Mode::Design);
    ui.proj()
        .properties_path
        .set(vec!["dialogue".into(), "box".into()]);

    let mut agent = common::session().themed(false).mount(1280, 800, move || {
        ui::window::editor_window(ui, entity_ref())
    });
    flush_n(&mut agent, 5);

    // Visual Object Tree + Schema semantic inspector + live canvas present.
    assert!(find_node(&agent, "editor-layers").is_some());
    assert!(find_node(&agent, "editor-properties").is_some());
    assert!(find_node(&agent, "package-editor-preview").is_some());
    // OptionalSectionCard switch for dialogue.box.shadow exists.
    assert!(
        find_node(&agent, "editor-property:skin.toml:dialogue.box.shadow").is_some(),
        "OptionalSectionCard for dialogue.box.shadow must render in Artist Mode"
    );

    agent.screenshot_png(shot_path("design-artist.png")).unwrap();

    // Toggle OptionalSectionCard switch (`dialogue.box.shadow`) via keyboard Space.
    activate_key_via_keyboard(&mut agent, "editor-property:skin.toml:dialogue.box.shadow", "Space");
    let msgs = agent.document_mut().context_mut().take_program_messages();
    let added_shadow = msgs.into_iter().any(|m| {
        matches!(
            m.downcast_ref::<Msg>(),
            Some(Msg::PackageEditor(Action::SetDeclaration { file, path, .. }))
            if file == MANIFEST && path == &["dialogue", "box", "shadow"]
        )
    });
    assert!(added_shadow, "OptionalSectionCard toggle must dispatch SetDeclaration");

    // Navigate into `dialogue.box.frame` and open Nine-Slice Editor modal from AssetSlot.
    ui.proj()
        .properties_path
        .set(vec!["dialogue".into(), "box".into(), "frame".into()]);
    flush_n(&mut agent, 4);
    activate_key_via_keyboard(
        &mut agent,
        "editor-property-9s-open:skin.toml:dialogue.box.frame.image",
        "Enter",
    );
    assert_eq!(
        ui.proj().nine_slice_target.get_untracked(),
        Some(NineSliceTarget {
            file: MANIFEST.into(),
            path: vec!["dialogue".into(), "box".into(), "frame".into()],
            label_key: "pkgedit-9s-title".into(),
        })
    );
    assert!(
        find_node(&agent, "editor-9s-auto20").is_some(),
        "Nine-Slice modal controls must render when opened from Properties"
    );

    settle_animations(&mut agent);
    agent.screenshot_png(shot_path("nine-slice.png")).unwrap();

    // Click Auto 20% in Nine-Slice modal and verify SetDeclaration on `dialogue.box.frame.slice`.
    activate_key_via_keyboard(&mut agent, "editor-9s-auto20", "Enter");
    let msgs = agent.document_mut().context_mut().take_program_messages();
    let updated_slice = msgs.into_iter().any(|m| {
        matches!(
            m.downcast_ref::<Msg>(),
            Some(Msg::PackageEditor(Action::SetDeclaration { file, path, value: Some(_), .. }))
            if file == MANIFEST && path == &["dialogue", "box", "frame", "slice"]
        )
    });
    assert!(updated_slice, "Nine-Slice Auto 20% must commit slice declaration");
}

#[test]
fn assets_library_package_info_and_publish_checklist_with_screenshots() {
    init_test_media();
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
    let mut session = make_rich_skin_session(&registry);
    session.select("assets/frame.png");
    let view = validate_and_view(&registry, &mut session);

    let ui = Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::ZhCn,
    );
    ui.global.packages.set(Arc::new(package_rows(&registry)));
    ui.proj().package_editor.set(Some(view));
    ui.proj().mode.set(Mode::Files);

    let mut agent = common::session().themed(false).mount(1280, 800, move || {
        ui::window::editor_window(ui, entity_ref())
    });
    flush_n(&mut agent, 5);

    // Assets Library renders with cards & quick-apply actions for selected image.
    assert!(find_node(&agent, "package-editor-assets-library").is_some());
    assert!(find_node(&agent, "editor-asset-apply-9slice").is_some());
    agent.screenshot_png(shot_path("assets-library.png")).unwrap();

    // Clicking "Use as Dialogue 9-slice Frame" dispatches BatchDeclarations and opens modal.
    activate_key_via_keyboard(&mut agent, "editor-asset-apply-9slice", "Enter");
    assert!(ui.proj().nine_slice_target.get_untracked().is_some());
    let msgs = agent.document_mut().context_mut().take_program_messages();
    assert!(msgs.into_iter().any(|m| matches!(
        m.downcast_ref::<Msg>(),
        Some(Msg::PackageEditor(Action::BatchDeclarations { file, .. })) if file == MANIFEST
    )));
    ui::set_nine_slice_target(ui, None);
    settle_animations(&mut agent);

    // Package Info view: Cover capture/import, Base dropdown, official tag chips.
    ui.proj().mode.set(Mode::Package);
    flush_n(&mut agent, 4);
    assert!(find_node(&agent, "package-editor-capture-cover").is_some());
    assert!(find_node(&agent, "package-editor-import-cover").is_some());
    assert!(find_node(&agent, "package-editor-field:pkgedit-base").is_some());
    assert!(find_node(&agent, "package-editor-tag:classic").is_some());

    // Publish Checklist view: 3-tier Distribution cards + summary.
    ui.proj().mode.set(Mode::Signing);
    settle_animations(&mut agent);
    assert!(find_node(&agent, "editor-publish-tier:Open").is_some());
    assert!(find_node(&agent, "editor-publish-tier:Standard").is_some());
    assert!(find_node(&agent, "editor-publish-tier:Locked").is_some());
    agent.screenshot_png(shot_path("publish-checklist.png")).unwrap();
}

#[test]
fn artist_ux_has_no_horizontal_overflow_at_960x600_and_1280x800() {
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
    let mut session = make_rich_skin_session(&registry);
    let view = validate_and_view(&registry, &mut session);

    let mut bad = Vec::new();
    for locale in Locale::ALL {
        for (w, h) in [(960_u32, 600_u32), (1280, 800)] {
            for mode in [Mode::Design, Mode::Files, Mode::Package, Mode::Signing] {
                let ui = Ui::new(
                    Arc::new(Settings::default()),
                    Arc::new(Default::default()),
                    locale,
                );
                ui.proj().package_editor.set(Some(view.clone()));
                ui.proj().mode.set(mode);
                if mode == Mode::Design {
                    ui.proj()
                        .properties_path
                        .set(vec!["dialogue".into(), "box".into()]);
                }
                let mut agent = common::session().themed(false).mount(w, h, move || {
                    ui::window::editor_window(ui, entity_ref())
                });
                flush_n(&mut agent, 4);
                for n in agent
                    .accessibility_dump()
                    .into_iter()
                    .filter(|n| n.bounds.width > 0.0 && n.bounds.height > 0.0 && n.role != "generic")
                {
                    if matches!(
                        n.role.as_str(),
                        "button" | "switch" | "slider" | "checkbox" | "combobox" | "text-input"
                            | "radio-group" | "tab" | "spin-button"
                    ) && n.label.as_deref().is_none_or(|l| l.trim().is_empty())
                    {
                        bad.push(format!(
                            "{locale:?} {w}x{h} {mode:?}: unnamed {} ({:?})",
                            n.role, n.agent_path
                        ));
                    }
                    if n.bounds.x < -1.0 || n.bounds.x + n.bounds.width > w as f32 + 1.0 {
                        bad.push(format!(
                            "{locale:?} {w}x{h} {mode:?}: {} {:?} ({:?}) at {:?}",
                            n.role, n.label, n.agent_path, n.bounds
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "layout overflow detected:\n{}", bad.join("\n"));
}
