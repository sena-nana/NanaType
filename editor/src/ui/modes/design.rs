//! The design workspace: the curated Visual Object Tree (Dialogue, History,
//! Global, Extended Config), 4-type Decor Add menu, Preset Shader/Material
//! Filter Library, Visual Params/Presets, the live canvas, and the inspector.
use crate::canvas;
use crate::msg::{FileTarget, Msg};
use crate::session::Action;
use crate::ui::controls::hint;
use crate::ui::kit::{self, gap};
use crate::ui::shell::{self, panel_header, tool};
use crate::ui::{Ui, canvas_controls, preview_panel, properties, schema};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, collapse, disclosure_toggle, dynamic, node_ref, signal,
    watch_effect, widget,
};
use nana_ui::runtime::{
    ActionMenu, ActionMenuItem, Activate, Button, IconButton, PopoverClosed, PopoverToggled,
    ScrollAxes, ScrollView, Select, SelectChanged, SelectOption, Stack, TextChanged, Toolbar,
    TreeSelectionRequested, TreeView,
};
use nana_ui_core::{
    AlignSpec, ControlSize, JustifySpec, LengthSpec, SemanticColorRole, SplitAxis, SplitPaneModel,
    TreeNode,
};
use nanatype_theme::{
    DecorLayer, MANIFEST, MotifPreset, PackageCapability, ParamSpec, ParamType, ShaderTarget,
    TomlTable,
    editor::{
        self, AssetKind, DecorPresetKind, PRESET_EFFECTS, PRESET_MATERIALS, ParamValue,
        PropertyValue as Value,
    },
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The source under the canvas when split: default, least and most height.
const SOURCE_H: f32 = 320.0;
const SOURCE_LIMITS: (f32, f32) = (140.0, 900.0);
/// The canvas strip's selects.
const SURFACE_W: f32 = 120.0;
const SCENARIO_W: f32 = 136.0;
const PRESET_W: f32 = 160.0;
const MOTION_W: f32 = 128.0;
const ZOOM_W: f32 = 96.0;
/// The label beside the layout layer's select.
const TARGET_LABEL_W: f32 = 56.0;
/// The parameter test values under the layers, before they scroll.
const PARAMS_MAX_H: f32 = 240.0;

const SEP: &str = "/";
const GROUP_GLOBAL: &str = "__group:global";
const GROUP_EXTENDED: &str = "__group:extended";

const MOTIF_ITEMS: [(MotifPreset, &str); 16] = [
    (MotifPreset::Rose, "pkgedit-motif-rose"),
    (MotifPreset::Moon, "pkgedit-motif-moon"),
    (MotifPreset::Leaf, "pkgedit-motif-leaf"),
    (MotifPreset::Jellyfish, "pkgedit-motif-jellyfish"),
    (MotifPreset::Lantern, "pkgedit-motif-lantern"),
    (MotifPreset::CitrusSlice, "pkgedit-motif-citrus-slice"),
    (MotifPreset::Orbit, "pkgedit-motif-orbit"),
    (MotifPreset::Sparkle, "pkgedit-motif-sparkle"),
    (MotifPreset::Blossom, "pkgedit-motif-blossom"),
    (MotifPreset::Petal, "pkgedit-motif-petal"),
    (MotifPreset::Flourish, "pkgedit-motif-flourish"),
    (MotifPreset::Rays, "pkgedit-motif-rays"),
    (MotifPreset::Halftone, "pkgedit-motif-halftone"),
    (MotifPreset::Fold, "pkgedit-motif-fold"),
    (MotifPreset::Circuit, "pkgedit-motif-circuit"),
    (MotifPreset::Paper, "pkgedit-motif-paper"),
];

fn tr(ui: Ui, key: &str) -> String {
    let v = ui.now_t(key);
    if v == key {
        schema::fallback_t(key).unwrap_or(key).to_owned()
    } else {
        v
    }
}

/// The canvas part a layer path draws, if any: `dialogue` is `dialogue`,
/// `dialogue/tail` is `tail`, `dialogue/nameplate` is `nameplate`,
/// `dialogue/decor/2` is `decor.2`.
pub fn part_of(path: &[String]) -> Option<String> {
    match path {
        [root] if root == "dialogue" => Some("dialogue".into()),
        [root, part]
            if root == "dialogue"
                && matches!(part.as_str(), "nameplate" | "portrait" | "continue" | "tail") =>
        {
            Some(part.clone())
        }
        [root, decor, index] if root == "dialogue" && decor == "decor" => {
            index.parse::<usize>().ok().map(|i| format!("decor.{i}"))
        }
        _ => None,
    }
}

/// The layer path that declares a canvas part.
pub fn path_of(part: &str) -> Option<Vec<String>> {
    if part == "dialogue" {
        return Some(vec!["dialogue".into()]);
    }
    if let Some(index) = part.strip_prefix("decor.") {
        return Some(vec!["dialogue".into(), "decor".into(), index.into()]);
    }
    matches!(part, "nameplate" | "portrait" | "continue" | "tail")
        .then(|| vec!["dialogue".into(), part.into()])
}

fn layer_label(ui: Ui, key: &str, developer: bool) -> String {
    let message = match key {
        "dialogue" => "pkgedit-layer-dialogue",
        "box" => "pkgedit-layer-box",
        "tail" => "pkgedit-layer-tail",
        "nameplate" => "pkgedit-layer-nameplate",
        "portrait" => "pkgedit-layer-portrait",
        "continue" => "pkgedit-layer-continue",
        "reveal" => "pkgedit-layer-reveal",
        "reply" => "pkgedit-layer-reply",
        "sweep" => "pkgedit-layer-sweep",
        "text" => "pkgedit-layer-text",
        "decor" => "pkgedit-layer-decor",
        "history" => "pkgedit-layer-history",
        "panel" => "pkgedit-opt-panel",
        "title" => "pkgedit-opt-title",
        "avatar" => "pkgedit-sec-avatar",
        "name_plate" => "pkgedit-opt-name-plate",
        "event" => "pkgedit-opt-event",
        "separator" => "pkgedit-opt-separator",
        "recede" => "pkgedit-opt-recede",
        "chrome" => "pkgedit-layer-chrome",
        "effects" => "pkgedit-layer-effects",
        "fonts" => "pkgedit-layer-fonts",
        "materials" => "pkgedit-layer-materials",
        "mention" => "pkgedit-layer-mention",
        "params" => "pkgedit-layer-params",
        "param_groups" => "pkgedit-layer-param_groups",
        "presets" => "pkgedit-layer-presets",
        "param_checks" => "pkgedit-layer-param_checks",
        "shaders" => "pkgedit-layer-shaders",
        "sounds" => "pkgedit-layer-sounds",
        "responsive" => "pkgedit-layer-responsive",
        "pipelines" => "pkgedit-layer-pipelines",
        "frame" => "pkgedit-layer-frame",
        _ => return key.to_owned(),
    };
    let title = tr(ui, message);
    if developer {
        format!("{title} · {key}")
    } else {
        title
    }
}

fn layer_icon(key: &str) -> nana_ui::runtime::Icon {
    match key {
        "dialogue" | "box" => ti::MESSAGE,
        "tail" => ti::MESSAGE_CIRCLE,
        "nameplate" | "name_plate" => ti::TAG,
        "portrait" | "avatar" => ti::USER_CIRCLE,
        "continue" => ti::PLAYER_PLAY,
        "text" => ti::LETTER_T,
        "decor" => ti::SPARKLES,
        "reveal" | "sweep" => ti::WAND,
        "reply" => ti::QUOTE,
        "history" | "panel" => ti::HISTORY,
        "fonts" => ti::TYPOGRAPHY,
        "materials" => ti::TEXTURE,
        "shaders" | "effects" => ti::WAND,
        "params" | "param_groups" | "presets" | "param_checks" => ti::ADJUSTMENTS,
        "sounds" => ti::MUSIC,
        "responsive" => ti::DEVICE_MOBILE,
        "pipelines" => ti::TRANSITION_RIGHT,
        "mention" => ti::AT,
        _ => ti::SQUARE,
    }
}

fn is_modified(local: &TomlTable, path: &[String]) -> bool {
    !path.is_empty() && editor::value_at(local, path).is_some()
}

fn mark_modified(label: String, modified: bool) -> String {
    if modified {
        format!("{label} ●")
    } else {
        label
    }
}

fn decor_children(
    ui: Ui,
    base_path: &[String],
    table: &TomlTable,
    local: &TomlTable,
) -> Vec<TreeNode<Arc<str>>> {
    let Some(Value::Array(items)) = editor::value_at(table, base_path) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let t = item.as_table()?;
            let mut child = base_path.to_vec();
            child.push(i.to_string());
            let icon = if t.get("image").and_then(Value::as_str).is_some() {
                ti::PHOTO
            } else if t.get("motif").is_some() {
                ti::SPARKLES
            } else if t
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                ti::LETTER_T
            } else {
                ti::SQUARE
            };
            let name = ["text", "motif", "image"]
                .iter()
                .find_map(|k| t.get(*k).and_then(Value::as_str))
                .filter(|s| !s.is_empty())
                .map(|s| s.rsplit('/').next().unwrap_or(s).to_owned())
                .unwrap_or_else(|| tr(ui, "pkgedit-decor-add-shape"));
            let layer_tag = if t.get("layer").and_then(Value::as_str) == Some("below") {
                "↓"
            } else {
                "↑"
            };
            let label = mark_modified(
                format!("{} · {name} [{layer_tag}]", i + 1),
                is_modified(local, &child),
            );
            Some(TreeNode::leaf(Arc::<str>::from(child.join(SEP)), label).icon(icon))
        })
        .collect()
}

fn table_subnodes(
    ui: Ui,
    path: &[String],
    table: &TomlTable,
    local: &TomlTable,
    selected: &[String],
    developer: bool,
) -> Vec<TreeNode<Arc<str>>> {
    let Some(Value::Table(tbl)) = editor::value_at(table, path) else {
        return Vec::new();
    };
    let mut keys = tbl.keys().collect::<Vec<_>>();
    keys.sort();
    keys.into_iter()
        .filter_map(|key| {
            let mut child = path.to_vec();
            child.push(key.clone());
            let val = tbl.get(key.as_str())?;
            let id = Arc::<str>::from(child.join(SEP));
            let label = mark_modified(
                layer_label(ui, key, developer),
                is_modified(local, &child),
            );
            let icon = layer_icon(key);
            match val {
                Value::Table(sub) if !sub.contains_key("param") => {
                    let sub_children = if key == "decor" {
                        decor_children(ui, &child, table, local)
                    } else {
                        table_subnodes(ui, &child, table, local, selected, developer)
                    };
                    if sub_children.is_empty() {
                        Some(TreeNode::leaf(id, label).icon(icon))
                    } else {
                        let expanded = selected.starts_with(&child);
                        Some(TreeNode::branch(id, label, expanded, sub_children).icon(icon))
                    }
                }
                Value::Array(items)
                    if !items.is_empty() && items.iter().all(|v| matches!(v, Value::Table(_))) =>
                {
                    let sub_children = if key == "decor" {
                        decor_children(ui, &child, table, local)
                    } else {
                        items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| {
                                let mut c = child.clone();
                                c.push(i.to_string());
                                let item_label = item
                                    .as_table()
                                    .and_then(|t| {
                                        ["id", "name", "text", "image"]
                                            .iter()
                                            .find_map(|k| t.get(*k).and_then(Value::as_str))
                                    })
                                    .map(|n| format!("{} · {n}", i + 1))
                                    .unwrap_or_else(|| (i + 1).to_string());
                                let sub = table_subnodes(ui, &c, table, local, selected, developer);
                                let cid = Arc::<str>::from(c.join(SEP));
                                if sub.is_empty() {
                                    TreeNode::leaf(cid, item_label).icon(icon)
                                } else {
                                    TreeNode::branch(cid, item_label, selected.starts_with(&c), sub)
                                        .icon(icon)
                                }
                            })
                            .collect()
                    };
                    let expanded = selected.starts_with(&child) || key == "decor";
                    Some(TreeNode::branch(id, label, expanded, sub_children).icon(icon))
                }
                _ => None,
            }
        })
        .collect()
}

fn leaf_or_table_node(
    ui: Ui,
    path: Vec<String>,
    table: &TomlTable,
    local: &TomlTable,
    selected: &[String],
    developer: bool,
    force_children: Option<Vec<TreeNode<Arc<str>>>>,
) -> Option<TreeNode<Arc<str>>> {
    let key = path.last()?.as_str();
    if force_children.is_none() && editor::value_at(table, &path).is_none() {
        return None;
    }
    let id = Arc::<str>::from(path.join(SEP));
    let label = mark_modified(layer_label(ui, key, developer), is_modified(local, &path));
    let icon = layer_icon(key);
    let children = force_children.unwrap_or_else(|| {
        if key == "decor" {
            decor_children(ui, &path, table, local)
        } else {
            table_subnodes(ui, &path, table, local, selected, developer)
        }
    });
    Some(if children.is_empty() {
        TreeNode::leaf(id, label).icon(icon)
    } else {
        let expanded = selected.starts_with(&path) || key == "decor";
        TreeNode::branch(id, label, expanded, children).icon(icon)
    })
}

/// Curated Visual Object Tree:
/// - 展示框 / Dialogue
/// - 历史记录 / History
/// - 全局视觉 / Global
/// - 扩展配置 / Extended Config (collapsible)
fn visual_object_tree(
    ui: Ui,
    table: &TomlTable,
    local: &TomlTable,
    selected: &[String],
    developer: bool,
) -> Vec<TreeNode<Arc<str>>> {
    let mut roots = Vec::new();

    // 1. Dialogue group
    let dialogue_order = [
        "box",
        "tail",
        "text",
        "nameplate",
        "portrait",
        "continue",
        "reveal",
        "reply",
        "sweep",
        "decor",
        "responsive",
    ];
    let mut dialogue_children = Vec::new();
    for key in dialogue_order {
        let p = vec!["dialogue".into(), key.into()];
        if key == "decor" {
            let children = decor_children(ui, &p, table, local);
            let label = mark_modified(layer_label(ui, key, developer), is_modified(local, &p));
            dialogue_children.push(if children.is_empty() {
                TreeNode::leaf(Arc::from(p.join(SEP)), label).icon(layer_icon(key))
            } else {
                TreeNode::branch(Arc::from(p.join(SEP)), label, true, children)
                    .icon(layer_icon(key))
            });
        } else if key == "tail" {
            // Show tail entry even when not yet enabled so artists can enable it from Inspector
            let label = mark_modified(layer_label(ui, key, developer), is_modified(local, &p));
            dialogue_children
                .push(TreeNode::leaf(Arc::from(p.join(SEP)), label).icon(layer_icon(key)));
        } else if let Some(node) = leaf_or_table_node(ui, p, table, local, selected, developer, None)
        {
            dialogue_children.push(node);
        }
    }
    let dialogue_label = mark_modified(
        if developer {
            format!("{} · dialogue", tr(ui, "pkgedit-tree-dialogue"))
        } else {
            tr(ui, "pkgedit-tree-dialogue")
        },
        is_modified(local, &["dialogue".into()]),
    );
    roots.push(
        TreeNode::branch(
            Arc::from("dialogue"),
            dialogue_label,
            true,
            dialogue_children,
        )
        .icon(ti::MESSAGE),
    );

    // 2. History group
    let history_order = [
        "panel",
        "title",
        "avatar",
        "name_plate",
        "event",
        "separator",
        "recede",
        "reply",
        "decor",
    ];
    let mut history_children = Vec::new();
    for key in history_order {
        let p = vec!["history".into(), key.into()];
        if let Some(node) = leaf_or_table_node(ui, p, table, local, selected, developer, None) {
            history_children.push(node);
        }
    }
    let history_label = mark_modified(
        if developer {
            format!("{} · history", tr(ui, "pkgedit-tree-history"))
        } else {
            tr(ui, "pkgedit-tree-history")
        },
        is_modified(local, &["history".into()]),
    );
    roots.push(
        TreeNode::branch(
            Arc::from("history"),
            history_label,
            selected.first().is_some_and(|s| s == "history"),
            history_children,
        )
        .icon(ti::HISTORY),
    );

    // 3. Global visual group
    let global_order = ["chrome", "fonts", "mention", "effects"];
    let mut global_children = Vec::new();
    for key in global_order {
        let p = vec![key.into()];
        if let Some(node) = leaf_or_table_node(ui, p, table, local, selected, developer, None) {
            global_children.push(node);
        }
    }
    roots.push(
        TreeNode::branch(
            Arc::from(GROUP_GLOBAL),
            tr(ui, "pkgedit-tree-global"),
            true,
            global_children,
        )
        .icon(ti::PALETTE),
    );

    // 4. Extended config group
    let ext_order: &[&str] = if developer {
        &[
            "params",
            "param_groups",
            "presets",
            "param_checks",
            "shaders",
            "materials",
            "pipelines",
            "sounds",
        ]
    } else {
        &["params", "presets", "shaders", "materials", "sounds"]
    };
    let mut ext_children = Vec::new();
    for key in ext_order {
        let p = vec![(*key).into()];
        let present_locally = is_modified(local, &p);
        let present_effectively = editor::value_at(table, &p).is_some_and(|v| match v {
            Value::Table(t) => !t.is_empty(),
            Value::Array(a) => !a.is_empty(),
            _ => true,
        });
        if (*key == "sounds" || !developer) && !present_locally && !present_effectively {
            continue;
        }
        if let Some(node) = leaf_or_table_node(ui, p, table, local, selected, developer, None) {
            ext_children.push(node);
        }
    }
    if developer {
        let known = [
            "meta",
            "dialogue",
            "history",
            "chrome",
            "fonts",
            "mention",
            "effects",
            "params",
            "param_groups",
            "presets",
            "param_checks",
            "shaders",
            "materials",
            "pipelines",
            "sounds",
        ];
        for key in table.keys() {
            if !known.contains(&key.as_str())
                && let Some(node) =
                    leaf_or_table_node(ui, vec![key.clone()], table, local, selected, developer, None)
            {
                ext_children.push(node);
            }
        }
    }
    let ext_selected = selected.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "params"
                | "param_groups"
                | "presets"
                | "param_checks"
                | "shaders"
                | "materials"
                | "pipelines"
                | "sounds"
        )
    });
    if !ext_children.is_empty() || developer {
        roots.push(
            TreeNode::branch(
                Arc::from(GROUP_EXTENDED),
                tr(ui, "pkgedit-tree-extended"),
                ext_selected,
                ext_children,
            )
            .icon(ti::ADJUSTMENTS),
        );
    }

    roots
}

/// Select a layer: the inspector follows, the preview surface switches between
/// Display & History, the canvas selects the part it draws, and a split source
/// scrolls to its table.
pub fn select(ui: Ui, path: Vec<String>) -> Option<Msg> {
    let proj = ui.proj();
    if path.len() == 1 && path[0] == GROUP_GLOBAL {
        return select(ui, vec!["chrome".into()]);
    }
    if path.len() == 1 && path[0] == GROUP_EXTENDED {
        return None;
    }
    if path.first().map(String::as_str) == Some("dialogue") {
        proj.package_editor_surface
            .set(super::super::preview::Surface::Display);
    } else if path.first().map(String::as_str) == Some("history") {
        proj.package_editor_surface
            .set(super::super::preview::Surface::History);
    }
    proj.properties_file.set(MANIFEST.into());
    proj.properties_path.set(path.clone());
    proj.canvas_selection.set(part_of(&path));
    if !proj.split_source.get_untracked() {
        return None;
    }
    let text = proj
        .package_editor
        .with_untracked(|v| v.as_ref().and_then(|v| v.documents.get(MANIFEST).cloned()))?;
    let (start, _) = properties::table_range(&text, &path)?;
    let (line, column) = nanatype_theme::editor::line_column(&text, start);
    Some(Msg::PackageEditor(Action::Reveal(
        nanatype_theme::editor::SourceDiagnostic {
            path: MANIFEST.into(),
            offset: start,
            len: 0,
            line,
            column,
            level: nanatype_theme::editor::Level::Warning,
            message: String::new(),
        },
    )))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddDrawer {
    None,
    Image,
    Motif,
    Text,
}

fn active_decor_index(ui: Ui) -> Option<usize> {
    ui.proj().canvas_selection.with(|s| {
        s.as_deref()
            .and_then(|s| s.strip_prefix("decor."))
            .and_then(|s| s.parse::<usize>().ok())
    })
}

fn current_decor_layer(ui: Ui, index: usize) -> DecorLayer {
    let proj = ui.proj();
    let Some(view) = proj.package_editor.get_untracked() else {
        return DecorLayer::Above;
    };
    let Some(skin) = &view.report.skin else {
        return DecorLayer::Above;
    };
    let size = canvas::logical_canvas_size(proj, skin);
    let resolved = nanatype_theme::layout_dialogue(skin, size);
    resolved
        .dialogue
        .decor
        .get(index)
        .map_or(DecorLayer::Above, |d| d.layer)
}

/// Decoration operations on the selected part, plus 4-type `ActionMenu` add.
fn decor_tools(ui: Ui, drawer: Signal<AddDrawer>) -> AnyView {
    let proj = ui.proj();
    let menu_open = signal(false);
    let add_menu = widget(
        ActionMenu::new()
            .trigger("+")
            .accessible_name(ui.now_t("pkgedit-add-decor")),
    )
    .key("editor-layer-add")
    .bind(move |m: &mut ActionMenu| m.popover.open = menu_open.get())
    .on(move |e: &PopoverToggled| menu_open.set(e.open))
    .on(move |_: &PopoverClosed| menu_open.set(false))
    .children((
        widget(ActionMenuItem::new(tr(ui, "pkgedit-decor-add-image")))
            .key("editor-decor-add-image")
            .on(move |_: &Activate| {
                menu_open.set(false);
                drawer.set(AddDrawer::Image);
            }),
        widget(ActionMenuItem::new(tr(ui, "pkgedit-decor-add-motif")))
            .key("editor-decor-add-motif")
            .on(move |_: &Activate| {
                menu_open.set(false);
                drawer.set(AddDrawer::Motif);
            }),
        widget(ActionMenuItem::new(tr(ui, "pkgedit-decor-add-text")))
            .key("editor-decor-add-text")
            .on(move |_: &Activate| {
                menu_open.set(false);
                drawer.set(AddDrawer::Text);
            }),
        widget(ActionMenuItem::new(tr(ui, "pkgedit-decor-add-shape")))
            .key("editor-decor-add-shape")
            .on_cx(move |_, _: &Activate, cx| {
                menu_open.set(false);
                drawer.set(AddDrawer::None);
                cx.dispatch_program_all(Msg::PackageEditor(Action::AddDecorPreset {
                    target: proj.canvas_target.get_untracked(),
                    preset: DecorPresetKind::Shape,
                }));
            }),
    ));

    let op = move |icon, label: &str, operation: &'static str| {
        widget(tool(icon, ui.now_t(label)))
            .key(format!("editor-layer-{operation}"))
            .bind(move |b: &mut IconButton| b.disabled = active_decor_index(ui).is_none())
            .on_cx(move |_, _: &Activate, cx| {
                let element = proj.canvas_selection.get_untracked().unwrap_or_default();
                cx.dispatch_program_all(Msg::PackageEditor(Action::CanvasList {
                    element,
                    operation: operation.into(),
                    target: proj.canvas_target.get_untracked(),
                }))
            })
            .into_any()
    };

    let toggle_layer = widget(tool(ti::STACK_2, tr(ui, "pkgedit-decor-toggle-layer")))
        .key("editor-layer-toggle")
        .bind(move |b: &mut IconButton| b.disabled = active_decor_index(ui).is_none())
        .on_cx(move |_, _: &Activate, cx| {
            let Some(index) = active_decor_index(ui) else {
                return;
            };
            let current = current_decor_layer(ui, index);
            let next = match current {
                DecorLayer::Above => DecorLayer::Below,
                DecorLayer::Below => DecorLayer::Above,
            };
            cx.dispatch_program_all(Msg::PackageEditor(Action::SetDecorLayer {
                target: proj.canvas_target.get_untracked(),
                index,
                layer: next,
            }));
        });

    widget(
        Stack::row(0.)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center),
    )
    .children((
        add_menu,
        op(ti::COPY, "pkgedit-duplicate", "duplicate"),
        op(ti::ARROW_UP, "pkgedit-layer-up", "up"),
        op(ti::ARROW_DOWN, "pkgedit-layer-down", "down"),
        toggle_layer,
        op(ti::TRASH, "pkgedit-remove", "remove"),
    ))
    .into_any()
}

fn decor_add_drawer(ui: Ui, drawer: Signal<AddDrawer>) -> AnyView {
    let proj = ui.proj();
    let custom_text = signal(String::from("★"));
    dynamic(
        move || drawer.get(),
        move |kind| match kind {
            AddDrawer::None => widget(Stack::column(0.)).into_any(),
            AddDrawer::Motif => {
                let buttons = MOTIF_ITEMS
                    .iter()
                    .map(|&(motif, key)| {
                        widget(
                            Button::new(tr(ui, key))
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            drawer.set(AddDrawer::None);
                            cx.dispatch_program_all(Msg::PackageEditor(Action::AddDecorPreset {
                                target: proj.canvas_target.get_untracked(),
                                preset: DecorPresetKind::Motif { motif },
                            }));
                        })
                        .into_any()
                    })
                    .collect::<Vec<_>>();
                widget(
                    kit::panel()
                        .gap_step(gap::step::TIGHT)
                        .padding_xy(gap::CONTROL, gap::TIGHT),
                )
                .key("editor-decor-motif-picker")
                .children((
                    widget(
                        Stack::row(0.)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Caption.text(tr(ui, "pkgedit-decor-add-motif"))),
                        kit::spacer(),
                        widget(tool(ti::X, ui.now_t("common-cancel")))
                            .on(move |_: &Activate| drawer.set(AddDrawer::None)),
                    )),
                    widget(
                        Stack::row(0.)
                            .gap_step(gap::step::HAIR)
                            .wrap(true)
                            .width(LengthSpec::Fill),
                    )
                    .children(buttons),
                ))
                .into_any()
            }
            AddDrawer::Image => {
                let images = proj
                    .package_editor
                    .with_untracked(|v| {
                        v.as_ref()
                            .map(|v| {
                                v.files
                                    .iter()
                                    .filter(|f| {
                                        f.kind == AssetKind::Image && f.dependency.is_none()
                                    })
                                    .map(|f| f.path.clone())
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    });
                let btns = images
                    .into_iter()
                    .map(|path| {
                        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                        widget(
                            Button::new(name)
                                .icon(ti::PHOTO)
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            drawer.set(AddDrawer::None);
                            cx.dispatch_program_all(Msg::PackageEditor(Action::AddDecorPreset {
                                target: proj.canvas_target.get_untracked(),
                                preset: DecorPresetKind::Image {
                                    path: path.clone(),
                                    size: [96., 96.],
                                },
                            }));
                        })
                        .into_any()
                    })
                    .collect::<Vec<_>>();
                widget(
                    kit::panel()
                        .gap_step(gap::step::TIGHT)
                        .padding_xy(gap::CONTROL, gap::TIGHT),
                )
                .key("editor-decor-image-picker")
                .children((
                    widget(
                        Stack::row(0.)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Caption.text(tr(ui, "pkgedit-decor-pick-image"))),
                        kit::spacer(),
                        widget(tool(ti::X, ui.now_t("common-cancel")))
                            .on(move |_: &Activate| drawer.set(AddDrawer::None)),
                    )),
                    if btns.is_empty() {
                        hint(ui.now_t("pkgedit-preview-none"))
                    } else {
                        widget(
                            Stack::row(0.)
                                .gap_step(gap::step::HAIR)
                                .wrap(true)
                                .width(LengthSpec::Fill),
                        )
                        .children(btns)
                        .into_any()
                    },
                    widget(
                        Button::new(ui.now_t("pkgedit-import"))
                            .icon(ti::UPLOAD)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .on_cx(move |_, _: &Activate, cx| {
                        drawer.set(AddDrawer::None);
                        cx.dispatch_program_all(Msg::PickFile(FileTarget::ImportProjectAsset));
                    }),
                ))
                .into_any()
            }
            AddDrawer::Text => {
                let symbols = ["★", "✦", "❖", "♡", "♪", "✿"]
                    .into_iter()
                    .map(|sym| {
                        widget(
                            Button::new(sym)
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            drawer.set(AddDrawer::None);
                            cx.dispatch_program_all(Msg::PackageEditor(Action::AddDecorPreset {
                                target: proj.canvas_target.get_untracked(),
                                preset: DecorPresetKind::Text {
                                    text: sym.to_owned(),
                                },
                            }));
                        })
                        .into_any()
                    })
                    .collect::<Vec<_>>();
                widget(
                    kit::panel()
                        .gap_step(gap::step::TIGHT)
                        .padding_xy(gap::CONTROL, gap::TIGHT),
                )
                .key("editor-decor-text-picker")
                .children((
                    widget(
                        Stack::row(0.)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Caption.text(tr(ui, "pkgedit-decor-text-prompt"))),
                        kit::spacer(),
                        widget(tool(ti::X, ui.now_t("common-cancel")))
                            .on(move |_: &Activate| drawer.set(AddDrawer::None)),
                    )),
                    widget(
                        Stack::row(0.)
                            .gap_step(gap::step::HAIR)
                            .wrap(true)
                            .width(LengthSpec::Fill),
                    )
                    .children(symbols),
                    widget(
                        Stack::row(0.)
                            .gap_step(gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(
                            Stack::row(0.)
                                .grow(1.)
                                .shrink(1.)
                                .min_width(LengthSpec::Px(0.)),
                        )
                        .children(
                            widget(
                                kit::text_input(custom_text.get_untracked())
                                    .label(tr(ui, "pkgedit-decor-text-prompt"))
                                    .size(ControlSize::Small),
                            )
                            .on(move |e: &TextChanged| {
                                let trimmed: String = e.value.chars().take(8).collect();
                                custom_text.set(trimmed);
                            }),
                        ),
                        widget(
                            Button::new(tr(ui, "pkgedit-ext-apply"))
                                .kind(ButtonKind::Primary)
                                .size(ControlSize::Small),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            let text = custom_text.get_untracked();
                            if !text.trim().is_empty() {
                                drawer.set(AddDrawer::None);
                                cx.dispatch_program_all(Msg::PackageEditor(
                                    Action::AddDecorPreset {
                                        target: proj.canvas_target.get_untracked(),
                                        preset: DecorPresetKind::Text { text },
                                    },
                                ));
                            }
                        }),
                    )),
                ))
                .into_any()
            }
        },
    )
    .into_any()
}

fn fx_label_key(id: &str) -> &'static str {
    match id {
        "sparkle_particles" => "pkgedit-fx-sparkle-particles",
        "breathing_glow" => "pkgedit-fx-breathing-glow",
        "scanline_crt" => "pkgedit-fx-scanline-crt",
        "hologram_shimmer" => "pkgedit-fx-hologram-shimmer",
        "sakura_drift" => "pkgedit-fx-sakura-drift",
        "soft_vignette" => "pkgedit-fx-soft-vignette",
        "neon_pulse" => "pkgedit-fx-neon-pulse",
        _ => "pkgedit-ext-shaders",
    }
}

fn mat_label_key(id: &str) -> &'static str {
    match id {
        "paper_grain" => "pkgedit-mat-paper-grain",
        "frosted_grain" => "pkgedit-mat-frosted-grain",
        "foil_sheen" => "pkgedit-mat-foil-sheen",
        "pencil_tooth" => "pkgedit-mat-pencil-tooth",
        "metallic_ink" => "pkgedit-mat-metallic-ink",
        "ink_dissolve" => "pkgedit-mat-ink-dissolve",
        "scan_reveal" => "pkgedit-mat-scan-reveal",
        _ => "pkgedit-ext-materials",
    }
}

/// Visual Preset Shader/Material Filter Library + User Params/Presets editor
/// rendered inside the collapsible Extended Config section.
fn extended_config_section(ui: Ui, open: Signal<bool>) -> AnyView {
    let proj = ui.proj();
    let shader_target = signal(ShaderTarget::Background);
    let material_target = signal(String::from("dialogue.box"));
    let new_param_id = signal(String::new());
    let new_param_type = signal(String::from("color"));
    let new_param_default = signal(String::from("#7c6cf0"));
    let preset_id = signal(String::new());
    let preset_name = signal(String::new());

    let content = move || {
        // 1. Preset Shader Effects
        let fx_target_select = widget(
            Select::new(Some("background"))
                .options(vec![
                    SelectOption::new("background", tr(ui, "pkgedit-field-background")),
                    SelectOption::new("border", tr(ui, "pkgedit-role-border")),
                    SelectOption::new("artwork", "Artwork"),
                ])
                .size(ControlSize::Small),
        )
        .key("editor-ext-shader-target")
        .on(move |e: &SelectChanged| {
            shader_target.set(match e.value.as_ref() {
                "border" => ShaderTarget::Border,
                "artwork" => ShaderTarget::Artwork,
                _ => ShaderTarget::Background,
            });
        });

        let fx_rows = PRESET_EFFECTS
            .iter()
            .map(|spec| {
                let id = spec.id;
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::HAIR)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Stack::column(0.)
                            .grow(1.)
                            .shrink(1.)
                            .min_width(LengthSpec::Px(0.)),
                    )
                    .children((
                        widget(kit::Type::Caption.text(tr(ui, fx_label_key(id))).truncating()),
                        spec.static_fallback
                            .then(|| kit::tag(tr(ui, "pkgedit-ext-static-fallback"))),
                    )),
                    widget(
                        Button::new(tr(ui, "pkgedit-ext-apply"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key(format!("editor-ext-fx:{id}"))
                    .on_cx(move |_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::PackageEditor(Action::ApplyPresetEffect {
                            preset_id: id.into(),
                            target: shader_target.get_untracked(),
                        }));
                    }),
                ))
                .into_any()
            })
            .collect::<Vec<_>>();

        // 2. Preset Material Filters
        let mat_target_select = widget(
            Select::new(Some("dialogue.box"))
                .options(vec![
                    SelectOption::new("dialogue.box", tr(ui, "pkgedit-layer-box")),
                    SelectOption::new("dialogue.text", tr(ui, "pkgedit-layer-text")),
                    SelectOption::new("dialogue.nameplate", tr(ui, "pkgedit-layer-nameplate")),
                    SelectOption::new("dialogue.reveal", tr(ui, "pkgedit-layer-reveal")),
                    SelectOption::new("history", tr(ui, "pkgedit-layer-history")),
                ])
                .size(ControlSize::Small),
        )
        .key("editor-ext-material-target")
        .on(move |e: &SelectChanged| material_target.set(e.value.to_string()));

        let mat_rows = PRESET_MATERIALS
            .iter()
            .map(|spec| {
                let id = spec.id;
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::HAIR)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Stack::row(0.)
                            .grow(1.)
                            .shrink(1.)
                            .min_width(LengthSpec::Px(0.)),
                    )
                    .children(widget(
                        kit::Type::Caption.text(tr(ui, mat_label_key(id))).truncating(),
                    )),
                    widget(
                        Button::new(tr(ui, "pkgedit-ext-apply"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key(format!("editor-ext-mat:{id}"))
                    .on_cx(move |_, _: &Activate, cx| {
                        let apply_to_path = material_target
                            .get_untracked()
                            .split('.')
                            .map(str::to_owned)
                            .collect();
                        cx.dispatch_program_all(Msg::PackageEditor(Action::ApplyPresetMaterial {
                            preset_id: id.into(),
                            apply_to_path,
                        }));
                    }),
                ))
                .into_any()
            })
            .collect::<Vec<_>>();

        // 3. Visual User Params & Presets
        let add_param_row = widget(Stack::column(0.).gap_step(gap::step::HAIR)).children((
            widget(kit::Type::Caption.text(tr(ui, "pkgedit-ext-add-param"))),
            widget(
                kit::text_input("")
                    .placeholder(tr(ui, "pkgedit-ext-param-id"))
                    .label(tr(ui, "pkgedit-ext-param-id"))
                    .size(ControlSize::Small),
            )
            .key("editor-ext-param-id")
            .on(move |e: &TextChanged| new_param_id.set(e.value.to_string())),
            widget(
                Select::new(Some("color"))
                    .options(vec![
                        SelectOption::new("color", "Color"),
                        SelectOption::new("number", "Number"),
                        SelectOption::new("bool", "Bool"),
                        SelectOption::new("text", "Text"),
                    ])
                    .size(ControlSize::Small),
            )
            .key("editor-ext-param-type")
            .on(move |e: &SelectChanged| {
                let kind = e.value.to_string();
                let default_hint = match kind.as_str() {
                    "number" => "16",
                    "bool" => "true",
                    "text" => "text",
                    _ => "#7c6cf0",
                };
                new_param_type.set(kind);
                new_param_default.set(default_hint.into());
            }),
            widget(
                kit::text_input("#7c6cf0")
                    .placeholder(tr(ui, "pkgedit-ext-param-default"))
                    .label(tr(ui, "pkgedit-ext-param-default"))
                    .size(ControlSize::Small),
            )
            .key("editor-ext-param-default")
            .bind(move |input: &mut nana_ui::runtime::TextInput| {
                let val = new_param_default.get();
                if input.state.value.as_str() != val {
                    input.state = nana_ui::runtime::TextInputState::new(val);
                }
            })
            .on(move |e: &TextChanged| new_param_default.set(e.value.to_string())),
            widget(
                Button::new(tr(ui, "pkgedit-add-item"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("editor-ext-param-add-btn")
            .on_cx(move |_, _: &Activate, cx| {
                let id = new_param_id.get_untracked().trim().to_owned();
                if id.is_empty() {
                    return;
                }
                let kind_str = new_param_type.get_untracked();
                let raw_def = new_param_default.get_untracked();
                let mut spec = ParamSpec::default();
                match kind_str.as_str() {
                    "number" => {
                        spec.kind = ParamType::Number;
                        let n = raw_def.trim().parse::<f64>().unwrap_or(16.0);
                        spec.min = Some(0.0);
                        spec.max = Some(n.max(100.0));
                        spec.step = Some(1.0);
                        spec.default = Some(ParamValue::Number(n));
                    }
                    "bool" => {
                        spec.kind = ParamType::Bool;
                        let b = raw_def.trim().eq_ignore_ascii_case("true");
                        spec.default = Some(ParamValue::Bool(b));
                    }
                    "text" => {
                        spec.kind = ParamType::Text;
                        spec.default = Some(ParamValue::Text(raw_def));
                    }
                    _ => {
                        spec.kind = ParamType::Color;
                        spec.default = Some(ParamValue::Text(raw_def));
                    }
                }
                cx.dispatch_program_all(Msg::PackageEditor(Action::ApplyParam { id, spec }));
            }),
        ));

        let save_preset_row = widget(Stack::column(0.).gap_step(gap::step::HAIR)).children((
            widget(kit::Type::Caption.text(tr(ui, "pkgedit-ext-save-preset"))),
            widget(
                kit::text_input("")
                    .placeholder(tr(ui, "pkgedit-ext-preset-id"))
                    .label(tr(ui, "pkgedit-ext-preset-id"))
                    .size(ControlSize::Small),
            )
            .key("editor-ext-preset-id")
            .on(move |e: &TextChanged| preset_id.set(e.value.to_string())),
            widget(
                kit::text_input("")
                    .placeholder(tr(ui, "pkgedit-ext-preset-name"))
                    .label(tr(ui, "pkgedit-ext-preset-name"))
                    .size(ControlSize::Small),
            )
            .key("editor-ext-preset-name")
            .on(move |e: &TextChanged| preset_name.set(e.value.to_string())),
            widget(
                Button::new(tr(ui, "pkgedit-ext-save-preset"))
                    .icon(ti::DEVICE_FLOPPY)
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Small),
            )
            .key("editor-ext-preset-save-btn")
            .on_cx(move |_, _: &Activate, cx| {
                let id = preset_id.get_untracked().trim().to_owned();
                if id.is_empty() {
                    return;
                }
                let locale_tag = ui.locale.get_untracked().tag().to_owned();
                let label = preset_name.get_untracked();
                let mut name_map = BTreeMap::new();
                name_map.insert(
                    locale_tag,
                    if label.trim().is_empty() {
                        id.clone()
                    } else {
                        label
                    },
                );
                let values: BTreeMap<String, ParamValue> = proj
                    .package_editor
                    .with_untracked(|v| {
                        v.as_ref().and_then(|v| v.report.skin.as_ref()).map(|skin| {
                            let draft = super::super::preview::draft(
                                proj.preview_host,
                                &skin.meta.id,
                                Some(skin.dialogue.overscan),
                            );
                            draft
                                .params
                                .resolved(skin)
                                .into_iter()
                                .map(|(k, val)| (k, val.to_value()))
                                .collect()
                        })
                    })
                    .unwrap_or_default();
                cx.dispatch_program_all(Msg::PackageEditor(Action::ApplyPreset {
                    id,
                    name_map,
                    values,
                }));
            }),
        ));

        widget(
            Stack::column(0.)
                .gap_step(gap::step::CONTROL)
                .padding_xy(gap::CONTROL, gap::TIGHT),
        )
        .children((
            widget(kit::Type::Overline.text(tr(ui, "pkgedit-ext-shaders"))),
            fx_target_select,
            widget(Stack::column(0.).gap_step(gap::step::HAIR)).children(fx_rows),
            kit::rule(),
            widget(kit::Type::Overline.text(tr(ui, "pkgedit-ext-materials"))),
            mat_target_select,
            widget(Stack::column(0.).gap_step(gap::step::HAIR)).children(mat_rows),
            kit::rule(),
            widget(kit::Type::Overline.text(tr(ui, "pkgedit-ext-params"))),
            add_param_row,
            save_preset_row,
        ))
        .into_any()
    };

    widget(Stack::column(0.).width(LengthSpec::Fill))
        .children((
            widget(
                Stack::row(0.)
                    .padding_xy(gap::CONTROL, gap::HAIR)
                    .width(LengthSpec::Fill),
            )
            .children(
                disclosure_toggle(tr(ui, "pkgedit-tree-extended"), open)
                    .size(ControlSize::Small),
            )
            .key("editor-extended-toggle"),
            collapse(open, content()),
        ))
        .into_any()
}

pub fn side(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let add_drawer = signal(AddDrawer::None);
    let extended_open = signal(false);

    let tree = dynamic(
        move || {
            (
                proj.properties_path.get(),
                proj.view_mode.get(),
                proj.package_editor.with(|v| {
                    v.as_ref().map(|v| {
                        (
                            v.documents.get(MANIFEST).cloned(),
                            Arc::as_ptr(&v.properties) as usize,
                        )
                    })
                }),
            )
        },
        move |(selected, _, _)| {
            let Some(view) = proj.package_editor.get_untracked() else {
                return widget(Stack::column(0.)).into_any();
            };
            let (table, local) = match properties::effective(&view, MANIFEST) {
                Ok(v) => v,
                Err(e) => return hint(e),
            };
            let has_lua = view
                .metadata
                .as_ref()
                .is_some_and(|m| m.capabilities.contains(&PackageCapability::Lua));
            let developer = proj
                .view_mode
                .get_untracked()
                .unwrap_or_else(|| schema::effective_view_mode(proj.id, has_lua))
                == schema::ViewMode::Developer;
            let current = (!selected.is_empty()).then(|| selected.join(SEP));
            widget(
                TreeView::new(visual_object_tree(ui, &table, &local, selected, developer))
                    .selection(super::tree_selection(current.as_deref()))
                    .label(ui.now_t("pkgedit-layers")),
            )
            .key("editor-layers")
            .on_cx(move |tree, e: &TreeSelectionRequested, cx| {
                if let Some(id) = super::requested_row(tree, e) {
                    if id.as_ref() == GROUP_EXTENDED {
                        extended_open.set(true);
                        return;
                    }
                    let path = id.split(SEP).map(str::to_owned).collect::<Vec<_>>();
                    if let Some(msg) = select(ui, path) {
                        cx.dispatch_program_all(msg);
                    }
                }
            })
            .into_any()
        },
    );
    widget(Stack::fill_column(0.))
        .key("editor-design-side")
        .children((
            panel_header(ui.now_t("pkgedit-layers"), decor_tools(ui, add_drawer)),
            decor_add_drawer(ui, add_drawer),
            // Which layout layer canvas gestures write: a matter of what is
            // edited, so it sits with the layers and not with the view.
            widget(Stack::column(0.).padding_xy(gap::CONTROL, gap::TIGHT)).children(
                crate::ui::rows::row_w(
                    TARGET_LABEL_W,
                    ui.now_t("pkgedit-layout-target"),
                    canvas_controls::target(ui),
                ),
            ),
            widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                l.height = Some(LengthSpec::Px(0.));
                l.flex_grow = Some(1.);
                l.min_height = Some(LengthSpec::Px(0.));
            }))
            .children((
                widget(Stack::column(0.).padding_xy(gap::TIGHT, 0.)).children(tree),
                kit::rule(),
                extended_config_section(ui, extended_open),
            )),
            kit::rule(),
            panel_header(ui.now_t("pkgedit-preview-params"), ()),
            widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                l.max_height = Some(LengthSpec::Px(PARAMS_MAX_H));
                l.flex_shrink = Some(0.);
            }))
            .children(
                widget(Stack::column(0.).padding_xy(gap::CONTROL, gap::TIGHT))
                    .children(preview_panel::params(ui)),
            ),
        ))
        .into_any()
}

/// The stage on the neutral canvas under its strip: everything about how
/// the skin is looked at, in one place.
fn canvas(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let strip = widget(
        Toolbar::new()
            .chrome(false)
            .label(ui.now_t("pkgedit-canvas")),
    )
    .key("editor-canvas-strip")
    .children(
        widget(
            Stack::row(0.)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .wrap(true)
                .width(LengthSpec::Fill)
                .padding_xy(gap::CONTROL, gap::TIGHT),
        )
        .children((
            shell::sized(SURFACE_W, preview_panel::surface(ui)),
            shell::sized(SCENARIO_W, preview_panel::scenario(ui)),
            shell::sized(PRESET_W, preview_panel::size_preset(ui)),
            kit::vrule(),
            shell::sized(MOTION_W, preview_panel::motion(ui)),
            preview_panel::replay(ui),
            kit::vrule(),
            shell::sized(ZOOM_W, preview_panel::zoom(ui)),
            preview_panel::settings(ui),
            widget(
                Stack::row(0.)
                    .grow(1.)
                    .shrink(1.)
                    .min_width(LengthSpec::Px(0.))
                    .justify(JustifySpec::End)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center),
            )
            .children((preview_panel::stale(ui), canvas_controls::matched(ui))),
        )),
    );
    let stage = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.height = Some(LengthSpec::Px(0.));
        l.flex_grow = Some(1.);
        l.min_height = Some(LengthSpec::Px(0.));
        l.width = Some(LengthSpec::Fill);
    }))
    .key("editor-canvas")
    .children(
        widget(
            Stack::column(0.)
                .width(LengthSpec::Fill)
                .align(AlignSpec::Center)
                .padding_step(kit::inset::step::CARD, kit::inset::step::CARD),
        )
        .children(dynamic(
            move || {
                proj.package_editor
                    .with(|v| v.as_ref().is_some_and(|v| v.report.skin.is_some()))
            },
            move |skin| {
                if *skin {
                    preview_panel::stage(ui)
                } else {
                    hint(ui.now_t("pkgedit-preview-none"))
                }
            },
        )),
    );
    widget(Stack::fill_column(0.).surface(SemanticColorRole::Background))
        .children((strip, kit::rule(), stage))
        .into_any()
}

pub fn center(ui: Ui) -> AnyView {
    let proj = ui.proj();
    // A part picked on the canvas selects its layer.
    watch_effect(move || {
        if let Some(path) = proj.canvas_selection.get().as_deref().and_then(path_of)
            && !proj
                .properties_path
                .with_untracked(|p| p.starts_with(&path))
        {
            proj.properties_file.set(MANIFEST.into());
            proj.properties_path.set(path);
        }
    });
    // Auto-match responsive write layer when preview size or skin changes.
    watch_effect(move || {
        if !proj.canvas_auto_target.get() {
            return;
        }
        let _ = proj.preview_size.get();
        let view = proj.package_editor.get();
        if let Some(view) = view
            && let Some(skin) = &view.report.skin
        {
            let size = canvas_controls::current_preview_size(ui, skin);
            let local = view
                .documents
                .get(MANIFEST)
                .and_then(|t| editor::parse_document(t).ok());
            let target = canvas::auto_target_layer(skin, size, local.as_ref());
            proj.canvas_target.set_if_changed(target);
        }
    });
    let split = node_ref();
    dynamic(
        move || proj.split_source.get(),
        move |split_source| {
            if !*split_source {
                return canvas(ui);
            }
            shell::split(
                split,
                SplitPaneModel::new(
                    SplitAxis::Vertical,
                    SOURCE_H,
                    SOURCE_LIMITS.0,
                    SOURCE_LIMITS.1,
                )
                .with_from_end(true),
                "editor-design-split",
                shell::pane(canvas(ui)),
                shell::pane(super::files::center(ui)),
            )
        },
    )
    .into_any()
}

pub fn inspector(ui: Ui) -> AnyView {
    widget(Stack::fill_column(0.))
        .key("editor-design-inspector")
        .children((
            panel_header(ui.now_t("pkgedit-inspector"), ()),
            shell::scroll(properties::inspector(ui)),
        ))
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_layer_paths_round_trip() {
        for part in ["dialogue", "tail", "nameplate", "portrait", "continue", "decor.3"] {
            assert_eq!(part_of(&path_of(part).unwrap()).as_deref(), Some(part));
        }
        assert_eq!(part_of(&["dialogue".into(), "text".into()]), None);
    }
}
