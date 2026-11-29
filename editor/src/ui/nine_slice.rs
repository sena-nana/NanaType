//! Interactive 9-slice editor: zoomable checkerboard image with 4 draggable
//! guide lines, keyboard Tab/Arrow stepping, dual live stretch previews, and
//! single-transaction Undo commits.

use crate::ui::properties::schema::NineSliceTarget;
use crate::ui::{Ui, controls::hint, kit, properties, views};
use crate::{msg::Msg, session::Action};
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::scene_contract::TypeBehavior;
use nana_ui::runtime::view::{
    AnyView, IntoView, StyledComponent, dynamic, entity_ref, on_mount, segmented_option, signal,
    widget,
};
use nana_ui::runtime::{
    AccessibilityRole, AccessibilityState, Activate, AppContext, Button, ComponentView, Dialog,
    Entity, FrameworkError, InteractionState, MutationQueue, NodeKind, NodePointer,
    NodePointerHooks, NodeStyle, NumberChanged, NumberInput, OverlayHost, ScrollAxes, ScrollView,
    SegmentedControl, StableNodeId, Stack, Switch, ToggleChanged, UiWorld,
};
use nana_ui::{ButtonKind, KeyState};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BorderImageSlice, BorderImageSpec, ControlSize,
    DialogSize, LengthSpec, PositionSpec, RadiusTier, SemanticColorRole,
};
use nanatype_theme::{
    NineSlice, TomlTable,
    editor::{self, PropertyValue as Value},
};
use std::sync::{Arc, Mutex};

/// Hit-test tolerance around each slice line in logical px.
pub const HIT_TOLERANCE_PX: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    Fit,
    X1,
    X2,
    X4,
}

impl ZoomMode {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Fit, "fit"),
        (Self::X1, "100%"),
        (Self::X2, "200%"),
        (Self::X4, "400%"),
    ];

    pub fn factor(self, fit_scale: f32) -> f32 {
        match self {
            Self::Fit => fit_scale,
            Self::X1 => 1.0,
            Self::X2 => 2.0,
            Self::X4 => 4.0,
        }
    }
}

/// Clamp `slice = [top, right, bottom, left]` against `[img_w, img_h]` so
/// opposing guide lines can never cross. When `active_edge` is `Some(i)`, that
/// edge yields to its opposite edge rather than pushing it.
pub fn clamp_slice(
    mut slice: [u32; 4],
    img_w: u32,
    img_h: u32,
    active_edge: Option<usize>,
) -> [u32; 4] {
    let w = img_w.max(1);
    let h = img_h.max(1);
    slice[0] = slice[0].min(h);
    slice[2] = slice[2].min(h);
    slice[1] = slice[1].min(w);
    slice[3] = slice[3].min(w);

    match active_edge {
        Some(0) => slice[0] = slice[0].min(h.saturating_sub(slice[2])),
        Some(2) => slice[2] = slice[2].min(h.saturating_sub(slice[0])),
        _ => {
            if slice[0] + slice[2] > h {
                let excess = slice[0] + slice[2] - h;
                slice[2] = slice[2].saturating_sub(excess);
            }
        }
    }
    match active_edge {
        Some(1) => slice[1] = slice[1].min(w.saturating_sub(slice[3])),
        Some(3) => slice[3] = slice[3].min(w.saturating_sub(slice[1])),
        _ => {
            if slice[1] + slice[3] > w {
                let excess = slice[1] + slice[3] - w;
                slice[3] = slice[3].saturating_sub(excess);
            }
        }
    }
    slice
}

/// Compute a 20% slice for each edge (`[h/5, w/5, h/5, w/5]`), clamped safely.
pub fn auto_20_percent_slice(img_w: u32, img_h: u32) -> [u32; 4] {
    let w = img_w.max(1);
    let h = img_h.max(1);
    let v = (h / 5).max(u32::from(h >= 5));
    let hz = (w / 5).max(u32::from(w >= 5));
    clamp_slice([v, hz, v, hz], w, h, None)
}

/// Adjust one edge (`0=top, 1=right, 2=bottom, 3=left`) by signed `delta_px`
/// in image pixels, clamping against the opposite edge.
pub fn nudge_slice(slice: [u32; 4], edge: usize, delta_px: i32, img_w: u32, img_h: u32) -> [u32; 4] {
    if edge >= 4 {
        return slice;
    }
    let mut next = slice;
    let cur = next[edge] as i64;
    let updated = (cur + i64::from(delta_px)).max(0) as u32;
    next[edge] = updated;
    clamp_slice(next, img_w, img_h, Some(edge))
}

/// Find the closest guide line (`0=top, 1=right, 2=bottom, 3=left`) within
/// `HIT_TOLERANCE_PX` of `(local_x, local_y)` inside the drawn image box.
pub fn hit_test_edge(
    local_x: f32,
    local_y: f32,
    disp_w: f32,
    disp_h: f32,
    slice: [u32; 4],
    img_w: u32,
    img_h: u32,
) -> Option<usize> {
    let sx = disp_w / img_w.max(1) as f32;
    let sy = disp_h / img_h.max(1) as f32;
    let lines = [
        (0usize, (local_y - slice[0] as f32 * sy).abs()),
        (1usize, (local_x - (disp_w - slice[1] as f32 * sx)).abs()),
        (2usize, (local_y - (disp_h - slice[2] as f32 * sy)).abs()),
        (3usize, (local_x - slice[3] as f32 * sx).abs()),
    ];
    lines
        .into_iter()
        .filter(|(_, d)| *d <= HIT_TOLERANCE_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(idx, _)| idx)
}

/// Convert pointer coordinates inside the drawn image box to a clamped slice
/// value for `edge`.
pub fn slice_from_pointer(
    edge: usize,
    local_x: f32,
    local_y: f32,
    disp_w: f32,
    disp_h: f32,
    current: [u32; 4],
    img_w: u32,
    img_h: u32,
) -> [u32; 4] {
    let sx = (disp_w / img_w.max(1) as f32).max(1e-4);
    let sy = (disp_h / img_h.max(1) as f32).max(1e-4);
    let px_x = (local_x / sx).clamp(0.0, img_w.max(1) as f32);
    let px_y = (local_y / sy).clamp(0.0, img_h.max(1) as f32);
    let mut next = current;
    match edge {
        0 => next[0] = px_y.round() as u32,
        1 => next[1] = (img_w.max(1) as f32 - px_x).round().max(0.0) as u32,
        2 => next[2] = (img_h.max(1) as f32 - px_y).round().max(0.0) as u32,
        3 => next[3] = px_x.round() as u32,
        _ => {}
    }
    clamp_slice(next, img_w, img_h, Some(edge))
}

fn read_nine_slice(effective: &TomlTable, path: &[String]) -> NineSlice {
    let mut out = NineSlice {
        image: String::new(),
        slice: [16, 16, 16, 16],
        fill: true,
        scale: 1.0,
        repeat: false,
        layout_inset: true,
    };
    let Some(t) = editor::value_at(effective, path).and_then(Value::as_table) else {
        return out;
    };
    if let Some(img) = t.get("image").and_then(Value::as_str) {
        out.image = img.to_owned();
    }
    if let Some(arr) = t.get("slice").and_then(Value::as_array)
        && arr.len() == 4
    {
        for i in 0..4 {
            if let Some(v) = arr[i]
                .as_integer()
                .map(|v| v.max(0) as u32)
                .or_else(|| arr[i].as_float().map(|v| v.max(0.0).round() as u32))
            {
                out.slice[i] = v;
            }
        }
    }
    if let Some(fill) = t.get("fill").and_then(Value::as_bool) {
        out.fill = fill;
    }
    if let Some(scale) = t
        .get("scale")
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
    {
        out.scale = scale as f32;
    }
    if let Some(repeat) = t.get("repeat").and_then(Value::as_bool) {
        out.repeat = repeat;
    }
    if let Some(layout_inset) = t.get("layout_inset").and_then(Value::as_bool) {
        out.layout_inset = layout_inset;
    }
    out
}

fn resolve_image(ui: Ui, rel_path: &str) -> Option<(String, [u32; 2])> {
    if rel_path.trim().is_empty() {
        return None;
    }
    let view = views::view_of(ui)?;
    let url = view.report.urls.get(&format!("skin:{rel_path}")).cloned();
    let bytes = view
        .report
        .files
        .as_ref()
        .and_then(|f| f.read(rel_path).ok());
    let dims = bytes
        .as_ref()
        .and_then(|b| nanatype_frame::assets::decode_image(b, 8192, 128 * 1024 * 1024).ok())
        .map(|img| [img.width().max(1), img.height().max(1)])
        .unwrap_or([128, 128]);
    let resolved_url = url.or_else(|| {
        let bytes = bytes.as_ref()?;
        nanatype_frame::media::global().and_then(|m| m.bytes_url(rel_path, bytes))
    })?;
    Some((resolved_url, dims))
}

fn commit_slice_msg(file: &str, base_path: &[String], slice: [u32; 4]) -> Msg {
    let mut path = base_path.to_vec();
    path.push("slice".into());
    Msg::PackageEditor(Action::SetDeclaration {
        file: file.to_owned(),
        path,
        value: Some(format!(
            "[{}, {}, {}, {}]",
            slice[0], slice[1], slice[2], slice[3]
        )),
        unbind: false,
    })
}

fn commit_field_msg(file: &str, base_path: &[String], field: &str, value_toml: String) -> Msg {
    let mut path = base_path.to_vec();
    path.push(field.into());
    Msg::PackageEditor(Action::SetDeclaration {
        file: file.to_owned(),
        path,
        value: Some(value_toml),
        unbind: false,
    })
}

fn project_custom_node(
    id: StableNodeId,
    world: &UiWorld,
    mutations: &mut MutationQueue,
    style: &NodeStyle,
    interaction: InteractionState,
    accessibility: AccessibilityState,
) {
    if world.node_style(id) != Some(style) {
        mutations.set_style(id, style.clone());
    }
    if world.interaction(id) != Some(interaction) {
        mutations.set_interaction(id, interaction);
    }
    if world.accessibility(id).as_deref() != Some(&accessibility) {
        mutations.set_accessibility(id, accessibility);
    }
}

// ---------------------------------------------------------------------------
// Interactive drag surface (NodePointerHooks on a transparent ComponentView)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct DragSession {
    edge: usize,
    initial_slice: [u32; 4],
}

#[derive(Clone)]
struct SliceCanvasState {
    img_w: u32,
    img_h: u32,
    disp_w: f32,
    disp_h: f32,
    file: String,
    base_path: Vec<String>,
    live_slice: nana_ui::runtime::view::Signal<[u32; 4]>,
    hovered_edge: nana_ui::runtime::view::Signal<Option<usize>>,
    active_edge: nana_ui::runtime::view::Signal<Option<usize>>,
    drag: Arc<Mutex<Option<DragSession>>>,
}

#[derive(Clone)]
struct SliceCanvas {
    state: SliceCanvasState,
    style: NodeStyle,
}

impl PartialEq for SliceCanvas {
    fn eq(&self, other: &Self) -> bool {
        self.state.img_w == other.state.img_w
            && self.state.img_h == other.state.img_h
            && self.state.disp_w == other.state.disp_w
            && self.state.disp_h == other.state.disp_h
            && self.state.file == other.state.file
            && self.state.base_path == other.state.base_path
    }
}

impl SliceCanvas {
    fn new(state: SliceCanvasState) -> Self {
        let mut style = NodeStyle::default();
        let l = Arc::make_mut(&mut style.layout);
        l.position = PositionSpec::Absolute;
        l.offset_left = Some(LengthSpec::Px(0.0));
        l.offset_top = Some(LengthSpec::Px(0.0));
        l.width = Some(LengthSpec::Px(state.disp_w));
        l.height = Some(LengthSpec::Px(state.disp_h));
        Self { state, style }
    }
}

fn canvas_pressed(
    cx: &mut AppContext,
    entity: Entity<SliceCanvas>,
    pointer: NodePointer,
) -> Result<bool, FrameworkError> {
    if pointer.button != 0 {
        return Ok(false);
    }
    let state = cx.read(entity, |c| c.state.clone())?;
    let current = state.live_slice.get_untracked();
    let Some(edge) = hit_test_edge(
        pointer.x,
        pointer.y,
        state.disp_w,
        state.disp_h,
        current,
        state.img_w,
        state.img_h,
    ) else {
        return Ok(false);
    };
    *state.drag.lock().unwrap_or_else(|e| e.into_inner()) = Some(DragSession {
        edge,
        initial_slice: current,
    });
    state.active_edge.set(Some(edge));
    let next = slice_from_pointer(
        edge,
        pointer.x,
        pointer.y,
        state.disp_w,
        state.disp_h,
        current,
        state.img_w,
        state.img_h,
    );
    state.live_slice.set_if_changed(next);
    Ok(true)
}

fn canvas_moved(
    cx: &mut AppContext,
    entity: Entity<SliceCanvas>,
    pointer: NodePointer,
) -> Result<bool, FrameworkError> {
    let state = cx.read(entity, |c| c.state.clone())?;
    let drag = state.drag.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(drag) = drag {
        let current = state.live_slice.get_untracked();
        let next = slice_from_pointer(
            drag.edge,
            pointer.x,
            pointer.y,
            state.disp_w,
            state.disp_h,
            current,
            state.img_w,
            state.img_h,
        );
        state.live_slice.set_if_changed(next);
        return Ok(true);
    }
    let current = state.live_slice.get_untracked();
    let hit = hit_test_edge(
        pointer.x,
        pointer.y,
        state.disp_w,
        state.disp_h,
        current,
        state.img_w,
        state.img_h,
    );
    state.hovered_edge.set_if_changed(hit);
    Ok(false)
}

fn canvas_released(
    cx: &mut AppContext,
    entity: Entity<SliceCanvas>,
    _pointer: NodePointer,
) -> Result<bool, FrameworkError> {
    let state = cx.read(entity, |c| c.state.clone())?;
    let Some(drag) = state.drag.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return Ok(false);
    };
    state.active_edge.set(None);
    let final_slice = state.live_slice.get_untracked();
    if final_slice != drag.initial_slice {
        cx.update_component(entity, |c, view_cx| {
            view_cx.dispatch_program_all(commit_slice_msg(
                &c.state.file,
                &c.state.base_path,
                final_slice,
            ));
        })?;
    }
    Ok(true)
}

fn canvas_left(cx: &mut AppContext, entity: Entity<SliceCanvas>) -> Result<(), FrameworkError> {
    let state = cx.read(entity, |c| c.state.clone())?;
    state.hovered_edge.set_if_changed(None);
    if let Some(drag) = state.drag.lock().unwrap_or_else(|e| e.into_inner()).take() {
        state.active_edge.set(None);
        state.live_slice.set_if_changed(drag.initial_slice);
    }
    Ok(())
}

static SLICE_CANVAS_POINTER: NodePointerHooks<SliceCanvas> = NodePointerHooks {
    moved: canvas_moved,
    left: canvas_left,
    pressed: canvas_pressed,
    released: canvas_released,
    wheel: |_, _, _| Ok(false),
};

impl ComponentView for SliceCanvas {
    const TYPE_ID: Option<&'static str> = None;

    const BEHAVIOR: TypeBehavior<Self> = {
        let mut b = TypeBehavior::NONE;
        b.pointer = Some(&SLICE_CANVAS_POINTER);
        b
    };

    fn share_layouts(&mut self, share: &mut dyn FnMut(&mut Arc<nana_ui_core::LayoutStyle>)) {
        share(&mut self.style.layout);
    }

    fn node_kind(&self) -> NodeKind {
        NodeKind::Element {
            tag: "nine-slice-canvas".into(),
        }
    }

    fn project(&self, id: StableNodeId, world: &UiWorld, mutations: &mut MutationQueue) {
        project_custom_node(
            id,
            world,
            mutations,
            &self.style,
            InteractionState {
                pointer_events: true,
                focusable: false,
            },
            AccessibilityState {
                role: AccessibilityRole::Generic,
                label: Some(Arc::from("Nine-slice canvas")),
                ..AccessibilityState::default()
            },
        );
    }
}

/// Focusable handle for keyboard Tab + Arrow nudging (`±1px`, `Shift+Arrow ±8px`)
/// on a single slice edge (`0=top, 1=right, 2=bottom, 3=left`).
#[derive(Clone, PartialEq)]
struct SliceKeyHandle {
    label: Arc<str>,
    file: String,
    base_path: Vec<String>,
    pending_commit: Option<[u32; 4]>,
    pending_signal: Option<nana_ui::runtime::view::Signal<Option<[u32; 4]>>>,
    style: NodeStyle,
}

impl SliceKeyHandle {
    fn new(
        label: impl Into<Arc<str>>,
        file: String,
        base_path: Vec<String>,
        pending_signal: nana_ui::runtime::view::Signal<Option<[u32; 4]>>,
    ) -> Self {
        Self {
            label: label.into(),
            file,
            base_path,
            pending_commit: None,
            pending_signal: Some(pending_signal),
            style: NodeStyle::default(),
        }
    }
}

fn handle_lifecycle(
    cx: &mut AppContext,
    entity: Entity<SliceKeyHandle>,
) -> Result<(), FrameworkError> {
    let has_pending = cx.read(entity, |h| h.pending_commit.is_some())?;
    if !has_pending {
        return Ok(());
    }
    cx.update_component(entity, |h, view_cx| {
        if let Some(slice) = h.pending_commit.take() {
            if let Some(sig) = h.pending_signal {
                sig.set_if_changed(None);
            }
            view_cx.dispatch_program_all(commit_slice_msg(&h.file, &h.base_path, slice));
        }
    })
}

impl ComponentView for SliceKeyHandle {
    const TYPE_ID: Option<&'static str> = None;

    const BEHAVIOR: TypeBehavior<Self> = {
        let mut b = TypeBehavior::NONE;
        b.lifecycle = Some(handle_lifecycle);
        b
    };

    fn share_layouts(&mut self, share: &mut dyn FnMut(&mut Arc<nana_ui_core::LayoutStyle>)) {
        share(&mut self.style.layout);
    }

    fn node_kind(&self) -> NodeKind {
        NodeKind::Element {
            tag: "nine-slice-handle".into(),
        }
    }

    fn project(&self, id: StableNodeId, world: &UiWorld, mutations: &mut MutationQueue) {
        project_custom_node(
            id,
            world,
            mutations,
            &self.style,
            InteractionState {
                pointer_events: false,
                focusable: true,
            },
            AccessibilityState {
                role: AccessibilityRole::Slider,
                label: Some(Arc::clone(&self.label)),
                ..AccessibilityState::default()
            },
        );
    }
}

fn live_stretch_preview(
    label: String,
    width: f32,
    height: f32,
    url: String,
    dark: bool,
    live_slice: nana_ui::runtime::view::Signal<[u32; 4]>,
    spec: NineSlice,
) -> AnyView {
    let tile = widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(width))
            .height(LengthSpec::Px(height))
            .with_layout(move |l| {
                l.paint.background_layers = vec![BackgroundImage::url(kit::checker_url(dark))];
            }),
    )
    .bind(move |s: &mut Stack| {
        let slice = live_slice.get();
        let mut bi = BorderImageSpec::from_source(BackgroundImage::url(url.clone()));
        bi.slice = slice.map(|v| BorderImageSlice::Number(v as f32));
        bi.fill = spec.fill;
        let l = Arc::make_mut(&mut s.node_style_mut().layout);
        l.paint.border_image = Some(bi);
        let widths = slice.map(|v| v as f32 * spec.scale);
        l.border_sides.top_width = Some(widths[0]);
        l.border_sides.right_width = Some(widths[1]);
        l.border_sides.bottom_width = Some(widths[2]);
        l.border_sides.left_width = Some(widths[3]);
    });
    widget(Stack::column(0.0).gap_step(kit::gap::step::HAIR))
        .children((
            widget(kit::Type::Caption.text(label).truncating()),
            tile,
        ))
        .into_any()
}

/// Interactive 9-slice editor panel. `compact = true` scales layout for inline
/// inspector display; `compact = false` uses full modal sizing (`320×90` + `140×120`).
pub fn editor_panel(ui: Ui, target: NineSliceTarget, compact: bool) -> AnyView {
    let proj = ui.proj();
    let zoom = signal(ZoomMode::Fit);
    let locked = signal(false);
    let hovered_edge = signal(None::<usize>);
    let active_edge = signal(None::<usize>);

    dynamic(
        move || {
            let ver = proj.package_editor.with(|v| v.as_ref().map(|v| v.revision));
            (ver, zoom.get(), target.clone())
        },
        move |(_, zoom_mode, target)| {
            let Some(view) = views::view_of(ui) else {
                return hint(String::new());
            };
            let (effective, _) = match properties::effective(&view, &target.file) {
                Ok(v) => v,
                Err(e) => return hint(e),
            };
            let editable = view
                .files
                .iter()
                .any(|f| f.path == target.file && f.editable);
            let spec = read_nine_slice(&effective, &target.path);
            let Some((url, [img_w, img_h])) = resolve_image(ui, &spec.image) else {
                return widget(kit::panel().width(LengthSpec::Fill))
                    .key("editor-nine-slice-empty")
                    .children(hint(properties::tr(ui, "pkgedit-9s-no-image")))
                    .into_any();
            };

            let clamped_init = clamp_slice(spec.slice, img_w, img_h, None);
            let live_slice = signal(clamped_init);
            let box_w = if compact { 240.0_f32 } else { 420.0_f32 };
            let box_h = if compact { 168.0_f32 } else { 280.0_f32 };
            let fit_scale = (box_w / img_w.max(1) as f32)
                .min(box_h / img_h.max(1) as f32)
                .clamp(0.1, 16.0);
            let factor = zoom_mode.factor(fit_scale);
            let disp_w = (img_w as f32 * factor).max(24.0);
            let disp_h = (img_h as f32 * factor).max(24.0);

            let dark = ui.chrome_dark.get_untracked();
            let drag = Arc::new(Mutex::new(None));
            let canvas_state = SliceCanvasState {
                img_w,
                img_h,
                disp_w,
                disp_h,
                file: target.file.clone(),
                base_path: target.path.clone(),
                live_slice,
                hovered_edge,
                active_edge,
                drag,
            };

            let mut handles = Vec::with_capacity(4);
            let edge_names = [
                properties::tr(ui, "pkgedit-edge-top"),
                properties::tr(ui, "pkgedit-edge-right"),
                properties::tr(ui, "pkgedit-edge-bottom"),
                properties::tr(ui, "pkgedit-edge-left"),
            ];
            for edge in 0..4usize {
                let handle_ref = entity_ref::<SliceKeyHandle>();
                let pending_sig = signal(None::<[u32; 4]>);
                on_mount(move |cx| {
                    if let Some(ent) = handle_ref.get() {
                        let _ = cx.on_key(ent, move |key| {
                            if !editable || key.state != KeyState::Pressed {
                                return false;
                            }
                            let step = if key.modifiers.shift { 8 } else { 1 };
                            let delta = match (edge, key.physical.0.as_ref()) {
                                (0, "ArrowDown") | (2, "ArrowUp") => step,
                                (0, "ArrowUp") | (2, "ArrowDown") => -step,
                                (3, "ArrowRight") | (1, "ArrowLeft") => step,
                                (3, "ArrowLeft") | (1, "ArrowRight") => -step,
                                _ => return false,
                            };
                            let cur = live_slice.get_untracked();
                            let next = nudge_slice(cur, edge, delta, img_w, img_h);
                            if next != cur {
                                live_slice.set(next);
                                pending_sig.set(Some(next));
                            }
                            true
                        });
                    }
                });
                let sx = disp_w / img_w.max(1) as f32;
                let sy = disp_h / img_h.max(1) as f32;
                let is_horiz = edge == 0 || edge == 2;
                let mut h_view = SliceKeyHandle::new(
                    edge_names[edge].clone(),
                    target.file.clone(),
                    target.path.clone(),
                    pending_sig,
                );
                {
                    let l = Arc::make_mut(&mut h_view.style.layout);
                    l.position = PositionSpec::Absolute;
                    if is_horiz {
                        l.offset_left = Some(LengthSpec::Px(0.0));
                        l.width = Some(LengthSpec::Px(disp_w));
                        l.height = Some(LengthSpec::Px(1.0));
                    } else {
                        l.offset_top = Some(LengthSpec::Px(0.0));
                        l.width = Some(LengthSpec::Px(1.0));
                        l.height = Some(LengthSpec::Px(disp_h));
                    }
                }
                handles.push(
                    widget(h_view)
                        .entity_ref(handle_ref)
                        .key(format!("editor-9s-handle-{edge}"))
                        .bind(move |h: &mut SliceKeyHandle| {
                            h.pending_commit = pending_sig.get();
                            let s = live_slice.get();
                            let hot = active_edge.get() == Some(edge)
                                || hovered_edge.get() == Some(edge);
                            h.style.background = Some(if hot {
                                SemanticColorRole::AccentStrong
                            } else {
                                SemanticColorRole::Accent
                            });
                            let l = Arc::make_mut(&mut h.style.layout);
                            match edge {
                                0 => l.offset_top = Some(LengthSpec::Px(s[0] as f32 * sy)),
                                1 => {
                                    l.offset_left =
                                        Some(LengthSpec::Px(disp_w - s[1] as f32 * sx))
                                }
                                2 => {
                                    l.offset_top =
                                        Some(LengthSpec::Px(disp_h - s[2] as f32 * sy))
                                }
                                3 => l.offset_left = Some(LengthSpec::Px(s[3] as f32 * sx)),
                                _ => {}
                            }
                        })
                        .into_any(),
                );
            }

            let canvas_box = widget(
                Stack::column(0.0)
                    .width(LengthSpec::Px(disp_w))
                    .height(LengthSpec::Px(disp_h))
                    .with_layout({
                        let url = url.clone();
                        move |l| {
                            l.position = PositionSpec::Relative;
                            l.paint.background_layers = vec![
                                BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain),
                                BackgroundImage::url(kit::checker_url(dark)),
                            ];
                        }
                    }),
            )
            .key("editor-nine-slice-canvas")
            .children((
                handles,
                widget(SliceCanvas::new(canvas_state)).key("editor-nine-slice-drag"),
            ));

            let zoom_bar = widget(
                SegmentedControl::new()
                    .size(ControlSize::Small)
                    .label(properties::tr(ui, "pkgedit-9s-title")),
            )
            .children((
                segmented_option(Arc::<str>::from(properties::tr(ui, "pkgedit-9s-zoom-fit")))
                    .selected(move || zoom.get() == ZoomMode::Fit)
                    .on_select(move || zoom.set(ZoomMode::Fit)),
                segmented_option(Arc::<str>::from(ZoomMode::ALL[1].1))
                    .selected(move || zoom.get() == ZoomMode::X1)
                    .on_select(move || zoom.set(ZoomMode::X1)),
                segmented_option(Arc::<str>::from(ZoomMode::ALL[2].1))
                    .selected(move || zoom.get() == ZoomMode::X2)
                    .on_select(move || zoom.set(ZoomMode::X2)),
                segmented_option(Arc::<str>::from(ZoomMode::ALL[3].1))
                    .selected(move || zoom.get() == ZoomMode::X4)
                    .on_select(move || zoom.set(ZoomMode::X4)),
            ));

            let auto20_file = target.file.clone();
            let auto20_path = target.path.clone();
            let auto20_btn = widget(
                Button::new(properties::tr(ui, "pkgedit-9s-auto20"))
                    .icon(ti::GRID_DOTS)
                    .size(ControlSize::Small)
                    .kind(ButtonKind::Ghost)
                    .disabled(!editable),
            )
            .key("editor-9s-auto20")
            .on_cx(move |_, _: &Activate, cx| {
                let next = auto_20_percent_slice(img_w, img_h);
                live_slice.set(next);
                cx.dispatch_program_all(commit_slice_msg(&auto20_file, &auto20_path, next));
            });

            let lock_switch = widget(
                Switch::new(properties::tr(ui, "pkgedit-link-edges"), locked.get_untracked())
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Switch| s.checked = locked.get())
            .on(move |e: &ToggleChanged| locked.set(e.checked));

            let mut edge_inputs = Vec::with_capacity(4);
            for i in 0..4usize {
                let f_key = target.file.clone();
                let p_key = target.path.clone();
                let edge_max = if i == 0 || i == 2 { img_h } else { img_w } as f64;
                let input = widget(
                    NumberInput::new(live_slice.get_untracked()[i] as f64)
                        .range(0.0, edge_max)
                        .step(1.0)
                        .precision(0)
                        .size(ControlSize::Small)
                        .disabled(!editable),
                )
                .key(format!("editor-9s-edge-{i}"))
                .bind(move |n: &mut NumberInput| {
                    use nana_ui::runtime::view::FieldWrite as _;
                    let v = live_slice.get()[i] as f64;
                    if (n.value() - v).abs() > 0.01 {
                        nana_ui::runtime::view::fields::number_input::value::write(n, v);
                    }
                })
                .on_cx(move |_, e: &NumberChanged, cx| {
                        let val = e.value.round().max(0.0) as u32;
                        let cur = live_slice.get_untracked();
                        let next = if locked.get_untracked() {
                            clamp_slice([val; 4], img_w, img_h, None)
                        } else {
                            let mut arr = cur;
                            arr[i] = val;
                            clamp_slice(arr, img_w, img_h, Some(i))
                        };
                        live_slice.set(next);
                        cx.dispatch_program_all(commit_slice_msg(&f_key, &p_key, next));
                    });
                edge_inputs.push(
                    widget(
                        Stack::column(0.0)
                            .gap_step(kit::gap::step::HAIR)
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(LengthSpec::Px(0.0)),
                    )
                    .children((
                        widget(kit::Type::Caption.text(edge_names[i].clone()).truncating()),
                        input,
                    ))
                    .into_any(),
                );
            }

            let opts_row = {
                let (f1, p1) = (target.file.clone(), target.path.clone());
                let (f2, p2) = (target.file.clone(), target.path.clone());
                let (f3, p3) = (target.file.clone(), target.path.clone());
                let (f4, p4) = (target.file.clone(), target.path.clone());
                widget(
                    Stack::row(0.0)
                        .gap_step(kit::gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((
                    widget(Stack::row(0.0).gap_step(kit::gap::step::TIGHT).align(AlignSpec::Center))
                        .children((
                            widget(kit::Type::Caption.text(properties::tr(ui, "pkgedit-field-scale"))),
                            widget(Stack::row(0.0).width(LengthSpec::Px(84.0))).children(
                                widget(
                                    NumberInput::new(spec.scale as f64)
                                        .range(0.1, 8.0)
                                        .step(0.1)
                                        .precision(2)
                                        .size(ControlSize::Small)
                                        .disabled(!editable),
                                )
                                .on_cx(move |_, e: &NumberChanged, cx| {
                                        let v = ((e.value * 100.0).round() / 100.0).clamp(0.1, 8.0);
                                        cx.dispatch_program_all(commit_field_msg(
                                            &f1,
                                            &p1,
                                            "scale",
                                            format!("{v}"),
                                        ));
                                    }),
                            ),
                        )),
                    widget(
                        Switch::new(properties::tr(ui, "pkgedit-field-slice-fill"), spec.fill)
                            .size(ControlSize::Small)
                            .disabled(!editable),
                    )
                    .on_cx(move |_, e: &ToggleChanged, cx| {
                        cx.dispatch_program_all(commit_field_msg(
                            &f2,
                            &p2,
                            "fill",
                            e.checked.to_string(),
                        ));
                    }),
                    widget(
                        Switch::new(properties::tr(ui, "pkgedit-field-slice-repeat"), spec.repeat)
                            .size(ControlSize::Small)
                            .disabled(!editable),
                    )
                    .on_cx(move |_, e: &ToggleChanged, cx| {
                        cx.dispatch_program_all(commit_field_msg(
                            &f3,
                            &p3,
                            "repeat",
                            e.checked.to_string(),
                        ));
                    }),
                    widget(
                        Switch::new(properties::tr(ui, "pkgedit-field-layout-inset"), spec.layout_inset)
                            .size(ControlSize::Small)
                            .disabled(!editable),
                    )
                    .on_cx(move |_, e: &ToggleChanged, cx| {
                        cx.dispatch_program_all(commit_field_msg(
                            &f4,
                            &p4,
                            "layout_inset",
                            e.checked.to_string(),
                        ));
                    }),
                ))
            };

            let (wide_w, wide_h, narrow_w, narrow_h) = if compact {
                (216.0, 62.0, 116.0, 92.0)
            } else {
                (320.0, 90.0, 140.0, 120.0)
            };
            let previews = widget(
                Stack::row(0.0)
                    .width(LengthSpec::Fill)
                    .gap_step(kit::gap::step::CONTROL)
                    .wrap(true)
                    .align(AlignSpec::Start),
            )
            .children((
                live_stretch_preview(
                    properties::tr(ui, "pkgedit-9s-preview-wide"),
                    wide_w,
                    wide_h,
                    url.clone(),
                    dark,
                    live_slice,
                    spec.clone(),
                ),
                live_stretch_preview(
                    properties::tr(ui, "pkgedit-9s-preview-narrow"),
                    narrow_w,
                    narrow_h,
                    url,
                    dark,
                    live_slice,
                    spec,
                ),
            ));

            widget(kit::panel().width(LengthSpec::Fill))
                .key("editor-nine-slice-panel")
                .children((
                    widget(
                        Stack::row(0.0)
                            .gap_step(kit::gap::step::TIGHT)
                            .wrap(true)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((zoom_bar, auto20_btn)),
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Fill)
                            .align(AlignSpec::Center)
                            .padding_step(kit::inset::step::CARD, kit::inset::step::ROW_Y)
                            .radius(RadiusTier::Md)
                            .surface(SemanticColorRole::Subtle),
                    )
                    .children(canvas_box),
                    lock_switch,
                    widget(
                        Stack::row(0.0)
                            .gap_step(kit::gap::step::TIGHT)
                            .width(LengthSpec::Fill),
                    )
                    .children(edge_inputs),
                    opts_row,
                    previews,
                ))
                .into_any()
        },
    )
    .into_any()
}

/// Full-window overlay dialog hosting the 9-slice editor when mounted in `window.rs`.
#[allow(dead_code)]
pub fn modal(ui: Ui) -> AnyView {
    let proj = ui.proj();
    crate::ui::properties::schema::update_session_prefs(proj.id, |p| p.modal_mounted = true);
    let target_sig = proj.nine_slice_target;
    widget(OverlayHost::new())
        .key("editor-nine-slice-overlay")
        .children(
            widget(
                Dialog::new(properties::tr(ui, "pkgedit-9s-title"))
                    .size(DialogSize::capped(820.0, 92.0)),
            )
            .open(move || target_sig.get().is_some())
            .on(move |e: &nana_ui::runtime::DialogToggled| {
                if !e.open {
                    crate::ui::set_nine_slice_target(ui, None);
                }
            })
            .body(dynamic(
                move || target_sig.get(),
                move |maybe| match maybe {
                    Some(target) => widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                        l.max_height = Some(LengthSpec::Px(560.0));
                        l.width = Some(LengthSpec::Fill);
                    }))
                    .children(editor_panel(ui, target.clone(), false))
                    .into_any(),
                    None => widget(Stack::column(0.0)).into_any(),
                },
            ))
            .footer(
                widget(Button::new(properties::tr(ui, "pkgedit-9s-close")).size(ControlSize::Small))
                    .on(move |_: &Activate| crate::ui::set_nine_slice_target(ui, None)),
            ),
        )
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_slice_prevents_opposing_guides_from_crossing() {
        assert_eq!(
            clamp_slice([50, 10, 40, 10], 100, 80, Some(2)),
            [50, 10, 30, 10]
        );
        assert_eq!(
            clamp_slice([10, 55, 10, 60], 100, 80, Some(1)),
            [10, 40, 10, 60]
        );
    }

    #[test]
    fn auto_20_percent_and_keyboard_nudge_clamp_cleanly() {
        assert_eq!(auto_20_percent_slice(200, 100), [20, 40, 20, 40]);
        let s = nudge_slice([20, 40, 20, 40], 0, 8, 200, 100);
        assert_eq!(s, [28, 40, 20, 40]);
        let s2 = nudge_slice([95, 10, 5, 10], 0, 8, 200, 100);
        assert_eq!(s2, [95, 10, 5, 10]);
        let s3 = nudge_slice([1, 10, 5, 10], 0, -8, 200, 100);
        assert_eq!(s3, [0, 10, 5, 10]);
    }

    #[test]
    fn hit_test_picks_nearest_line_within_8px_tolerance() {
        assert_eq!(
            hit_test_edge(50.0, 25.0, 100.0, 100.0, [20, 15, 30, 25], 100, 100),
            Some(0)
        );
        assert_eq!(
            hit_test_edge(81.0, 50.0, 100.0, 100.0, [20, 15, 30, 25], 100, 100),
            Some(1)
        );
        assert_eq!(
            hit_test_edge(50.0, 50.0, 100.0, 100.0, [20, 15, 30, 25], 100, 100),
            None
        );
    }
}
