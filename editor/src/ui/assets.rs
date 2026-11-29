//! Asset preview (used by File Info and Sounds) and the Artist-mode Assets
//! Library with visual cards and one-click skin bindings.
use super::controls::{confirm, hint};
use super::kit::{self, Tone, Type, gap, inset};
use super::shell::{scroll, tool};
use super::views::{node_key, readable, send, tr_or, view_of};
use super::{Ui, schema::NineSliceTarget};
use crate::session::{Action, EditorView};
use crate::{msg::FileTarget, msg::Msg};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, segmented_option, signal, widget};
use nana_ui::runtime::{
    Activate, Button, SegmentedControl, Stack, Switch, Text, TextChanged, TextSubmitted,
    ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ControlSize, LengthSpec, PointerEventsSpec,
    PositionSpec, RadiusTier, SemanticColorRole,
};
use nanatype_theme::editor::{AssetKind, DecorPresetKind, FileInfo};
use nanatype_theme::{MANIFEST, PACKAGE_MANIFEST, PackageCapability};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

/// The audition volume's slider.
const VOLUME_W: f32 = 140.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssetFilter {
    #[default]
    All,
    Images,
    Fonts,
    Audio,
    Other,
}

impl AssetFilter {
    fn matches(self, kind: AssetKind) -> bool {
        match self {
            Self::All => true,
            Self::Images => kind == AssetKind::Image,
            Self::Fonts => kind == AssetKind::Font,
            Self::Audio => kind == AssetKind::Audio,
            Self::Other => !matches!(kind, AssetKind::Image | AssetKind::Font | AssetKind::Audio),
        }
    }
}

#[derive(Clone)]
pub(crate) struct LibraryHandles {
    pub read_filter: Arc<dyn Fn() -> AssetFilter + Send + Sync>,
    pub set_filter: Arc<dyn Fn(AssetFilter) + Send + Sync>,
    pub read_unused: Arc<dyn Fn() -> bool + Send + Sync>,
    pub set_unused: Arc<dyn Fn(bool) + Send + Sync>,
    pub read_query: Arc<dyn Fn() -> String + Send + Sync>,
    pub set_query: Arc<dyn Fn(String) + Send + Sync>,
    pub set_show_code: Arc<dyn Fn(bool) + Send + Sync>,
    pub rev: nana_ui::runtime::view::Signal<u64>,
}

static IMAGE_URL_CACHE: OnceLock<Mutex<HashMap<(String, u64), Option<String>>>> = OnceLock::new();
static IMAGE_DIM_CACHE: OnceLock<Mutex<HashMap<(String, u64), [u32; 2]>>> = OnceLock::new();

fn cached_image_url(view: &EditorView, path: &str, bytes_hint: u64) -> Option<String> {
    if let Some(url) = view.report.urls.get(&format!("skin:{path}")) {
        return Some(url.clone());
    }
    let key = (path.to_owned(), bytes_hint);
    let cache = IMAGE_URL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(found) = guard.get(&key)
    {
        return found.clone();
    }
    let bytes = view.report.files.as_ref()?.read(path).ok()?;
    let url = nanatype_frame::media::global().and_then(|m| m.bytes_url(path, &bytes));
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(key, url.clone());
    }
    url
}

fn image_dimensions(view: &EditorView, path: &str, bytes_hint: u64) -> [f32; 2] {
    let key = (path.to_owned(), bytes_hint);
    let cache = IMAGE_DIM_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(&[w, h]) = guard.get(&key)
    {
        return [w as f32, h as f32];
    }
    let dims = view
        .report
        .files
        .as_ref()
        .and_then(|f| f.read(path).ok())
        .and_then(|b| nanatype_frame::assets::decode_image(&b, 8192, 128 * 1024 * 1024).ok())
        .map(|img| [img.width().max(1), img.height().max(1)])
        .unwrap_or([128, 128]);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(key, dims);
    }
    [dims[0] as f32, dims[1] as f32]
}

fn cached_font_family(view: &EditorView, path: &str, bytes_hint: u64) -> Option<String> {
    let files = view.report.files.as_ref()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    bytes_hint.hash(&mut hasher);
    let key_hash = hasher.finish();
    let font = nanatype_frame::ui::preview::preview_font((path.into(), key_hash), || {
        files.read(path).ok()
    })?;
    font.family.clone()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn ref_counts(view: &EditorView) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for r in view.report.references.iter() {
        *counts.entry(r.target.clone()).or_default() += 1;
    }
    if let Some(meta) = &view.metadata
        && !meta.preview.is_empty()
    {
        counts.entry(meta.preview.clone()).or_insert(1);
    }
    counts
}

fn format_references(ui: Ui, view: &EditorView, path: &str) -> Vec<String> {
    view.report
        .references
        .iter()
        .filter(|r| r.target == path)
        .map(|r| {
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
        })
        .collect()
}

/// The selected asset: an image on a checkerboard with its nine-slice
/// guides, a font's sample, or a sound's transport.
pub fn preview(ui: Ui) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || {
            proj.asset
                .with(|a| a.as_ref().map(|a| std::sync::Arc::as_ptr(a) as usize))
        },
        move |_| {
            let Some(asset) = proj.asset.get_untracked() else {
                return widget(Stack::column(0.)).into_any();
            };
            let mut children = Vec::new();
            if let Some(url) = asset.image.clone() {
                let width = signal(300_f32);
                let dimensions = asset.dimensions.unwrap_or([1, 1]);
                let slice = proj.package_editor.with_untracked(|v| {
                    v.as_ref().and_then(|v| {
                        v.report
                            .references
                            .iter()
                            .filter(|r| r.target == asset.path && r.automatic)
                            .find_map(|r| {
                                let mut path = r.path.clone();
                                path.pop();
                                path.push("slice".into());
                                let table = v
                                    .documents
                                    .get(&r.file)
                                    .and_then(|s| nanatype_theme::editor::parse_document(s).ok())?;
                                let values =
                                    nanatype_theme::editor::value_at(&table, &path)?.as_array()?;
                                let values = values
                                    .iter()
                                    .map(|v| {
                                        v.as_integer()
                                            .map(|i| i as f32)
                                            .or_else(|| v.as_float().map(|f| f as f32))
                                    })
                                    .collect::<Option<Vec<_>>>()?;
                                <[f32; 4]>::try_from(values).ok()
                            })
                    })
                });
                children.push(
                    widget(
                        Stack::column(0.)
                            .height(LengthSpec::Px(220.))
                            .width(LengthSpec::Fill)
                            .with_layout(move |l| {
                                l.position = PositionSpec::Relative;
                                l.paint.background_layers = vec![
                                    BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain),
                                    BackgroundImage::url(kit::checker_url(
                                        ui.chrome_dark.get_untracked(),
                                    )),
                                ];
                            }),
                    )
                    .key("editor-asset-image")
                    .on(move |e: &nana_ui::runtime::SizeChanged| {
                        width.set_if_changed(e.width);
                    })
                    .children(dynamic(
                        move || width.get(),
                        move |width| {
                            let mut lines = Vec::new();
                            if let Some([top, right, bottom, left]) = slice {
                                let [iw, ih] = dimensions.map(|v| v as f32);
                                let scale = (*width / iw).min(220. / ih);
                                let (x, y) = ((*width - iw * scale) / 2., (220. - ih * scale) / 2.);
                                for (x, y, w, h) in [
                                    (x + left * scale, y, 1., ih * scale),
                                    (x + (iw - right) * scale, y, 1., ih * scale),
                                    (x, y + top * scale, iw * scale, 1.),
                                    (x, y + (ih - bottom) * scale, iw * scale, 1.),
                                ] {
                                    lines.push(
                                        widget(
                                            Stack::column(0.)
                                                .width(LengthSpec::Px(w))
                                                .height(LengthSpec::Px(h))
                                                .surface(SemanticColorRole::Accent)
                                                .with_layout(move |l| {
                                                    l.position = PositionSpec::Absolute;
                                                    l.offset_left = Some(LengthSpec::Px(x));
                                                    l.offset_top = Some(LengthSpec::Px(y));
                                                    l.pointer_events =
                                                        Some(PointerEventsSpec::None);
                                                }),
                                        )
                                        .into_any(),
                                    );
                                }
                            }
                            widget(Stack::column(0.)).children(lines).into_any()
                        },
                    ))
                    .into_any(),
                );
            }
            if let Some(family) = asset.font.as_ref().and_then(|f| f.family.clone()) {
                children.push(
                    widget(kit::Type::Body.text(ui.now_t("skin-edit-sample")))
                        .bind(move |t: &mut nana_ui::runtime::Text| {
                            let l = std::sync::Arc::make_mut(&mut t.style.layout);
                            l.text_ext.font_family = Some(family.clone());
                            l.font_size = Some(24.);
                        })
                        .key("editor-asset-font")
                        .into_any(),
                );
            }
            if let Some(pcm) = &asset.pcm {
                children.push(player(
                    ui,
                    format!(
                        "{} ms · {} Hz · {} ch",
                        pcm.duration_ms(),
                        pcm.rate,
                        pcm.channels
                    ),
                ));
            }
            widget(Stack::column(0.).gap_step(kit::gap::step::CONTROL))
                .children(children)
                .into_any()
        },
    )
    .into_any()
}

/// A sound's transport: play, stop, the audition volume and what was decoded.
fn player(ui: Ui, facts: String) -> AnyView {
    use nana_ui::runtime::{RangeChanged, RangeField, RangeInput};
    let mut volume = RangeField::new(
        f64::from(ui.global.audio_gain.get_untracked()) * 100.,
        0.,
        100.,
        1.,
    )
    .size(ControlSize::Small)
    .show_label(false);
    {
        let l = std::sync::Arc::make_mut(&mut volume.style.layout);
        l.width = Some(LengthSpec::Px(VOLUME_W));
        l.flex_shrink = Some(1.);
    }
    widget(
        Stack::row(0.)
            .wrap(true)
            .gap_step(kit::gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .key("editor-asset-player")
    .children((
        widget(super::shell::tool(
            ti::PLAYER_PLAY,
            ui.now_t("pkgedit-play"),
        ))
        .key("editor-asset-play")
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::PackageEditor(Action::PlayAsset))
        }),
        widget(super::shell::tool(
            ti::PLAYER_STOP,
            ui.now_t("pkgedit-stop"),
        ))
        .key("editor-asset-stop")
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::PackageEditor(Action::StopAudio))
        }),
        widget(volume.accessible_name(ui.now_t("pkgedit-volume")))
            .key("editor-asset-volume")
            .on(move |e: &RangeInput| ui.global.audio_gain.set((e.value / 100.) as f32))
            .on(move |e: &RangeChanged| ui.global.audio_gain.set((e.value / 100.) as f32)),
        hint(facts),
    ))
    .into_any()
}

// ---- Artist-mode Assets Library ---------------------------------------------

/// Side panel summary & quick category filters for Artist-mode Assets Library.
pub(crate) fn library_side(ui: Ui, state: LibraryHandles) -> AnyView {
    let proj = ui.proj();
    let cats = [
        (
            AssetFilter::All,
            "pkgedit-assets-filter-all",
            "All",
            ti::FILES,
        ),
        (
            AssetFilter::Images,
            "pkgedit-assets-filter-images",
            "Images",
            ti::PHOTO,
        ),
        (
            AssetFilter::Fonts,
            "pkgedit-assets-filter-fonts",
            "Fonts",
            ti::TYPOGRAPHY,
        ),
        (
            AssetFilter::Audio,
            "pkgedit-assets-filter-audio",
            "Audio",
            ti::MUSIC,
        ),
        (
            AssetFilter::Other,
            "pkgedit-assets-filter-other",
            "Other",
            ti::FILE_CODE,
        ),
    ];

    let body = {
        let state = state.clone();
        dynamic(
            move || {
                (
                    state.rev.get(),
                    (state.read_filter)(),
                    (state.read_unused)(),
                    proj.package_editor.with(|v| {
                        v.as_ref()
                            .map(|v| (v.revision, Arc::as_ptr(&v.files) as usize))
                    }),
                )
            },
            move |(_, active, unused_checked, _)| {
                let Some(view) = view_of(ui) else {
                    return widget(Stack::column(0.)).into_any();
                };
                let local_files: Vec<&FileInfo> = view
                    .files
                    .iter()
                    .filter(|f| f.dependency.is_none() && f.path != nanatype_theme::INTEGRITY_FILE)
                    .collect();
                let btns: Vec<AnyView> = cats
                    .iter()
                    .map(|&(cat, key, fb, icon)| {
                        let count = local_files.iter().filter(|f| cat.matches(f.kind)).count();
                        let label = format!("{} ({count})", tr_or(ui, key, fb));
                        let set_filter = state.set_filter.clone();
                        widget(
                            Button::new(label)
                                .icon(icon)
                                .kind(if *active == cat {
                                    ButtonKind::Selected
                                } else {
                                    ButtonKind::Ghost
                                })
                                .size(ControlSize::Small),
                        )
                        .key(format!("editor-assets-side-filter:{cat:?}"))
                        .on(move |_: &Activate| set_filter(cat))
                        .into_any()
                    })
                    .collect();

                let set_unused = state.set_unused.clone();
                let set_code = state.set_show_code.clone();
                widget(
                    Stack::column(0.)
                        .gap_step(gap::step::TIGHT)
                        .padding_xy(gap::CONTROL, gap::TIGHT)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget({
                        let mut b = Button::new(ui.now_t("pkgedit-import"))
                            .icon(ti::UPLOAD)
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small);
                        Arc::make_mut(&mut b.style.layout).width = Some(LengthSpec::Fill);
                        b
                    })
                    .key("package-editor-import")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::PickFile(FileTarget::ImportProjectAsset));
                    }),
                    kit::rule(),
                    widget(Stack::column(0.).gap_step(gap::step::HAIR)).children(btns),
                    kit::rule(),
                    widget(
                        Switch::new(
                            tr_or(ui, "pkgedit-assets-unused-only", "Unused only"),
                            *unused_checked,
                        )
                        .size(ControlSize::Small),
                    )
                    .key("editor-assets-side-unused")
                    .on(move |e: &ToggleChanged| set_unused(e.checked)),
                    kit::rule(),
                    widget(
                        Button::new(tr_or(ui, "pkgedit-files-view-code", "Files & Code"))
                            .icon(ti::FILE_CODE)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("editor-assets-open-code")
                    .on(move |_: &Activate| set_code(true)),
                ))
                .into_any()
            },
        )
    };

    widget(Stack::fill_column(0.))
        .key("package-editor-files")
        .children((
            super::shell::panel_header(
                tr_or(ui, "pkgedit-assets-title", "Assets Library"),
                (),
            ),
            scroll(body.into_any()),
        ))
        .into_any()
}

/// Center pane for Artist-mode Assets Library: filter tabs, search, visual
/// cards, and one-click quick-apply / file management actions.
pub(crate) fn library_center(ui: Ui, state: LibraryHandles) -> AnyView {
    let proj = ui.proj();
    let renaming = nana_ui::runtime::view::signal(None::<(String, String)>);

    let filter_bar = {
        let state = state.clone();
        dynamic(
            move || (state.rev.get(), (state.read_filter)()),
            move |(_, active)| {
                let active_val = *active;
                let tabs = [
                    (AssetFilter::All, "pkgedit-assets-filter-all", "All"),
                    (AssetFilter::Images, "pkgedit-assets-filter-images", "Images"),
                    (AssetFilter::Fonts, "pkgedit-assets-filter-fonts", "Fonts"),
                    (AssetFilter::Audio, "pkgedit-assets-filter-audio", "Audio"),
                    (AssetFilter::Other, "pkgedit-assets-filter-other", "Other"),
                ];
                let segs = tabs
                    .into_iter()
                    .map(|(cat, key, fb)| {
                        let set_filter = state.set_filter.clone();
                        segmented_option(Arc::<str>::from(tr_or(ui, key, fb)))
                            .selected(move || active_val == cat)
                            .on_select(move || set_filter(cat))
                    })
                    .collect::<Vec<_>>();
                widget(
                    SegmentedControl::new()
                        .label(tr_or(ui, "pkgedit-assets-title", "Assets Library"))
                        .size(ControlSize::Small),
                )
                    .key("editor-assets-filter-tabs")
                    .children(segs)
                    .into_any()
            },
        )
    };

    let read_unused = state.read_unused.clone();
    let set_unused = state.set_unused.clone();
    let rev_unused = state.rev;
    let set_query = state.set_query.clone();
    let set_code = state.set_show_code.clone();
    let top_toolbar = widget(
        Stack::row(0.)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        filter_bar,
        widget(
            Switch::new(
                tr_or(ui, "pkgedit-assets-unused-only", "Unused only"),
                (state.read_unused)(),
            )
            .size(ControlSize::Small),
        )
        .key("editor-assets-unused-only")
        .bind(move |s: &mut Switch| {
            let _ = rev_unused.get();
            s.checked = read_unused();
        })
        .on(move |e: &ToggleChanged| set_unused(e.checked)),
        super::views::input_box(
            180.0,
            widget(
                kit::text_input((state.read_query)())
                    .placeholder(tr_or(ui, "pkgedit-assets-search", "Filter assets…"))
                    .label(tr_or(ui, "pkgedit-assets-search", "Filter assets…"))
                    .size(ControlSize::Small),
            )
            .key("editor-assets-search")
            .on(move |e: &TextChanged| set_query(e.value.to_string())),
        ),
        kit::spacer(),
        widget(
            Button::new(ui.now_t("pkgedit-import"))
                .icon(ti::UPLOAD)
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small),
        )
        .key("editor-assets-import")
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::PickFile(FileTarget::ImportProjectAsset));
        }),
        widget(
            Button::new(tr_or(ui, "pkgedit-files-view-code", "Files & Code"))
                .icon(ti::FILE_CODE)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("editor-assets-switch-code")
        .on(move |_: &Activate| set_code(true)),
    ));

    let content = {
        let state = state.clone();
        dynamic(
            move || {
                (
                    state.rev.get(),
                    (state.read_filter)(),
                    (state.read_unused)(),
                    (state.read_query)(),
                    renaming.get(),
                    proj.package_editor.with(|v| {
                        v.as_ref().map(|v| {
                            (
                                v.revision,
                                v.selected.clone(),
                                Arc::as_ptr(&v.files) as usize,
                                Arc::as_ptr(&v.report) as usize,
                            )
                        })
                    }),
                )
            },
            move |(_, filter, unused_only, query, rename_state, _)| {
            let Some(view) = view_of(ui) else {
                return widget(Stack::column(0.)).into_any();
            };
            let counts = ref_counts(&view);
            let q = query.trim().to_lowercase();
            let dark = ui.chrome_dark.get_untracked();
            let is_skin = view
                .metadata
                .as_ref()
                .is_some_and(|m| m.capabilities.contains(&PackageCapability::Skin));
            let skin_editable = view
                .files
                .iter()
                .any(|f| f.path == MANIFEST && f.editable);
            let manifest_editable = view
                .files
                .iter()
                .any(|f| f.path == PACKAGE_MANIFEST && f.editable);

            let assets: Vec<&FileInfo> = view
                .files
                .iter()
                .filter(|f| {
                    f.dependency.is_none()
                        && f.path != nanatype_theme::INTEGRITY_FILE
                        && !(f.path == PACKAGE_MANIFEST && *filter != AssetFilter::Other)
                })
                .filter(|f| filter.matches(f.kind))
                .filter(|f| !*unused_only || counts.get(&f.path).copied().unwrap_or(0) == 0)
                .filter(|f| q.is_empty() || f.path.to_lowercase().contains(&q))
                .collect();

            let selected_file = view
                .selected
                .as_ref()
                .and_then(|p| view.files.iter().find(|f| &f.path == p))
                .filter(|f| f.dependency.is_none() && f.path != PACKAGE_MANIFEST);

            let selected_panel = match selected_file {
                Some(file) => selected_asset_actions(
                    ui,
                    &view,
                    file,
                    counts.get(&file.path).copied().unwrap_or(0),
                    is_skin,
                    skin_editable,
                    manifest_editable,
                    renaming,
                    rename_state,
                    state.set_show_code.clone(),
                ),
                None => hint(tr_or(
                    ui,
                    "pkgedit-assets-select-hint",
                    "Select an asset card to inspect details and quick actions.",
                )),
            };

            let cards_view = if assets.is_empty() {
                kit::empty_state(
                    tr_or(
                        ui,
                        "pkgedit-assets-none",
                        "No assets match the current filter.",
                    ),
                    None::<(String, Box<dyn Fn() -> Msg + Send + 'static>)>,
                )
            } else {
                let mut grid_cards = Vec::new();
                let mut audio_rows = Vec::new();
                for file in assets {
                    let count = counts.get(&file.path).copied().unwrap_or(0);
                    let selected = view.selected.as_deref() == Some(file.path.as_str());
                    if file.kind == AssetKind::Audio {
                        audio_rows.push(audio_asset_row(ui, file, count, selected));
                    } else {
                        grid_cards.push(visual_asset_card(
                            ui,
                            &view,
                            file,
                            count,
                            selected,
                            dark,
                        ));
                    }
                }
                widget(
                    Stack::column(0.)
                        .gap_step(gap::step::CONTROL)
                        .width(LengthSpec::Fill),
                )
                .children((
                    (!grid_cards.is_empty()).then(|| {
                        widget(
                            Stack::row(0.)
                                .gap_step(gap::step::CONTROL)
                                .wrap(true)
                                .width(LengthSpec::Fill),
                        )
                        .children(grid_cards)
                    }),
                    (!audio_rows.is_empty()).then(|| {
                        widget(
                            Stack::column(0.)
                                .gap_step(gap::step::TIGHT)
                                .width(LengthSpec::Fill),
                        )
                        .children(audio_rows)
                    }),
                ))
                .into_any()
            };

            widget(
                Stack::column(0.)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((selected_panel, kit::rule(), cards_view))
            .into_any()
        },
    )
    };

    widget(
        Stack::fill_column(0.)
            .gap_step(gap::step::CONTROL)
            .padding_xy(gap::CONTROL, gap::TIGHT),
    )
    .key("package-editor-assets-library")
    .children((top_toolbar, scroll(content.into_any())))
    .into_any()
}

fn usage_badge(ui: Ui, count: usize) -> AnyView {
    if count == 0 {
        kit::badge(
            tr_or(ui, "pkgedit-assets-unused-badge", "Unused"),
            Tone::Warning,
        )
    } else {
        let translated = ui.tr("pkgedit-assets-refs-count", &[("count", (count as i64).into())]);
        let label = if translated == "pkgedit-assets-refs-count" {
            format!("{count} refs")
        } else {
            translated
        };
        kit::tag(label)
    }
}

fn visual_asset_card(
    ui: Ui,
    view: &EditorView,
    file: &FileInfo,
    refs_count: usize,
    selected: bool,
    dark: bool,
) -> AnyView {
    let path = file.path.clone();
    let short_name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let preview_box: AnyView = match file.kind {
        AssetKind::Image => {
            if let Some(url) = cached_image_url(view, &path, file.bytes) {
                widget(
                    Stack::column(0.)
                        .width(LengthSpec::Fill)
                        .height(LengthSpec::Px(96.0))
                        .radius(RadiusTier::Sm)
                        .with_layout(move |l| {
                            l.paint.background_layers = vec![
                                BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain),
                                BackgroundImage::url(kit::checker_url(dark)),
                            ];
                        }),
                )
                .into_any()
            } else {
                kit::icon_tile(ti::PHOTO, 48.0, Tone::Neutral)
            }
        }
        AssetKind::Font => {
            let family = cached_font_family(view, &path, file.bytes);
            let specimen = tr_or(ui, "pkgedit-assets-font-specimen", "Aa 永 123");
            widget(
                Stack::column(0.)
                    .width(LengthSpec::Fill)
                    .height(LengthSpec::Px(96.0))
                    .align(AlignSpec::Center)
                    .padding_step(inset::step::PANEL, inset::step::ROW_Y)
                    .radius(RadiusTier::Sm)
                    .surface(SemanticColorRole::Subtle),
            )
            .children(
                widget(Type::Title.text(specimen)).bind(move |t: &mut Text| {
                    let l = Arc::make_mut(&mut t.style.layout);
                    l.font_size = Some(26.0);
                    if let Some(ref fam) = family {
                        l.text_ext.font_family = Some(fam.clone());
                    }
                }),
            )
            .into_any()
        }
        _ => {
            let glyph = match file.kind {
                AssetKind::Shader | AssetKind::Lua => ti::FILE_CODE,
                AssetKind::Data(_) => ti::DATABASE,
                _ => ti::FILE,
            };
            widget(
                Stack::column(0.)
                    .width(LengthSpec::Fill)
                    .height(LengthSpec::Px(72.0))
                    .align(AlignSpec::Center),
            )
            .children(kit::icon_tile(glyph, 40.0, Tone::Neutral))
            .into_any()
        }
    };

    let select_path = path.clone();
    widget(
        kit::card_frame(RadiusTier::Md)
            .width(LengthSpec::Px(212.0))
            .gap_step(gap::step::TIGHT)
            .padding_step(inset::step::PANEL, inset::step::ROW_Y)
            .surface(if selected {
                SemanticColorRole::Selected
            } else {
                SemanticColorRole::Surface
            }),
    )
    .key(node_key("editor-asset-card", &path))
    .children((
        preview_box,
        widget(Type::Strong.text(short_name).truncating()),
        widget(Type::Caption.text(format!("{} · {} B", file.format, file.bytes)).truncating()),
        widget(
            Stack::row(0.)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            usage_badge(ui, refs_count),
            kit::spacer(),
            widget(
                Button::new(ui.now_t("pkgedit-open"))
                    .kind(if selected {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Ghost
                    })
                    .size(ControlSize::Small),
            )
            .key(node_key("editor-asset-select", &path))
            .on_cx(send(move || Action::Select(select_path.clone()))),
        )),
    ))
    .into_any()
}

fn audio_asset_row(ui: Ui, file: &FileInfo, refs_count: usize, selected: bool) -> AnyView {
    let path = file.path.clone();
    let play_path = path.clone();
    let select_path = path.clone();
    widget(
        kit::card_frame(RadiusTier::Md)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::PANEL, inset::step::BAR_Y)
            .surface(if selected {
                SemanticColorRole::Selected
            } else {
                SemanticColorRole::Surface
            }),
    )
    .key(node_key("editor-asset-card", &path))
    .children(
        widget(
            Stack::row(0.)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .wrap(true)
                .width(LengthSpec::Fill),
        )
        .children((
            kit::icon_tile(ti::MUSIC, kit::icon::MD, Tone::Neutral),
            widget(kit::grow_column(gap::HAIR)).children((
                widget(Type::Strong.text(path.clone()).truncating()),
                widget(Type::Caption.text(format!("{} · {} B", file.format, file.bytes))),
            )),
            usage_badge(ui, refs_count),
            widget(tool(ti::PLAYER_PLAY, ui.now_t("pkgedit-play")))
                .key(node_key("editor-asset-audition", &path))
                .on_cx(send(move || Action::Audition(play_path.clone()))),
            widget(tool(ti::PLAYER_STOP, ui.now_t("pkgedit-stop")))
                .on_cx(send(|| Action::StopAudio)),
            widget(
                Button::new(ui.now_t("pkgedit-open"))
                    .kind(if selected {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Ghost
                    })
                    .size(ControlSize::Small),
            )
            .key(node_key("editor-asset-select", &path))
            .on_cx(send(move || Action::Select(select_path.clone()))),
        )),
    )
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn selected_asset_actions(
    ui: Ui,
    view: &EditorView,
    file: &FileInfo,
    refs_count: usize,
    is_skin: bool,
    skin_editable: bool,
    manifest_editable: bool,
    renaming: nana_ui::runtime::view::Signal<Option<(String, String)>>,
    rename_state: &Option<(String, String)>,
    set_show_code: Arc<dyn Fn(bool) + Send + Sync>,
) -> AnyView {
    let path = file.path.clone();
    let can_modify_file =
        !file.protected && file.dependency.is_none() && view.seal == Ok(None) && path != PACKAGE_MANIFEST;

    let mut quick_actions: Vec<AnyView> = Vec::new();
    match file.kind {
        AssetKind::Image => {
            if is_skin && skin_editable {
                // 1. Use as Dialogue 9-slice Frame + open 9-slice editor
                let ns_path = path.clone();
                let open_ns = ui;
                quick_actions.push(
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-assets-apply-9slice",
                            "Use as Dialogue 9-slice Frame",
                        ))
                        .icon(ti::BORDER_ALL)
                        .kind(ButtonKind::Primary)
                        .size(ControlSize::Small),
                    )
                    .key("editor-asset-apply-9slice")
                    .on_cx(move |_, _: &Activate, cx| {
                        let ops = vec![
                            (
                                vec!["dialogue".into(), "box".into(), "frame".into(), "image".into()],
                                Some(quoted(&ns_path)),
                                false,
                            ),
                            (
                                vec!["dialogue".into(), "box".into(), "frame".into(), "slice".into()],
                                Some("[16, 16, 16, 16]".into()),
                                false,
                            ),
                        ];
                        cx.dispatch_program_all(Msg::PackageEditor(Action::BatchDeclarations {
                            file: MANIFEST.into(),
                            ops,
                        }));
                        super::set_nine_slice_target(
                            open_ns,
                            Some(NineSliceTarget {
                                file: MANIFEST.into(),
                                path: vec!["dialogue".into(), "box".into(), "frame".into()],
                                label_key: "pkgedit-9s-title".into(),
                            }),
                        );
                    })
                    .into_any(),
                );

                // 2. Add as Decor
                let decor_path = path.clone();
                let [w, h] = image_dimensions(view, &path, file.bytes);
                let scale = (200.0 / w.max(h).max(1.0)).min(1.0);
                let decor_size = [(w * scale).round().max(16.0), (h * scale).round().max(16.0)];
                quick_actions.push(
                    widget(
                        Button::new(tr_or(ui, "pkgedit-assets-apply-decor", "Add as Decor"))
                            .icon(ti::SPARKLES)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("editor-asset-apply-decor")
                    .on_cx(send(move || Action::AddDecorPreset {
                        target: vec!["dialogue".into()],
                        preset: DecorPresetKind::Image {
                            path: decor_path.clone(),
                            size: decor_size,
                        },
                    }))
                    .into_any(),
                );

                // 3. Set as Portrait
                let portrait_path = path.clone();
                quick_actions.push(
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-assets-apply-portrait",
                            "Set as Portrait",
                        ))
                        .icon(ti::USER_CIRCLE)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                    )
                    .key("editor-asset-apply-portrait")
                    .on_cx(send(move || Action::SetDeclaration {
                        file: MANIFEST.into(),
                        path: vec!["dialogue".into(), "portrait".into(), "image".into()],
                        value: Some(quoted(&portrait_path)),
                        unbind: false,
                    }))
                    .into_any(),
                );
            }
            if manifest_editable {
                // 4. Set as Cover
                let cover_path = path.clone();
                quick_actions.push(
                    widget(
                        Button::new(tr_or(ui, "pkgedit-assets-apply-cover", "Set as Cover"))
                            .icon(ti::PHOTO)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("editor-asset-apply-cover")
                    .on_cx(send(move || Action::SetDeclaration {
                        file: PACKAGE_MANIFEST.into(),
                        path: vec!["preview".into()],
                        value: Some(quoted(&cover_path)),
                        unbind: false,
                    }))
                    .into_any(),
                );
            }
        }
        AssetKind::Font if is_skin && skin_editable => {
            for (role, key, fb) in [
                ("body", "pkgedit-assets-apply-font-body", "Set as Body Font"),
                ("name", "pkgedit-assets-apply-font-name", "Set as Name Font"),
                (
                    "accent",
                    "pkgedit-assets-apply-font-accent",
                    "Set as Accent Font",
                ),
            ] {
                let font_path = path.clone();
                quick_actions.push(
                    widget(
                        Button::new(tr_or(ui, key, fb))
                            .icon(ti::TYPOGRAPHY)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key(format!("editor-asset-apply-font-{role}"))
                    .on_cx(send(move || Action::SetDeclaration {
                        file: MANIFEST.into(),
                        path: vec!["fonts".into(), role.into(), "file".into()],
                        value: Some(quoted(&font_path)),
                        unbind: false,
                    }))
                    .into_any(),
                );
            }
        }
        _ => {
            if file.kind.text() {
                quick_actions.push(
                    widget(
                        Button::new(tr_or(ui, "pkgedit-files-view-code", "Files & Code"))
                            .icon(ti::FILE_CODE)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .on(move |_: &Activate| set_show_code(true))
                    .into_any(),
                );
            }
        }
    }

    // File management actions: Replace, Rename, Delete
    let mut file_actions: Vec<AnyView> = Vec::new();
    if can_modify_file {
        file_actions.push(
            widget(
                Button::new(ui.now_t("pkgedit-replace"))
                    .icon(ti::REPLACE)
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("editor-asset-replace")
            .on_cx(send(|| Action::ReplaceFile))
            .into_any(),
        );
        let ren_from = path.clone();
        let is_renaming = rename_state.as_ref().is_some_and(|(f, _)| f == &path);
        file_actions.push(
            widget(
                Button::new(ui.now_t("pkgedit-rename"))
                    .icon(ti::CURSOR_TEXT)
                    .kind(if is_renaming {
                        ButtonKind::Selected
                    } else {
                        ButtonKind::Ghost
                    })
                    .size(ControlSize::Small),
            )
            .key("editor-asset-rename")
            .on(move |_: &Activate| {
                if is_renaming {
                    renaming.set(None);
                } else {
                    renaming.set(Some((ren_from.clone(), ren_from.clone())));
                }
            })
            .into_any(),
        );
        let del_path = path.clone();
        let refs_text = format_references(ui, view, &path).join("\n");
        let question = if refs_text.is_empty() {
            ui.now_t("pkgedit-remove-question")
        } else {
            format!("{}\n{refs_text}", ui.now_t("pkgedit-remove-question"))
        };
        file_actions.push(confirm(
            *ui,
            question,
            ui.now_t("pkgedit-remove"),
            move |armed| {
                widget(
                    Button::new(ui.now_t("pkgedit-remove"))
                        .icon(ti::TRASH)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("editor-asset-delete")
                .on(move |_: &Activate| armed.set(true))
                .into_any()
            },
            move || Msg::PackageEditor(Action::Remove(del_path.clone())),
        ));
    }

    let rename_row = rename_state
        .as_ref()
        .filter(|(from, _)| from == &path)
        .map(|(from, to)| {
            let from_c = from.clone();
            let from_s = from.clone();
            let refs = format_references(ui, view, from);
            widget(Stack::column(0.).gap_step(gap::step::HAIR).width(LengthSpec::Fill))
                .children((
                    widget(
                        Stack::row(0.)
                            .gap_step(gap::step::TIGHT)
                            .align(AlignSpec::Center)
                            .wrap(true)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        super::views::input_box(
                            260.0,
                            widget(
                                kit::text_input(to.clone())
                                    .label(tr_or(ui, "pkgedit-assets-rename-label", "New path"))
                                    .placeholder(ui.now_t("pkgedit-file-target"))
                                    .size(ControlSize::Small),
                            )
                            .key("editor-asset-rename-input")
                            .on(move |e: &TextChanged| {
                                renaming.set(Some((from_c.clone(), e.value.to_string())));
                            })
                            .on_cx(move |_, e: &TextSubmitted, cx| {
                                let next = e.value.trim().to_owned();
                                if !next.is_empty() && next != from_s {
                                    renaming.set(None);
                                    cx.dispatch_program_all(Msg::PackageEditor(
                                        Action::RenameFile {
                                            from: from_s.clone(),
                                            to: next,
                                        },
                                    ));
                                }
                            }),
                        ),
                        widget(tool(ti::X, ui.now_t("common-cancel")))
                            .on(move |_: &Activate| renaming.set(None)),
                    )),
                    (!refs.is_empty()).then(|| widget(readable(refs.join("\n")))),
                ))
        });

    widget(
        kit::panel()
            .width(LengthSpec::Fill)
            .gap_step(gap::step::TIGHT),
    )
    .key("editor-asset-selected")
    .children((
        widget(
            Stack::row(0.)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .wrap(true)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(Text::new(path).style(Type::Strong.mono()).truncating()),
            usage_badge(ui, refs_count),
            widget(Type::Caption.text(format!("{} · {} B", file.format, file.bytes))),
        )),
        preview(ui),
        (!quick_actions.is_empty()).then(|| {
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(quick_actions)
        }),
        (!file_actions.is_empty()).then(|| {
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(file_actions)
        }),
        rename_row,
    ))
    .into_any()
}
