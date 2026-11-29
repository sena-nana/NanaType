//! The files workspace: Artist mode renders the visual Assets Library (with
//! a quick toggle to Files & Code); Developer mode renders the full package
//! tree, tabbed source editor, find/replace, and asset preview.
use crate::msg::{FileTarget, Msg};
use crate::session::{Action, EditorView};
use crate::shortcuts::hinted;
use crate::ui::Ui;
use crate::ui::assets::{self, AssetFilter, LibraryHandles};
use crate::ui::controls::{confirm, hint};
use crate::ui::kit::{self, Type, field, gap};
use crate::ui::rows;
use crate::ui::schema::{self, ViewMode};
use crate::ui::shell::{panel_header, tool};
use crate::ui::views::*;
use nana_ui::runtime::IconButton;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, dynamic, on_cleanup, signal, watch_effect, widget,
};
use nana_ui::runtime::{
    Activate, Button, CodeEditing, FocusWithinChanged, ScrollAxes, ScrollView, Stack, Text,
    TextArea, TextChanged, TextDiagnosticSeverity, TextDiagnosticSpan, TextMatchSpan,
    TextSelection, TextSubmitted, TreeSelectionRequested, TreeView,
};
use nana_ui::{ButtonKind, icons_tabler as ti};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, TreeNode};
use nanatype_theme::editor::{AssetKind, DraftOrigin, FileInfo, Level};
use nanatype_theme::{PACKAGE_MANIFEST, PackageCapability};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default, Clone)]
struct FilesPrefs {
    show_code: bool,
    filter: AssetFilter,
    unused_only: bool,
    query: String,
    listeners: Vec<(u64, Signal<u64>)>,
}

static NEXT_LISTENER: AtomicU64 = AtomicU64::new(1);
static FILES_PREFS: OnceLock<Mutex<HashMap<u64, FilesPrefs>>> = OnceLock::new();

fn read_prefs<R>(proj_id: u64, f: impl FnOnce(&FilesPrefs) -> R) -> R {
    let map = FILES_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 32 {
        guard.retain(|_, p| !p.listeners.is_empty());
    }
    let entry = guard.entry(proj_id).or_default();
    f(entry)
}

fn update_prefs(proj_id: u64, f: impl FnOnce(&mut FilesPrefs)) {
    let listeners = {
        let map = FILES_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(proj_id).or_default();
        f(entry);
        entry.listeners.iter().map(|(_, s)| *s).collect::<Vec<_>>()
    };
    for sig in listeners {
        sig.update(|n| *n = n.wrapping_add(1));
    }
}

fn scoped_files_handles(proj_id: u64) -> (Signal<u64>, LibraryHandles) {
    let rev = signal(0_u64);
    let token = NEXT_LISTENER.fetch_add(1, Ordering::Relaxed);
    {
        let map = FILES_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .entry(proj_id)
            .or_default()
            .listeners
            .push((token, rev));
    }
    on_cleanup(move || {
        let map = FILES_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(&proj_id) {
            entry.listeners.retain(|(t, _)| *t != token);
        }
    });
    let handles = LibraryHandles {
        read_filter: Arc::new(move || read_prefs(proj_id, |p| p.filter)),
        set_filter: Arc::new(move |v| update_prefs(proj_id, |p| p.filter = v)),
        read_unused: Arc::new(move || read_prefs(proj_id, |p| p.unused_only)),
        set_unused: Arc::new(move |v| update_prefs(proj_id, |p| p.unused_only = v)),
        read_query: Arc::new(move || read_prefs(proj_id, |p| p.query.clone())),
        set_query: Arc::new(move |v| update_prefs(proj_id, |p| p.query = v)),
        set_show_code: Arc::new(move |v| update_prefs(proj_id, |p| p.show_code = v)),
        rev,
    };
    (rev, handles)
}

fn is_developer_mode(ui: Ui, view: &EditorView) -> bool {
    let proj = ui.proj();
    let has_lua = view
        .metadata
        .as_ref()
        .is_some_and(|m| m.capabilities.contains(&PackageCapability::Lua));
    proj.view_mode
        .get()
        .unwrap_or_else(|| schema::effective_view_mode(proj.id, has_lua))
        == ViewMode::Developer
}

/// True when the Files workspace should display the Developer File Tree &
/// Code Editor rather than the Artist Assets Library.
fn show_code_editor(ui: Ui, view: &EditorView) -> bool {
    let proj_id = ui.proj().id;
    if is_developer_mode(ui, view) || read_prefs(proj_id, |p| p.show_code) || view.jump.is_some()
    {
        return true;
    }
    // Preserve direct source editing when a non-manifest text/code file is selected
    // (e.g. from Problems reveal or test `session.select("assets/words.txt")`).
    view.selected.as_deref().is_some_and(|path| {
        path != PACKAGE_MANIFEST
            && view
                .files
                .iter()
                .find(|f| f.path == path)
                .is_some_and(|f| f.kind.text())
    })
}

/// Cached search matches keyed by `(Arc<str> pointer, revision, query)` so
/// search counters, step buttons, and `TextArea` bindings never re-scan
/// unchanged text.
#[derive(Default)]
struct MatchCache {
    text: Option<Arc<str>>,
    revision: u64,
    query: String,
    spans: Arc<Vec<(usize, usize)>>,
}

type SharedMatchCache = Arc<Mutex<MatchCache>>;

fn memo_matches(
    cache: &SharedMatchCache,
    text: Option<&Arc<str>>,
    revision: u64,
    query: &str,
) -> Arc<Vec<(usize, usize)>> {
    if query.is_empty() {
        return Arc::default();
    }
    if let Ok(guard) = cache.lock()
        && guard.revision == revision
        && guard.query == query
        && match (&guard.text, text) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    {
        return guard.spans.clone();
    }
    let spans: Arc<Vec<(usize, usize)>> = Arc::new(
        text.map(|t| nanatype_theme::editor::find_matches(t, query))
            .unwrap_or_default(),
    );
    if let Ok(mut guard) = cache.lock() {
        guard.text = text.cloned();
        guard.revision = revision;
        guard.query = query.to_owned();
        guard.spans = spans.clone();
    }
    spans
}

fn format_references(ui: Ui, view: &EditorView, path: &str, with_kind: bool) -> Vec<String> {
    view.report
        .references
        .iter()
        .filter(|r| r.target == path)
        .map(|r| {
            if with_kind {
                format!(
                    "{}: {} {}",
                    r.file,
                    r.path.join("."),
                    ui.now_t(if r.automatic {
                        "pkgedit-reference-auto"
                    } else {
                        "pkgedit-reference-manual"
                    })
                )
            } else {
                format!("{}: {}", r.file, r.path.join("."))
            }
        })
        .collect()
}

fn clamp_char_boundary(text: &str, offset: usize) -> usize {
    let mut i = offset.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

// ---- files -----------------------------------------------------------------

fn file_icon(file: &FileInfo) -> nana_ui::runtime::Icon {
    if file.protected {
        return ti::LOCK;
    }
    match file.kind {
        AssetKind::Image => ti::PHOTO,
        AssetKind::Audio => ti::MUSIC,
        AssetKind::Font => ti::TYPOGRAPHY,
        AssetKind::Data(_) => ti::DATABASE,
        AssetKind::Lua | AssetKind::Shader => ti::FILE_CODE,
        AssetKind::Manifest | AssetKind::Integrity => ti::PACKAGE,
        _ => ti::FILE,
    }
}

/// Nest `a/b/c` paths into folders; `dependencies/` starts collapsed.
fn tree(files: &[FileInfo], broken: &BTreeSet<String>) -> Vec<TreeNode<Arc<str>>> {
    #[derive(Default)]
    struct Folder<'a> {
        folders: BTreeMap<&'a str, Folder<'a>>,
        files: Vec<&'a FileInfo>,
    }
    let mut root = Folder::default();
    for file in files {
        let mut folder = &mut root;
        let parts: Vec<&str> = file.path.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            folder = folder.folders.entry(part).or_default();
        }
        folder.files.push(file);
    }
    fn build(
        prefix: &str,
        folder: &Folder<'_>,
        broken: &BTreeSet<String>,
    ) -> Vec<TreeNode<Arc<str>>> {
        let mut nodes = Vec::new();
        for (name, sub) in &folder.folders {
            let path = format!("{prefix}{name}/");
            let expanded = path != "dependencies/";
            nodes.push(
                TreeNode::branch(
                    Arc::from(path.as_str()),
                    *name,
                    expanded,
                    build(&path, sub, broken),
                )
                .icon(ti::FOLDER),
            );
        }
        for file in &folder.files {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            nodes.push(
                TreeNode::leaf(Arc::from(file.path.as_str()), name)
                    // A file with an error wears it where its kind was.
                    .icon(if broken.contains(&file.path) {
                        ti::ALERT_CIRCLE
                    } else {
                        file_icon(file)
                    }),
            );
        }
        nodes
    }
    build("", &root, broken)
}

/// What the name row under the files' tools is for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Naming {
    New,
    Rename(String),
}

/// The folder a new file starts in: the selected file's.
fn folder_of(ui: Ui) -> String {
    ui.proj().package_editor.with_untracked(|v| {
        v.as_ref()
            .and_then(|v| v.selected.as_deref())
            .and_then(|p| p.rsplit_once('/'))
            .map(|(dir, _)| format!("{dir}/"))
            .filter(|dir| !dir.starts_with("dependencies"))
            .unwrap_or_default()
    })
}

/// The side panel: Assets filter summary in Artist mode, or File Tree in
/// Developer mode / when Files & Code is toggled.
pub fn side(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let (rev, handles) = scoped_files_handles(proj.id);
    dynamic(
        move || {
            let _ = rev.get();
            let view = proj.package_editor.get();
            view.as_ref()
                .map(|v| show_code_editor(ui, v))
                .unwrap_or(true)
        },
        move |code_mode| {
            if !*code_mode {
                return assets::library_side(ui, handles.clone());
            }
            developer_side(ui, handles.set_show_code.clone())
        },
    )
    .into_any()
}

fn developer_side(ui: Ui, set_show_code: Arc<dyn Fn(bool) + Send + Sync>) -> AnyView {
    let proj = ui.proj();
    let naming = signal(None::<Naming>);
    let target = proj.file_target;
    let tools = dynamic(
        move || {
            (
                removable(ui),
                proj.package_editor.with(|v| {
                    v.as_ref().map(|v| {
                        (
                            matches!(v.origin, DraftOrigin::Directory { .. }),
                            !is_developer_mode(ui, v),
                        )
                    })
                }),
            )
        },
        move |(path, flags)| {
            let selected = path.clone();
            let rename = selected.clone();
            let (directory, artist) = flags.unwrap_or((false, false));
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::HAIR)
                    .align(AlignSpec::Center),
            )
            .children((
                artist.then(|| {
                    let set_code = set_show_code.clone();
                    widget(tool(
                        ti::PHOTO,
                        tr_or(ui, "pkgedit-files-view-assets", "Assets"),
                    ))
                    .key("editor-files-back-to-assets")
                    .on_cx(move |_, _: &Activate, cx| {
                        set_code(false);
                        cx.dispatch_program_all(Msg::PackageEditor(Action::Select(
                            PACKAGE_MANIFEST.into(),
                        )));
                    })
                }),
                directory.then(|| {
                    widget(tool(ti::RELOAD, ui.now_t("pkgedit-reload-directory")))
                        .key("package-editor-reload")
                        .on_cx(send(|| Action::ReloadDirectory))
                }),
                widget(tool(ti::UPLOAD, ui.now_t("pkgedit-import")))
                    .key("package-editor-import")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::PickFile(FileTarget::ImportProjectAsset))
                    }),
                widget(tool(ti::FILE_PLUS, ui.now_t("pkgedit-new-file")))
                    .key("editor-new-file")
                    .bind(move |b: &mut IconButton| {
                        b.selected = naming.with(|n| *n == Some(Naming::New))
                    })
                    .on(move |_: &Activate| {
                        if naming.with_untracked(|n| *n == Some(Naming::New)) {
                            naming.set(None);
                        } else {
                            target.set(folder_of(ui));
                            naming.set(Some(Naming::New));
                        }
                    }),
                widget(tool(ti::CURSOR_TEXT, ui.now_t("pkgedit-rename")))
                    .key("editor-rename-file")
                    .bind({
                        let selected = selected.clone();
                        move |b: &mut IconButton| {
                            b.disabled = selected.is_none();
                            b.selected = naming.with(|n| matches!(n, Some(Naming::Rename(_))));
                        }
                    })
                    .on(move |_: &Activate| {
                        let Some(path) = rename.clone() else {
                            return;
                        };
                        if naming.with_untracked(|n| matches!(n, Some(Naming::Rename(_)))) {
                            naming.set(None);
                        } else {
                            target.set(path.clone());
                            naming.set(Some(Naming::Rename(path)));
                        }
                    }),
                widget(tool(ti::REPLACE, ui.now_t("pkgedit-replace")))
                    .key("editor-replace-file")
                    .bind({
                        let selected = selected.clone();
                        move |b: &mut IconButton| b.disabled = selected.is_none()
                    })
                    .on_cx(send(|| Action::ReplaceFile)),
                selected.clone().map(|path| remove_button(ui, path)),
            ))
            .into_any()
        },
    );
    let name_row = dynamic(
        move || naming.get(),
        move |mode| {
            let Some(mode) = mode.clone() else {
                return widget(Stack::column(0.)).into_any();
            };
            let submit = mode.clone();
            // What a rename touches, before it is done.
            let references = match &mode {
                Naming::Rename(path) => proj
                    .package_editor
                    .with_untracked(|v| v.as_ref().map(|v| format_references(ui, v, path, true))),
                Naming::New => None,
            };
            widget(
                Stack::column(0.)
                    .gap_step(gap::step::HAIR)
                    .padding_xy(gap::CONTROL, gap::TIGHT),
            )
            .key("editor-file-naming")
            .children((
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::HAIR)
                        .align(AlignSpec::Center),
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
                            kit::text_input(target.get_untracked())
                                .placeholder(ui.now_t("pkgedit-file-target"))
                                .label(ui.now_t("pkgedit-file-target"))
                                .size(ControlSize::Small),
                        )
                        .key("editor-file-target")
                        .bind(move |a: &mut nana_ui::runtime::TextInput| {
                            sync_text(&mut a.state, target.get())
                        })
                        .on(move |e: &TextChanged| target.set(e.value.to_string()))
                        .on_cx(move |_, e: &TextSubmitted, cx| {
                            let to = e.value.trim().to_owned();
                            if to.is_empty() {
                                return;
                            }
                            naming.set(None);
                            cx.dispatch_program_all(Msg::PackageEditor(match &submit {
                                Naming::New => Action::CreateFile(to),
                                Naming::Rename(from) => Action::RenameFile {
                                    from: from.clone(),
                                    to,
                                },
                            }));
                        }),
                    ),
                    widget(tool(ti::X, ui.now_t("common-cancel")))
                        .key("editor-file-naming-cancel")
                        .on(move |_: &Activate| naming.set(None)),
                )),
                references.map(|refs| {
                    hint(if refs.is_empty() {
                        ui.now_t("pkgedit-unused-asset")
                    } else {
                        refs.join("\n")
                    })
                }),
            ))
            .into_any()
        },
    );
    widget(Stack::fill_column(0.))
        .key("package-editor-files")
        .children((
            panel_header(ui.now_t("pkgedit-tab-files"), tools),
            name_row,
            widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                l.height = Some(LengthSpec::Px(0.));
                l.flex_grow = Some(1.);
                l.min_height = Some(LengthSpec::Px(0.));
            }))
            .children(
                widget(Stack::column(0.).padding_xy(gap::TIGHT, 0.)).children(file_tree(
                    ui,
                    |_| true,
                    "package-editor-tree",
                )),
            ),
        ))
        .into_any()
}

/// The files opened in this project, as tabs: the one showing, and the
/// others a click away.
fn tabs(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let open: Signal<Vec<String>> = proj.open_files;
    // Selecting a file opens its tab; a file that is gone loses it.
    watch_effect(move || {
        let Some((selected, files)) = proj.package_editor.with(|v| {
            v.as_ref().map(|v| {
                (
                    v.selected.clone(),
                    v.files
                        .iter()
                        .map(|f| f.path.clone())
                        .collect::<BTreeSet<_>>(),
                )
            })
        }) else {
            return;
        };
        let mut next = open.get_untracked();
        next.retain(|p| files.contains(p));
        if let Some(path) = selected
            && !next.contains(&path)
        {
            next.push(path);
        }
        open.set_if_changed(next);
    });
    dynamic(
        move || {
            (
                open.get(),
                proj.package_editor
                    .with(|v| v.as_ref().and_then(|v| v.selected.clone())),
            )
        },
        move |(open_files, selected)| {
            if open_files.len() < 2 {
                return widget(Stack::row(0.)).into_any();
            }
            let tabs = open_files
                .iter()
                .map(|path| {
                    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                    let (select, close) = (path.clone(), path.clone());
                    let current = selected.as_ref() == Some(path);
                    widget(Stack::row(0.).align(AlignSpec::Center).shrink(0.))
                        .children((
                            widget(
                                Button::new(name)
                                    .accessible_name(path.clone())
                                    .kind(if current {
                                        ButtonKind::Selected
                                    } else {
                                        ButtonKind::Ghost
                                    })
                                    .size(ControlSize::Small),
                            )
                            .key(node_key("editor-file-tab", path))
                            .on_cx(send(move || Action::Select(select.clone()))),
                            (!current).then(|| {
                                widget(tool(ti::X, ui.now_t("pkgedit-tab-close")))
                                    .key(node_key("editor-file-tab-close", path))
                                    .on(move |_: &Activate| {
                                        open.update(|o| o.retain(|p| *p != close))
                                    })
                            }),
                        ))
                        .into_any()
                })
                .collect::<Vec<_>>();
            widget(ScrollView::new(ScrollAxes::Horizontal).with_layout(|l| {
                l.width = Some(LengthSpec::Fill);
                l.flex_shrink = Some(0.);
            }))
            .key("editor-file-tabs")
            .children(
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::HAIR)
                        .align(AlignSpec::Center),
                )
                .children(tabs),
            )
            .into_any()
        },
    )
    .into_any()
}

/// The center pane: Assets Library in Artist mode (unless viewing code), or
/// Tabbed Source Editor + Find/Replace + Asset Preview in Developer mode.
pub fn center(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let (rev, handles) = scoped_files_handles(proj.id);
    dynamic(
        move || {
            let _ = rev.get();
            let view = proj.package_editor.get();
            view.as_ref()
                .map(|v| (show_code_editor(ui, v), is_developer_mode(ui, v)))
                .unwrap_or((true, true))
        },
        move |(code_mode, dev_mode)| {
            if !*code_mode {
                return assets::library_center(ui, handles.clone());
            }
            let search: Search = (proj.search_query, proj.search_index);
            let match_cache: SharedMatchCache = Arc::new(Mutex::new(MatchCache::default()));
            let set_code = handles.set_show_code.clone();
            let back_to_assets = (!*dev_mode).then(|| {
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::TIGHT)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-files-view-assets",
                            "Assets",
                        ))
                        .icon(ti::ARROW_LEFT)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                    )
                    .key("editor-files-switch-assets")
                    .on_cx(move |_, _: &Activate, cx| {
                        set_code(false);
                        cx.dispatch_program_all(Msg::PackageEditor(Action::Select(
                            PACKAGE_MANIFEST.into(),
                        )));
                    }),
                    kit::spacer(),
                ))
            });
            widget(
                Stack::fill_column(0.)
                    .gap_step(gap::step::TIGHT)
                    .padding_xy(gap::CONTROL, gap::TIGHT),
            )
            .key("package-editor-source-pane")
            .children((
                back_to_assets,
                tabs(ui),
                toolbar(ui, search, match_cache.clone()),
                source(ui, search, match_cache),
            ))
            .into_any()
        },
    )
    .into_any()
}

/// The live stage beside the source.
pub fn preview(ui: Ui) -> AnyView {
    let proj = ui.proj();
    widget(Stack::fill_column(0.))
        .key("package-editor-files-preview")
        .children((
            panel_header(ui.now_t("pkgedit-tab-preview"), ()),
            crate::ui::shell::scroll(
                dynamic(
                    move || {
                        proj.package_editor
                            .with(|v| v.as_ref().is_some_and(|v| v.report.skin.is_some()))
                    },
                    move |skin| {
                        if *skin {
                            crate::ui::preview_panel::compact(ui)
                        } else {
                            hint(ui.now_t("pkgedit-preview-none"))
                        }
                    },
                )
                .into_any(),
            ),
        ))
        .into_any()
}

/// The files `keep` admits, as a tree; selecting one opens it.
pub(crate) fn file_tree(ui: Ui, keep: fn(&FileInfo) -> bool, key: &'static str) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || {
            proj.package_editor.with(|v| {
                v.as_ref().map(|v| {
                    (
                        v.files
                            .iter()
                            .map(|f| (f.path.clone(), f.kind, f.protected, f.dependency.is_some()))
                            .collect::<Vec<_>>(),
                        v.selected.clone(),
                        Arc::as_ptr(&v.report) as usize,
                    )
                })
            })
        },
        move |_| {
            let Some(view) = view_of(ui) else {
                return widget(Stack::column(0.)).into_any();
            };
            let broken = view
                .report
                .diagnostics
                .iter()
                .chain(view.syntax.iter())
                .filter(|d| d.level == Level::Error)
                .map(|d| d.path.clone())
                .collect::<BTreeSet<_>>();
            let files = view
                .files
                .iter()
                .filter(|f| keep(f))
                .cloned()
                .collect::<Vec<_>>();
            if files.is_empty() {
                return hint(ui.now_t("pkgedit-files-none"));
            }
            widget(
                TreeView::new(tree(&files, &broken))
                    .selection(super::tree_selection(view.selected.as_deref()))
                    .label(ui.now_t("pkgedit-tab-files")),
            )
            .key(key)
            .on_cx(|tree, e: &TreeSelectionRequested, cx| {
                if let Some(path) = super::requested_row(tree, e)
                    && !path.ends_with('/')
                {
                    cx.dispatch_program_all(Msg::PackageEditor(Action::Select(path.to_string())));
                }
            })
            .into_any()
        },
    )
    .into_any()
}

/// The selected file, when it can be removed: not a dependency, not
/// protected, not the manifest, and the package unsigned.
fn removable(ui: Ui) -> Option<String> {
    ui.proj().package_editor.with(|v| {
        v.as_ref().and_then(|v| {
            let path = v.selected.clone()?;
            let file = v.files.iter().find(|f| f.path == path)?;
            (file.dependency.is_none()
                && !file.protected
                && path != PACKAGE_MANIFEST
                && v.seal == Ok(None))
            .then_some(path)
        })
    })
}

/// Remove `path` after showing what refers to it.
fn remove_button(ui: Ui, path: String) -> AnyView {
    confirm(
        *ui,
        format!(
            "{}\n{}",
            ui.now_t("pkgedit-remove-question"),
            ui.proj().package_editor.with_untracked(|v| v
                .as_ref()
                .map(|v| format_references(ui, v, &path, false).join("\n"))
                .unwrap_or_default())
        ),
        ui.now_t("pkgedit-remove"),
        move |armed| {
            widget(tool(ti::TRASH, ui.now_t("pkgedit-remove")))
                .key("package-editor-remove")
                .on(move |_: &Activate| armed.set(true))
                .into_any()
        },
        move || Msg::PackageEditor(Action::Remove(path.clone())),
    )
}

fn toolbar(ui: Ui, (query, current): Search, match_cache: SharedMatchCache) -> AnyView {
    let proj = ui.proj();
    let path_line = dynamic(
        move || {
            proj.package_editor.with(|v| {
                v.as_ref().map(|v| {
                    let ext = v
                        .files
                        .iter()
                        .find(|f| Some(&f.path) == v.selected.as_ref())
                        .map(FileInfo::source_extension)
                        .unwrap_or_default();
                    (v.selected.clone(), v.editable, v.text.is_some(), ext)
                })
            })
        },
        move |state| {
            let Some((Some(path), editable, text, ext)) = state.clone() else {
                return widget(Stack::row(0.)).into_any();
            };
            let formattable = editable && matches!(ext.as_str(), "toml" | "json");
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::row(0.)
                        .grow(1.)
                        .shrink(1.)
                        .min_width(LengthSpec::Px(0.))
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center),
                )
                .children((
                    widget(
                        Text::new(path.clone())
                            .style(Type::Small.mono())
                            .truncating(),
                    )
                    .key("package-editor-path"),
                    (!editable && text).then(|| kit::tag(ui.now_t("pkgedit-read-only"))),
                )),
                formattable.then(|| {
                    widget(tool(ti::ALIGN_LEFT, ui.now_t("pkgedit-format")))
                        .key("package-editor-format")
                        .on_cx(send(|| Action::Format))
                }),
                text.then(|| {
                    widget(tool(
                        ti::SEARCH,
                        hinted(ui.now_t("pkgedit-search"), "Mod+F"),
                    ))
                    .key("package-editor-find")
                    .bind(move |b: &mut IconButton| b.selected = proj.find_open.get())
                    .on(move |_: &Activate| proj.find_open.update(|o| *o = !*o))
                }),
            ))
            .into_any()
        },
    );
    let count = {
        let match_cache = match_cache.clone();
        move || {
            proj.package_editor.with_untracked(|v| {
                v.as_ref()
                    .map(|v| {
                        memo_matches(
                            &match_cache,
                            v.text.as_ref(),
                            v.revision,
                            &query.get_untracked(),
                        )
                        .len()
                    })
                    .unwrap_or(0)
            })
        }
    };
    let find = dynamic(
        move || proj.find_open.get(),
        move |open| {
            if !*open {
                return widget(Stack::row(0.)).into_any();
            }
            let match_cache_count = match_cache.clone();
            let count = count.clone();
            widget(
                Stack::row(0.)
                    .wrap(true)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center),
            )
            .key("package-editor-find-bar")
            .children((
                input_box(
                    field::SM,
                    widget(
                        kit::text_input(query.get_untracked())
                            .placeholder(ui.now_t("pkgedit-search"))
                            .label(ui.now_t("pkgedit-search"))
                            .size(ControlSize::Small),
                    )
                    .key("package-editor-search")
                    .node_ref(proj.search_field)
                    .on(move |e: &TextChanged| {
                        query.set(e.value.to_string());
                        current.set(0);
                    })
                    // Enter steps to the next match.
                    .on(move |_: &TextSubmitted| current.update(|c| *c += 1)),
                ),
                widget(Text::new(""))
                    .key("package-editor-search-count")
                    .bind(move |t: &mut Text| {
                        let q = query.get();
                        let n = proj.package_editor.with(|v| {
                            v.as_ref()
                                .map(|v| {
                                    memo_matches(
                                        &match_cache_count,
                                        v.text.as_ref(),
                                        v.revision,
                                        &q,
                                    )
                                    .len()
                                })
                                .unwrap_or(0)
                        });
                        let value = if q.is_empty() {
                            String::new()
                        } else if n == 0 {
                            ui.now_t("pkgedit-search-none")
                        } else {
                            format!("{} / {n}", current.get() % n + 1)
                        };
                        if t.value != value {
                            t.value = value;
                        }
                    }),
                widget(tool(ti::ARROW_UP, ui.now_t("pkgedit-search-previous"))).on(
                    move |_: &Activate| {
                        let n = count();
                        current.update(|c| *c = if n == 0 { 0 } else { (*c + n - 1) % n });
                    },
                ),
                widget(tool(ti::ARROW_DOWN, ui.now_t("pkgedit-search-next")))
                    .key("package-editor-search-next")
                    .on(move |_: &Activate| current.update(|c| *c += 1)),
                kit::vrule(),
                input_box(
                    field::SM,
                    widget(
                        kit::text_input(proj.search_replacement.get_untracked())
                            .placeholder(ui.now_t("pkgedit-replacement"))
                            .label(ui.now_t("pkgedit-replacement"))
                            .size(ControlSize::Small),
                    )
                    .on(move |e: &TextChanged| proj.search_replacement.set(e.value.to_string())),
                ),
                widget(button(ui, "pkgedit-replace-one").kind(ButtonKind::Ghost)).on_cx(send(
                    move || Action::ReplaceText {
                        needle: query.get_untracked(),
                        replacement: proj.search_replacement.get_untracked(),
                        index: current.get_untracked(),
                        all: false,
                    },
                )),
                widget(button(ui, "pkgedit-replace-all").kind(ButtonKind::Ghost)).on_cx(send(
                    move || Action::ReplaceText {
                        needle: query.get_untracked(),
                        replacement: proj.search_replacement.get_untracked(),
                        index: 0,
                        all: true,
                    },
                )),
                kit::spacer(),
                widget(tool(ti::X, ui.now_t("pkgedit-drawer-close")))
                    .key("package-editor-find-close")
                    .on(move |_: &Activate| proj.find_open.set(false)),
            ))
            .into_any()
        },
    );
    widget(Stack::column(0.0).gap_step(gap::step::TIGHT).shrink(0.))
        .children((path_line, find))
        .into_any()
}

fn severity(level: Level) -> TextDiagnosticSeverity {
    match level {
        Level::Error => TextDiagnosticSeverity::Error,
        Level::Warning => TextDiagnosticSeverity::Warning,
    }
}

fn source(ui: Ui, (query, current): Search, match_cache: SharedMatchCache) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || {
            proj.package_editor.with(|v| {
                v.as_ref()
                    .map(|v| (v.selected.clone(), v.editable, v.revision, v.text.is_some()))
            })
        },
        move |state| {
            let Some(view) = view_of(ui) else {
                return widget(Stack::column(0.)).into_any();
            };
            let Some((Some(path), editable, _, true)) = state.clone() else {
                return file_info(ui, &view);
            };
            let text = view.text.clone().unwrap_or_default();
            let mut area = kit::text_area(text.to_string())
                .line_numbers(true)
                .read_only(!editable)
                .label(path.clone());
            if let Some((selection, scroll_offset)) = proj
                .source_cursors
                .with_untracked(|m| m.lock().ok().and_then(|map| map.get(&path).copied()))
            {
                area.state.selection = TextSelection::new(
                    clamp_char_boundary(&text, selection.anchor),
                    clamp_char_boundary(&text, selection.focus),
                );
                area.scroll_offset = scroll_offset;
            }
            let ext = view
                .files
                .iter()
                .find(|f| f.path == path)
                .map(FileInfo::source_extension)
                .unwrap_or_default();
            area.code_editing = if ext == "lua" {
                Some(CodeEditing::new("--", "    "))
            } else if ext == "wgsl" {
                Some(CodeEditing::wgsl())
            } else if ext == "toml" {
                Some(CodeEditing::new("#", "    "))
            } else {
                None
            };
            {
                let l = Arc::make_mut(&mut area.style.layout);
                l.width = Some(LengthSpec::Fill);
                l.height = Some(LengthSpec::Px(0.));
                l.flex_grow = Some(1.);
                l.min_height = Some(LengthSpec::Px(SOURCE_MIN_H));
                crate::ui::mono(l);
            }
            if let Some((_, start, end)) = view.jump {
                area.state.selection = TextSelection::new(start, end);
            }
            let edit_path = path.clone();
            let blur_path = path.clone();
            let span_path = path.clone();
            let applied_jump = std::cell::Cell::new(view.jump.map(|j| j.0));
            // The search step last moved to; typing must not move the caret.
            let applied_search = std::cell::RefCell::new((String::new(), 0usize));
            let match_cache = match_cache.clone();
            widget(area)
                .node_ref(proj.source_node)
                .key(node_key("package-editor-source", &path))
                .bind(move |a: &mut TextArea| {
                    let (diagnostics, jump, text, rev) = proj.package_editor.with(|v| {
                        let Some(v) = v.as_ref() else {
                            return (Vec::new(), None, None, 0);
                        };
                        let spans = v
                            .syntax
                            .iter()
                            .chain(
                                v.report
                                    .diagnostics
                                    .iter()
                                    .filter(|d| !v.validating && d.path == span_path),
                            )
                            .map(|d| {
                                TextDiagnosticSpan::new(d.offset, d.len, severity(d.level))
                                    .with_message(d.message.clone())
                            })
                            .collect::<Vec<_>>();
                        (spans, v.jump, v.text.clone(), v.revision)
                    });
                    if *a.diagnostics != *diagnostics {
                        a.diagnostics = diagnostics.into();
                    }
                    if let Some((id, start, end)) = jump
                        && applied_jump.get() != Some(id)
                    {
                        applied_jump.set(Some(id));
                        a.state.selection = TextSelection::new(start, end);
                    }
                    let query = query.get();
                    let step = current.get();
                    let found = memo_matches(&match_cache, text.as_ref(), rev, &query);
                    let current = step % found.len().max(1);
                    let spans = found
                        .iter()
                        .enumerate()
                        .map(|(i, &(offset, length))| TextMatchSpan {
                            offset,
                            length,
                            current: i == current,
                        })
                        .collect::<Vec<_>>();
                    if *applied_search.borrow() != (query.clone(), step) {
                        *applied_search.borrow_mut() = (query, step);
                        if let Some(hit) = spans.iter().find(|s| s.current) {
                            a.state.selection =
                                TextSelection::new(hit.offset, hit.offset + hit.length);
                        }
                    }
                    if *a.match_spans != *spans {
                        a.match_spans = spans.into();
                    }
                })
                .on_cx(move |area: &mut TextArea, e: &FocusWithinChanged, _| {
                    if !e.focused {
                        proj.source_cursors.with_untracked(|m| {
                            if let Ok(mut map) = m.lock() {
                                map.insert(
                                    blur_path.clone(),
                                    (area.state.selection, area.scroll_offset),
                                );
                            }
                        });
                    }
                })
                .on_cx(move |area: &mut TextArea, e: &TextChanged, cx| {
                    proj.source_cursors.with_untracked(|m| {
                        if let Ok(mut map) = m.lock() {
                            map.insert(
                                edit_path.clone(),
                                (area.state.selection, area.scroll_offset),
                            );
                        }
                    });
                    cx.dispatch_program_all(Msg::PackageEditor(Action::Edit {
                        path: edit_path.clone(),
                        text: e.value.to_string(),
                    }));
                })
                .into_any()
        },
    )
    .grow()
    .into_any()
}

/// Binary or oversized files: what they are in rows, over their preview.
fn file_info(ui: Ui, view: &EditorView) -> AnyView {
    let Some(file) = view
        .selected
        .as_ref()
        .and_then(|p| view.files.iter().find(|f| &f.path == p))
    else {
        return hint(ui.now_t("pkgedit-no-file"));
    };
    let data = file.data.as_ref().map(|(id, spec)| {
        (
            rows::fact(ui.now_t("pkgedit-data-declared"), id.clone()),
            rows::fact(ui.now_t("package-data-source"), spec.source.clone()),
            rows::fact(ui.now_t("package-data-license"), spec.license.clone()),
        )
    });
    crate::ui::shell::scroll(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::CONTROL)
                .max_width(rows::FORM_W)
                .padding_xy(0., gap::TIGHT),
        )
        .key("package-editor-file-info")
        .children((
            rows::group(
                ui.now_t("pkgedit-binary"),
                (),
                (
                    rows::fact(ui.now_t("pkgedit-file-format"), file.format.clone()),
                    rows::fact(ui.now_t("pkgedit-file-size"), format!("{} B", file.bytes)),
                    rows::fact_mono(
                        "BLAKE3".into(),
                        if file.hash.is_empty() {
                            "…"
                        } else {
                            &file.hash
                        },
                    ),
                    rows::fact(
                        ui.now_t("pkgedit-protect-title"),
                        ui.now_t(if file.protected {
                            "package-data-protected"
                        } else {
                            "package-data-unprotected"
                        }),
                    ),
                    file.dependency
                        .as_ref()
                        .map(|d| rows::fact(ui.now_t("pkgedit-file-dependency"), d.clone())),
                    data,
                ),
            ),
            crate::ui::assets::preview(ui),
        ))
        .into_any(),
    )
}
