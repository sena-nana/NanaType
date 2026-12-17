//! Isolated, unsaved skin editing. Only Save dispatches an application message.
mod skin_editor;
mod stage;

pub use crate::ui::preview::{Draft, Pane, default_size, stage_pair, stage_pair_placeholder};
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, dynamic, entity_ref, on_mount, signal, widget,
};
use nana_ui::runtime::{Activate, SizeChanged, Stack};
use nana_ui_core::{AlignSpec, LengthSpec};
use nanatype_settings::Settings;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use self::skin_editor::{action, controls};
use self::stage::preview_stage;
use crate::msg::{Msg, SettingsMsg, SkinMsg};
use crate::ui::kit::{self, gap, hint};
use crate::ui::{SkinRow, Ui};

pub fn load_draft(settings: &Settings, id: &str, ui: Ui) -> Draft {
    Draft::load(settings, id, *ui)
}

pub(in crate::ui::settings) fn draft(ui: Ui, id: &str) -> Draft {
    crate::ui::preview::draft(*ui, id)
}

pub(in crate::ui::settings) fn change(ui: Ui, id: &str, f: impl FnOnce(&mut Draft)) {
    crate::ui::preview::change(*ui, id, f)
}

/// Both skin catalogue layouts preview a skin on selection; the preview
/// asks for its stage once it shows (see [`view`]).
pub(in crate::ui::settings) fn select(previewing: Signal<Option<String>>, row: &SkinRow) {
    if row.error.is_none() {
        previewing.set(Some(row.id.clone()));
    }
}

/// Fingerprint of a catalogue row's availability, fonts, and parameter/preset
/// schema so the editor remounts only when the skin schema or validity changes,
/// never when `ui.media.skin_preview` finishes loading.
fn param_schema_version(row: Option<&SkinRow>) -> u64 {
    let mut h = DefaultHasher::new();
    let Some(row) = row.filter(|r| r.error.is_none()) else {
        0u8.hash(&mut h);
        return h.finish();
    };
    let Some(skin) = row.skin.as_ref() else {
        1u8.hash(&mut h);
        return h.finish();
    };
    2u8.hash(&mut h);
    row.fallback_font.hash(&mut h);
    format!("{:?}", (&skin.params, &skin.presets)).hash(&mut h);
    h.finish()
}

/// The stage and the fields side by side: each column's basis and the
/// least it narrows to before they stack.
const COLUMN_W: f32 = 300.0;
const COLUMN_MIN_W: f32 = 280.0;

/// Set one surface's body font in skin `id`'s editor draft (a font imported
/// from that surface's picker).
pub fn set_font(ui: Ui, id: &str, history: bool, family: &str) {
    change(ui, id, |d| d.pane_mut(history).font = family.to_owned());
}

pub fn view(ui: Ui, previewing: Signal<Option<String>>) -> AnyView {
    let width = signal(0.0_f32);
    dynamic(
        move || {
            let id = previewing
                .get()
                .unwrap_or_else(|| ui.chrome.settings.with(|s| s.skin.id.clone()));
            let version = ui
                .media
                .skins
                .with(|rows| param_schema_version(rows.iter().find(|r| r.id == id)));
            let compat_key = ui
                .chrome
                .settings
                .with(|s| crate::ui::scene::global_skin_compat_key(s));
            let ext_ptr = ui
                .scene
                .external_templates
                .with(|e| Arc::as_ptr(e) as usize);
            (id, version, ui.chrome.locale.get(), compat_key, ext_ptr)
        },
        move |(id, _, locale, _, _)| {
            let id = id.clone();
            let row = ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == id).cloned());
            let Some(row) = row.filter(|r| r.skin.is_some() && r.error.is_none()) else {
                return hint(ui.now_t("skin-edit-unavailable"));
            };
            let skin = row.skin.clone().expect("checked above");
            let (_, compat_reason) =
                crate::ui::scene::check_global_skin_compat_for_ui(*ui, &skin, *locale);
            let incompatible = compat_reason.is_some();
            let compat_callout = compat_reason.map(|msg| kit::callout(kit::Tone::Danger, msg));
            let fallback_font = row.fallback_font;
            let apply_id = id.clone();
            let apply_read = id.clone();
            let ask = id.clone();
            let root = entity_ref::<Stack>();
            on_mount(move |cx| {
                if let Some(root) = root.get() {
                    let _ = cx.update(root, |_: &mut Stack, cx| {
                        cx.dispatch_program_all(Msg::Skin(SkinMsg::PreparePreview {
                            id: ask.clone(),
                            play: true,
                        }));
                    });
                }
            });
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .entity_ref(root)
            .key("skin-preview")
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    kit::spacer(),
                    widget(action(ui, ti::CHECK, "common-apply").disabled(incompatible))
                        .key("apply-preview")
                        .visible(move || ui.chrome.settings.with(|s| s.skin.id != apply_read))
                        .on_cx(move |_, _: &Activate, cx| {
                            if incompatible {
                                return;
                            }
                            let id = apply_id.clone();
                            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetSkin(id)));
                        }),
                )),
                compat_callout,
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::GROUP)
                        .wrap(true)
                        .align(AlignSpec::Start)
                        .width(LengthSpec::Fill)
                        .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::GROUP))),
                )
                .children((
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Px(COLUMN_W))
                            .grow(1.0)
                            .shrink(1.0)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(COLUMN_MIN_W))),
                    )
                    .key("skin-preview-stage-column")
                    .on(move |e: &SizeChanged| {
                        width.set_if_changed(e.width);
                    })
                    .children(preview_stage(ui, row, width)),
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Px(COLUMN_W))
                            .grow(1.0)
                            .shrink(1.0)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(COLUMN_MIN_W))),
                    )
                    .key("skin-preview-controls-column")
                    .children(controls(ui, &id, skin, fallback_font)),
                )),
            ))
            .into_any()
        },
    )
    .into_any()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
    use nanatype_settings::{Settings, SurfacePersonalization};

    use super::skin_editor::{follows_skin, line_marks};
    use super::*;

    fn fixture() -> (Ui, Arc<nanatype_skin::PreparedSkin>) {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let ui = Ui::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::ZhCn,
        );
        ui.media.skins.set(Arc::new(crate::ui::skin_rows(
            &registry,
            crate::i18n::Locale::ZhCn,
        )));
        (ui, skin)
    }

    fn click(session: &mut RuntimeAgentSession, name: &str) {
        session.flush().unwrap();
        let b = session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(name))
            .unwrap()
            .bounds;
        session
            .click_xy(b.x + b.width / 2.0, b.y + b.height / 2.0)
            .unwrap();
        session.flush().unwrap();
    }

    #[test]
    fn drafts_keep_each_skin_and_surface_separate_and_validate_both_before_save() {
        let (ui, base) = fixture();
        let original = ui.chrome.settings.get_untracked();
        change(ui, "nanatype.halo", |d| {
            d.display.size = "48".into();
            d.history.line_height = "2".into();
        });
        change(ui, "nanatype.night", |d| d.display.size = "32".into());
        let p = draft(ui, "nanatype.halo").profile(&base).unwrap();
        assert_eq!(p.display.text_size, Some(48.0));
        assert_eq!(p.history.text_size, None);
        assert_eq!(p.history.line_height, Some(2.0));
        assert_eq!(draft(ui, "nanatype.night").display.size, "32");
        assert!(Arc::ptr_eq(&ui.chrome.settings.get_untracked(), &original));
        for bad in ["NaN", "inf", "201", "7", "abc"] {
            change(ui, "nanatype.halo", |d| d.history.size = bad.into());
            assert!(draft(ui, "nanatype.halo").profile(&base).is_err(), "{bad}");
        }
        change(ui, "nanatype.halo", |d| {
            d.history.size.clear();
            d.display.width = "300".into();
        });
        let d = draft(ui, "nanatype.halo");
        let display_size = d
            .display
            .parse_size(crate::ui::preview::default_size(&base, false))
            .unwrap()
            .unwrap();
        assert_eq!(display_size[0], 300.0);
        assert_eq!(
            display_size[1],
            base.dialogue.region[1] + 2.0 * base.dialogue.overscan
        );
    }

    #[test]
    fn native_controls_edit_only_the_draft_and_save_the_browsed_skin_without_activation() {
        let (ui, base) = fixture();
        let active = ui.chrome.settings.get_untracked();
        let history = ui.history.rows_raw.get_untracked();
        let id = "nanatype.night";
        let doc_id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 700, 1400).unwrap();
        session.flush().unwrap();
        let input = session
            .accessibility_dump()
            .into_iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|id| id.ends_with("skin-edit-size-display"))
            })
            .expect("body size field");
        session.click_node(input.id).unwrap();
        session.key_press("End", "End", Default::default()).unwrap();
        for _ in 0..4 {
            session
                .key_press("Backspace", "Backspace", Default::default())
                .unwrap();
        }
        session.type_text("42").unwrap();
        // A number field commits on Enter, not per keystroke.
        assert_eq!(draft(ui, id).display.size, "");
        session
            .key_press("Enter", "Enter", Default::default())
            .unwrap();
        assert_eq!(draft(ui, id).display.size, "42");
        assert_eq!(ui.chrome.settings.get_untracked(), active);
        assert!(Arc::ptr_eq(&ui.history.rows_raw.get_untracked(), &history));
        assert!(
            session
                .document_mut()
                .context_mut()
                .take_program_messages()
                .is_empty()
        );
        change(ui, id, |d| d.history.size = "201".into());
        session.flush().unwrap();
        assert!(
            session
                .accessibility_dump()
                .iter()
                .any(
                    |n| n.label.as_deref() == Some(ui.now_t("skin-edit-save").as_str())
                        && n.disabled
                )
        );
        click(&mut session, &ui.now_t("skin-edit-save"));
        assert!(
            session
                .document_mut()
                .context_mut()
                .take_program_messages()
                .is_empty()
        );
        change(ui, id, |d| d.history.size.clear());
        session.flush().unwrap();
        click(&mut session, &ui.now_t("skin-edit-save"));
        let messages = session.document_mut().context_mut().take_program_messages();
        let saved = messages
            .into_iter()
            .find_map(|m| m.downcast::<Msg>().ok())
            .unwrap();
        let Msg::Skin(SkinMsg::SavePersonalization {
            id: saved_id,
            profile,
        }) = *saved
        else {
            panic!("save message");
        };
        assert_eq!(saved_id, id);
        assert_eq!(profile.display.text_size, Some(42.0));
        assert_eq!(ui.chrome.settings.get_untracked(), active);
        click(&mut session, &ui.now_t("skin-edit-reset"));
        let restored = draft(ui, id).profile(&base).unwrap();
        assert_eq!(restored.display, SurfacePersonalization::default());
        assert_eq!(restored.history, SurfacePersonalization::default());
        change(ui, id, |d| d.history.size = "72".into());
        click(&mut session, &ui.now_t("skin-edit-discard"));
        assert!(
            !ui.preview
                .skin_drafts
                .with_untracked(|m| m.contains_key(id))
        );
    }

    #[test]
    fn name_plate_and_ornament_fields_sit_with_the_display_and_edit_this_skins_draft() {
        let (ui, base) = fixture();
        let active = ui.chrome.settings.get_untracked();
        let id = "nanatype.night";
        let doc_id = DocumentId::new(11).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 700, 1600).unwrap();
        session.flush().unwrap();
        let find = |session: &mut RuntimeAgentSession, key: &str| {
            session
                .accessibility_dump()
                .into_iter()
                .filter(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key)))
                .collect::<Vec<_>>()
        };
        // One of each: the display has them, the history does not.
        for key in [
            "skin-part-name-visible",
            "skin-part-name-scale",
            "skin-part-decor-scale",
        ] {
            // A slider and its back-to-default button share the field's path.
            let mut paths: Vec<_> = find(&mut session, key)
                .into_iter()
                .filter_map(|n| n.agent_path)
                .collect();
            paths.dedup();
            assert_eq!(paths.len(), 1, "{key}");
        }
        let switch = find(&mut session, "skin-part-name-visible")[0].id;
        session.click_node(switch).unwrap();
        session.flush().unwrap();
        assert_eq!(draft(ui, id).name_visible, Some(false));
        // Only the draft changes; nothing is saved yet.
        assert_eq!(ui.chrome.settings.get_untracked(), active);
        change(ui, id, |d| d.name_scale = Some(1.5));
        click(&mut session, &ui.now_t("skin-edit-save"));
        let saved = session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .find_map(|m| m.downcast::<Msg>().ok())
            .unwrap();
        let Msg::Skin(SkinMsg::SavePersonalization {
            id: saved_id,
            profile,
        }) = *saved
        else {
            panic!("save message");
        };
        assert_eq!(saved_id, id);
        assert_eq!(profile.name_visible, Some(false));
        assert_eq!(profile.name_scale, Some(1.5));
        assert_eq!(profile.decor_scale, None);
        // Reset takes them back to the skin's own.
        click(&mut session, &ui.now_t("skin-edit-reset"));
        let d = draft(ui, id);
        assert_eq!((d.name_visible, d.name_scale), (None, None));
        assert!(follows_skin(&d));
    }

    #[test]
    fn line_height_snaps_to_common_values_and_the_skins_own() {
        let values = |default| {
            line_marks(default)
                .into_iter()
                .map(|m| m.value)
                .collect::<Vec<_>>()
        };
        // The skin's value stands in for the snap too close to it.
        assert_eq!(values(1.45), [1.0, 1.2, 1.45, 2.0, 2.5, 3.0]);
        assert_eq!(values(1.5), [1.0, 1.2, 1.5, 2.0, 2.5, 3.0]);
        assert_eq!(values(1.75), [1.0, 1.2, 1.5, 1.75, 2.0, 2.5, 3.0]);
    }

    fn commit_size(session: &mut RuntimeAgentSession, key: &str, text: &str) {
        session.flush().unwrap();
        let input = session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.agent_path.as_deref().is_some_and(|id| id.ends_with(key)))
            .unwrap_or_else(|| panic!("missing {key}"));
        session.click_node(input.id).unwrap();
        session.key_press("End", "End", Default::default()).unwrap();
        for _ in 0..4 {
            session
                .key_press("Backspace", "Backspace", Default::default())
                .unwrap();
        }
        session.type_text(text).unwrap();
        session
            .key_press("Enter", "Enter", Default::default())
            .unwrap();
    }

    #[test]
    fn each_surface_has_its_own_font_picker_and_typed_values_follow_the_skin() {
        let (ui, base) = fixture();
        let id = "nanatype.halo";
        let doc_id = DocumentId::new(7).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 700, 1400).unwrap();
        session.flush().unwrap();
        let nodes = session.accessibility_dump();
        let fonts: Vec<_> = nodes
            .iter()
            .filter(|n| {
                n.agent_path.as_deref().is_some_and(|p| {
                    p.rsplit('/')
                        .next()
                        .is_some_and(|k| k.starts_with("skin-edit-font-"))
                })
            })
            .collect();
        assert_eq!(fonts.len(), 2, "{fonts:?}");
        for key in ["windows-display", "windows-history"] {
            assert!(
                nodes
                    .iter()
                    .any(|n| n.label.as_deref() == Some(ui.now_t(key).as_str())),
                "{key}"
            );
        }
        // The text buttons are icon buttons now, still named by their text.
        for key in ["skin-edit-reset", "skin-edit-discard", "skin-edit-save"] {
            assert!(
                nodes
                    .iter()
                    .any(|n| n.role == "button"
                        && n.label.as_deref() == Some(ui.now_t(key).as_str())),
                "{key}"
            );
        }

        commit_size(&mut session, "skin-edit-size-display", "40");
        assert_eq!(draft(ui, id).display.size, "40");
        let default = base.dialogue.text.size;
        commit_size(&mut session, "skin-edit-size-display", &default.to_string());
        assert_eq!(draft(ui, id).display.size, "");

        // The font list keeps a family typed before it was offered.
        change(ui, id, |d| d.display.font = "Some Old Family".into());
        session.flush().unwrap();
        assert!(
            session
                .accessibility_dump()
                .iter()
                .any(|n| n.label.as_deref() == Some("Some Old Family")
                    || n.value.as_deref() == Some("Some Old Family")),
        );
    }

    #[test]
    fn resolution_field_edits_both_sides_and_its_presets_follow_the_skin() {
        let (ui, base) = fixture();
        let id = "nanatype.halo";
        let doc_id = DocumentId::new(7).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 700, 1400).unwrap();
        session.flush().unwrap();
        let key = "skin-edit-resolution-display";
        let node = |session: &mut RuntimeAgentSession, role: &str, label: &str| {
            session.flush().unwrap();
            session
                .accessibility_dump()
                .into_iter()
                .find(|n| {
                    n.role == role
                        && n.label.as_deref() == Some(label)
                        && n.agent_path.as_deref().is_some_and(|p| p.ends_with(key))
                })
                .unwrap_or_else(|| panic!("missing {role} {label}"))
                .id
        };
        let [w, h] = default_size(&base, false).map(f32::round);

        // A typed width lands in the draft; the height keeps following the skin.
        let width = node(&mut session, "text-input", &ui.now_t("skin-edit-width"));
        session.click_node(width).unwrap();
        session.key_press("End", "End", Default::default()).unwrap();
        for _ in 0..5 {
            session
                .key_press("Backspace", "Backspace", Default::default())
                .unwrap();
        }
        session.type_text("900").unwrap();
        session
            .key_press("Enter", "Enter", Default::default())
            .unwrap();
        assert_eq!(draft(ui, id).display.width, "900");
        assert_eq!(draft(ui, id).display.height, "");

        let pick = |session: &mut RuntimeAgentSession, label: String| {
            let menu = node(session, "menu", &ui.now_t("skin-edit-size-presets"));
            session.click_node(menu).unwrap();
            session.flush().unwrap();
            let item = session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.label.as_deref() == Some(label.as_str()))
                .unwrap_or_else(|| panic!("missing preset {label}"))
                .id;
            session.click_node(item).unwrap();
            session.flush().unwrap();
        };
        pick(&mut session, format!("{}% · {}×{}", 200, w * 2.0, h * 2.0));
        assert_eq!(draft(ui, id).display.width, (w * 2.0).to_string());
        assert_eq!(draft(ui, id).display.height, (h * 2.0).to_string());
        // The skin's own size clears the draft, so it follows the skin again.
        pick(
            &mut session,
            format!("{} · {w}×{h}", ui.now_t("common-skin-default")),
        );
        assert_eq!(draft(ui, id).display.width, "");
        assert_eq!(draft(ui, id).display.height, "");
        let history = draft(ui, id).history;
        assert_eq!(
            (history.width, history.height),
            (String::new(), String::new())
        );
    }

    /// A standalone skin with one param of each kind and a preset.
    fn param_skin() -> Arc<nanatype_skin::PreparedSkin> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(nanatype_pkg::PACKAGE_MANIFEST),
            "format = 1\nschema = 6\nid = \"test.params\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(nanatype_pkg::MANIFEST),
            r##"
[meta]
id = "test.params"
[params.fur]
type = "color"
default = "#fff7ec"
name = { zh-CN = "毛色" }
[params.size]
type = "number"
default = 28
min = 16
max = 40
step = 2
[params.align]
type = "enum"
default = "start"
options = [{ id = "start" }, { id = "center" }]
[params.shadow]
type = "bool"
default = false
[params.tag]
type = "text"
default = "abcd"
max_len = 4
allow_empty = false
[presets.night]
name = { zh-CN = "夜晚" }
values = { fur = "#2b2730", size = 32 }
[dialogue.box]
color = { param = "fur" }
[dialogue.text]
size = { param = "size" }
align = { param = "align" }
"##,
        )
        .unwrap();
        let files: Arc<dyn nanatype_pkg::SkinFiles> =
            Arc::new(nanatype_pkg::DirFiles::new(dir.path()));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Directory(dir.path().into()),
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .unwrap();
        loaded.skin
    }

    #[test]
    fn param_controls_edit_the_draft_keep_valid_values_and_save_them() {
        let (ui, _) = fixture();
        let base = param_skin();
        let id = "test.params";
        let doc_id = DocumentId::new(5).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 700, 1800).unwrap();
        session.flush().unwrap();

        let fur = session
            .accessibility_dump()
            .into_iter()
            .find(|n| {
                n.role == "text-input"
                    && n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.contains("skin-param-fur"))
            })
            .expect("hex field inside ColorField for the colour param");
        session.click_node(fur.id).unwrap();
        session.type_text("zz").unwrap();
        session.flush().unwrap();
        // Unparsable hex inside ColorField does not overwrite the draft value.
        let d = draft(ui, id);
        assert!(!d.params.values.contains_key("fur"));
        assert!(d.profile(&base).unwrap().params.is_empty());

        // Clear the ColorField hex input and type a valid hex color.
        session.click_node(fur.id).unwrap();
        session.key_press("End", "End", Default::default()).unwrap();
        for _ in 0..12 {
            session
                .key_press("Backspace", "Backspace", Default::default())
                .unwrap();
        }
        session.type_text("#102030").unwrap();
        session.flush().unwrap();
        let p = draft(ui, id).profile(&base).unwrap();
        assert_eq!(
            p.params.get("fur"),
            Some(&nanatype_model::ParamValue::Text("#102030".into()))
        );

        // A text param keeps invalid draft text in `raw` and shows its error.
        let tag = session
            .accessibility_dump()
            .into_iter()
            .find(|n| {
                n.role == "text-input"
                    && n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.contains("skin-param-tag"))
            })
            .expect("text field for the text param");
        session.click_node(tag.id).unwrap();
        session.key_press("End", "End", Default::default()).unwrap();
        session.type_text("z").unwrap();
        session.flush().unwrap();
        let d = draft(ui, id);
        assert!(d.params.raw.contains_key("tag"));
        assert!(!d.params.values.contains_key("tag"));
        let too_long_msg = ui.tr("skin-params-text-too-long", &[("max", 4.into())]);
        assert!(
            session
                .accessibility_dump()
                .iter()
                .any(|n| n.label.as_deref() == Some(too_long_msg.as_str()))
        );

        // A preset chip applies its values; matching values light it up.
        click(&mut session, "夜晚");
        let d = draft(ui, id);
        assert_eq!(d.params.matching_preset(base.param_set()), Some("night"));
        assert!(d.params.raw.is_empty());
        click(&mut session, &ui.now_t("skin-edit-save"));
        let saved = session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .find_map(|m| m.downcast::<Msg>().ok())
            .unwrap();
        let Msg::Skin(SkinMsg::SavePersonalization { profile, .. }) = *saved else {
            panic!("save message");
        };
        // Only values that differ from the defaults are kept.
        assert_eq!(profile.params.len(), 2);
        assert_eq!(
            profile.params.get("size"),
            Some(&nanatype_model::ParamValue::Number(32.0))
        );

        click(&mut session, &ui.now_t("skin-params-default"));
        assert!(draft(ui, id).params.values.is_empty());
        change(ui, id, |d| {
            d.params
                .set("shadow", nanatype_model::ParamValue::Bool(true))
        });
        click(&mut session, &ui.now_t("skin-edit-reset"));
        assert!(draft(ui, id).params.values.is_empty());
    }

    #[test]
    fn color_param_control_fits_inside_controls_column_without_overflow() {
        let (ui, _) = fixture();
        let base = param_skin();
        let id = "test.params";
        let doc_id = DocumentId::new(6).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let render_base = base.clone();
        doc.context_mut()
            .mount_view_root(doc_id, move || controls(ui, id, render_base, false))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, COLUMN_MIN_W as u32, 1800).unwrap();
        session.flush().unwrap();

        let dump = session.accessibility_dump();
        let fur_nodes: Vec<_> = dump
            .iter()
            .filter(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.contains("skin-param-fur"))
            })
            .collect();
        assert!(!fur_nodes.is_empty(), "expected skin-param-fur nodes");

        let hex_inputs: Vec<_> = fur_nodes
            .iter()
            .filter(|n| n.role == "text-input")
            .collect();
        assert_eq!(
            hex_inputs.len(),
            1,
            "expected a single hex text-input inside ColorField: {hex_inputs:?}"
        );

        for node in &fur_nodes {
            assert!(node.bounds.x >= -0.5, "node left out of bounds: {node:?}");
            assert!(
                node.bounds.x + node.bounds.width <= COLUMN_MIN_W + 0.5,
                "node overflows column width {COLUMN_MIN_W}: {node:?}"
            );
            assert!(
                node.bounds.width <= crate::ui::kit::field::DENSE + 1.0,
                "color control exceeds dense width {}: {node:?}",
                crate::ui::kit::field::DENSE
            );
        }

        let color_outer = fur_nodes
            .iter()
            .max_by(|a, b| a.bounds.width.total_cmp(&b.bounds.width))
            .unwrap();
        let label = dump
            .iter()
            .find(|n| n.label.as_deref() == Some("毛色"))
            .expect("color param label");
        assert!(
            label.bounds.width > 0.0,
            "label crushed to zero width: {label:?}"
        );
        assert!(
            label.bounds.x + label.bounds.width <= color_outer.bounds.x + 0.5,
            "label overlaps color field: label={label:?}, color={color_outer:?}"
        );
    }

    #[test]
    fn sample_does_not_write_to_live_settings_history_or_editors() {
        let (ui, base) = fixture();
        let settings = ui.chrome.settings.get_untracked();
        let history = ui.history.rows_raw.get_untracked();
        let draft = ui.editor.draft.get_untracked();
        let mut edited = load_draft(&settings, &settings.skin.id, ui);
        edited.history.size = "56".into();
        let doc_id = DocumentId::new(2).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || {
                crate::ui::preview::sample_history(*ui, &base, "nanatype.night", &edited)
                    .unwrap()
                    .0
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 300, 560).unwrap();
        session.flush().unwrap();
        assert_eq!(ui.chrome.settings.get_untracked(), settings);
        assert!(Arc::ptr_eq(&ui.history.rows_raw.get_untracked(), &history));
        assert!(Arc::ptr_eq(&ui.editor.draft.get_untracked(), &draft));
        assert!(
            session
                .document_mut()
                .context_mut()
                .take_program_messages()
                .is_empty()
        );
    }

    fn node_keys(session: &mut RuntimeAgentSession) -> Vec<String> {
        session.flush().unwrap();
        session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.agent_path)
            .filter_map(|p| p.rsplit('/').next().map(str::to_owned))
            .collect()
    }

    #[test]
    fn the_page_shows_before_its_stage_and_a_repeated_selection_keeps_it() {
        let (ui, _) = fixture();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let id = "nanatype.sakura";
        let doc_id = DocumentId::new(6).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        let previewing = signal(Some(id.to_owned()));
        doc.context_mut()
            .mount_view_root(doc_id, move || view(ui, previewing))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 720, 1400).unwrap();
        let keys = node_keys(&mut session);
        assert!(keys.iter().any(|k| k == "skin-preview-loading"), "{keys:?}");
        assert!(
            !keys.iter().any(|k| k == "skin-preview-display"),
            "{keys:?}"
        );
        assert!(
            !keys.iter().any(|k| k == "skin-preview-history"),
            "{keys:?}"
        );
        assert!(keys.iter().any(|k| k == "apply-preview"));
        assert!(!keys.iter().any(|k| k == "play-effects"), "{keys:?}");
        assert!(ui.media.skin_preview.get_untracked().is_none());
        let messages: Vec<_> = session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .filter_map(|m| m.downcast::<Msg>().ok().map(|b| *b))
            .collect();
        assert!(matches!(
            messages.as_slice(),
            [Msg::Skin(SkinMsg::PreparePreview { id: got_id, play: true })] if got_id == id
        ));

        crate::ui::prepare_skin_preview(ui, &registry, id, false).unwrap();
        let keys = node_keys(&mut session);
        assert!(
            keys.iter().any(|k| k == "skin-preview-display-box"),
            "{keys:?}"
        );
        assert!(
            keys.iter().any(|k| k == "skin-preview-history-box"),
            "{keys:?}"
        );
        assert!(keys.iter().any(|k| k == "skin-preview-display"), "{keys:?}");
        assert!(keys.iter().any(|k| k == "skin-preview-history"), "{keys:?}");
        assert!(!keys.iter().any(|k| k == "skin-preview-loading"));
        // Preparing the stage updates only the stage dynamic; the editor dynamic
        // does not remount or re-request preparation.
        assert!(
            session
                .document_mut()
                .context_mut()
                .take_program_messages()
                .is_empty()
        );
        let stage = ui.media.skin_preview.get_untracked().unwrap();
        let rows = ui.media.skins.get_untracked();
        // Selecting it again, with or without effects, keeps the stage and
        // the catalogue as they are.
        crate::ui::prepare_skin_preview(ui, &registry, id, false).unwrap();
        crate::ui::prepare_skin_preview(ui, &registry, id, true).unwrap();
        assert!(Arc::ptr_eq(
            &ui.media.skin_preview.get_untracked().unwrap(),
            &stage
        ));
        assert!(Arc::ptr_eq(&ui.media.skins.get_untracked(), &rows));
    }

    #[test]
    fn tall_and_maximum_previews_scale_the_entire_logical_canvas() {
        let (ui, _) = fixture();
        let id = "nanatype.halo";
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        crate::ui::prepare_skin_preview(ui, &registry, id, false).unwrap();
        let doc_id = DocumentId::new(4).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || view(ui, signal(None)))
            .unwrap();
        let skin = registry.load(id).unwrap().skin;
        let mut session = RuntimeAgentSession::new(doc, 720, 1400).unwrap();
        for history in [false, true] {
            for [w, h] in [
                [300.0, 1200.0],
                [800.0, 2400.0],
                [160.0, 8192.0],
                [8192.0, 8192.0],
                [8192.0, 96.0],
                [300.0, 240.0],
            ] {
                change(ui, id, |d| {
                    let (pane, other) = if history {
                        (&mut d.history, &mut d.display)
                    } else {
                        (&mut d.display, &mut d.history)
                    };
                    pane.width = w.to_string();
                    pane.height = h.to_string();
                    pane.size = "200".into();
                    *other = Pane::default();
                });
                session.flush().unwrap();
                let nodes = session.accessibility_dump();
                let bounds = |key| {
                    nodes
                        .iter()
                        .find(|n| {
                            n.agent_path
                                .as_deref()
                                .is_some_and(|p| p.rsplit('/').next() == Some(key))
                        })
                        .unwrap_or_else(|| panic!("missing {key}"))
                        .bounds
                        .clone()
                };
                let column = bounds("skin-preview-stage-column");
                let content_w = (column.width - 24.0).max(1.0);
                let display_logical = if history {
                    default_size(&skin, false)
                } else {
                    [w, h]
                };
                let history_logical = if history {
                    [w, h]
                } else {
                    default_size(&skin, true)
                };
                let display_expected = (content_w / display_logical[0])
                    .min(340.0 / display_logical[1])
                    .min(1.0);
                let history_expected = content_w / history_logical[0].max(1.0);
                let cases = [
                    (
                        "display",
                        bounds("skin-preview-display-box"),
                        bounds("skin-preview-canvas"),
                        bounds("skin-preview-display"),
                        display_logical,
                        display_expected,
                        "skin-preview-display-metrics",
                    ),
                    (
                        "history",
                        bounds("skin-preview-history-box"),
                        bounds("skin-preview-history-canvas"),
                        bounds("skin-preview-history"),
                        history_logical,
                        history_expected,
                        "skin-preview-history-metrics",
                    ),
                ];
                for (name, stage, canvas, content, logical, expected, metrics) in cases {
                    let scale = content.width / logical[0];
                    assert!(
                        (content.height - logical[1] * scale).abs() < 1.0,
                        "{history} {name} {w}x{h}: scale {scale} {content:?}"
                    );
                    assert!(
                        (scale - expected).abs() < 0.02,
                        "{history} {name} {w}x{h}: scale {scale} expected {expected}"
                    );
                    for actual in [&stage, &canvas, &content] {
                        assert!(
                            actual.x >= column.x
                                && actual.x + actual.width <= column.x + column.width + 0.5,
                            "{history} {name} {w}x{h}: {actual:?}"
                        );
                    }
                    assert!((stage.x - canvas.x).abs() < 0.5 && (stage.y - canvas.y).abs() < 0.5);
                    let label = bounds(metrics);
                    assert!(
                        label.y + label.height <= canvas.y + 1.0,
                        "{history} {name} metrics cover the render: {label:?} {canvas:?}"
                    );
                    assert!(
                        (stage.width - canvas.width).abs() < 0.5
                            && (stage.height - canvas.height).abs() < 0.5
                    );
                    assert!(
                        nodes.iter().any(|n| n
                            .agent_path
                            .as_deref()
                            .is_some_and(|p| p.ends_with(metrics))),
                        "{history} {name} missing {metrics}"
                    );
                    let caption = format!(
                        "{} × {} px · {:.0}%",
                        logical[0].round(),
                        logical[1].round(),
                        expected * 100.0
                    );
                    assert!(
                        nodes.iter().any(|n| {
                            n.label.as_deref() == Some(caption.as_str())
                                || n.value.as_deref() == Some(caption.as_str())
                        }),
                        "{history} {name} missing {caption}"
                    );
                }
                assert!(
                    (bounds("skin-preview-history-box").width - content_w).abs() < 1.5,
                    "history does not fill the column"
                );
                assert!(bounds("skin-preview-display-box").width <= display_logical[0] + 0.5);
            }
        }
    }

    #[test]
    fn both_surfaces_edit_their_own_pane_without_switching() {
        let (ui, _) = fixture();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let id = "nanatype.halo";
        crate::ui::prepare_skin_preview(ui, &registry, id, false).unwrap();
        let doc_id = DocumentId::new(8).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || view(ui, signal(None)))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 900, 2400).unwrap();
        session.flush().unwrap();
        let dump = session.accessibility_dump();
        let display = ui.now_t("windows-display");
        let history_label = ui.now_t("windows-history");
        assert!(
            dump.iter().all(|n| {
                n.role != "button"
                    || !matches!(
                        n.label.as_deref(),
                        Some(label) if label == display || label == history_label
                    )
            }),
            "the surfaces are not a switch"
        );
        for key in [
            "skin-edit-size-display",
            "skin-edit-size-history",
            "skin-edit-font-display",
            "skin-edit-font-history",
        ] {
            assert!(
                dump.iter()
                    .any(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key))),
                "{key}"
            );
        }
        assert!(
            dump.iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("skin-preview-display"))
            }),
            "display render is shown"
        );
        let has = |key: &str| {
            let label = ui.now_t(key);
            dump.iter()
                .any(|n| n.label.as_deref() == Some(label.as_str()))
        };
        for key in [
            "skin-edit-long-name",
            "skin-edit-history-viewer-name",
            "skin-edit-history-fan-name",
            "skin-edit-history-captain-name",
            "history-role-host",
            "history-role-viewer",
        ] {
            assert!(has(key), "{key} is shown");
        }
        commit_size(&mut session, "skin-edit-size-history", "42");
        let edited = draft(ui, id);
        assert_eq!(edited.history.size, "42");
        assert_eq!(edited.display.size, "");
        commit_size(&mut session, "skin-edit-size-display", "36");
        let edited = draft(ui, id);
        assert_eq!(edited.display.size, "36");
        assert_eq!(edited.history.size, "42");
    }

    #[test]
    fn minimum_history_keeps_room_for_messages_and_restores_its_title_when_enlarged() {
        let (ui, _) = fixture();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let base = registry.load("nanatype.celestial").unwrap().skin;
        let edited = load_draft(
            &ui.chrome.settings.get_untracked(),
            "nanatype.celestial",
            ui,
        );
        let doc_id = DocumentId::new(3).unwrap();
        let mut doc = RuntimeDocument::new(doc_id);
        doc.context_mut()
            .mount_view_root(doc_id, move || {
                crate::ui::preview::sample_history(*ui, &base, "nanatype.celestial", &edited)
                    .unwrap()
                    .0
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 160, 96).unwrap();
        session.flush().unwrap();
        let nodes = session.accessibility_dump();
        assert!(!nodes.iter().any(|n| n.label.as_deref() == Some("HISTORY")));
        for node in &nodes {
            if node.label.as_ref().is_some_and(|s| !s.is_empty()) {
                assert!(
                    node.bounds.x >= -1.0 && node.bounds.x + node.bounds.width <= 161.0,
                    "minimum history overflows: {:?}",
                    node
                );
            }
        }
        session.set_viewport(300, 560, 1.0).unwrap();
        session.flush().unwrap();
        assert!(
            session
                .accessibility_dump()
                .iter()
                .any(|n| n.label.as_deref() == Some("HISTORY"))
        );
    }

    #[test]
    fn an_unsaved_skin_preview_starts_from_the_windows_sizes() {
        let (ui, base) = fixture();
        let mut settings = (*ui.chrome.settings.get_untracked()).clone();
        settings.overlays.display.size = Some([900.0, 240.0]);
        settings.overlays.history.size = Some([300.0, 560.0]);
        let d = load_draft(&settings, "other.skin", ui);
        assert_eq!(
            d.display
                .parse_size(crate::ui::preview::default_size(&base, false))
                .unwrap(),
            settings.overlays.display.size
        );
        assert_eq!(
            d.history
                .parse_size(crate::ui::preview::default_size(&base, true))
                .unwrap(),
            settings.overlays.history.size
        );
    }
}
