//! Canvas gestures edit a private resolved skin while dragging and commit once.
use crate::{session::Action, ui::Ui};
use nana_ui_platform::{InputPayload, KeyState, PointerPhase};
use nanatype_theme::{
    Edge, Len, PackageProject, Skin, TomlTable, anchor_frac,
    editor::{self, PropertyValue},
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Debug)]
pub struct Edit {
    pub element: String,
    pub target: Vec<String>,
    pub size: [f32; 2],
    pub delta: [f32; 2],
    pub resize: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapGuides {
    pub x: Option<f32>,
    pub y: Option<f32>,
}

static ACTIVE_GUIDES: OnceLock<Mutex<Option<SnapGuides>>> = OnceLock::new();
static ALT_HELD: AtomicBool = AtomicBool::new(false);
static SHIFT_HELD: AtomicBool = AtomicBool::new(false);

pub fn active_guides() -> Option<SnapGuides> {
    ACTIVE_GUIDES
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn set_guides(guides: Option<SnapGuides>) {
    *ACTIVE_GUIDES
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = guides;
}

#[derive(Clone, Copy, Debug)]
enum DragKind {
    Standard,
    Rotate {
        center: [f32; 2],
        start_angle: f32,
        initial_rotate: f32,
    },
}

pub struct Drag {
    start: [f32; 2],
    scale: f32,
    edit: Edit,
    skin: Arc<Skin>,
    kind: DragKind,
    part_rect: Option<[f32; 4]>,
    canvas_rect: [f32; 4],
}

fn point(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[1] >= rect[1] && p[0] <= rect[0] + rect[2] && p[1] <= rect[1] + rect[3]
}

fn handle_rect(cx: f32, cy: f32, size: f32) -> [f32; 4] {
    [cx - size * 0.5, cy - size * 0.5, size, size]
}

fn resized(len: Len, delta: f32, axis: f32) -> Len {
    match len {
        Len::Px(v) => Len::Px((v + delta).max(1.)),
        Len::Percent(v) => Len::Percent((v + delta / axis.max(1.) * 100.).max(0.1)),
    }
}

fn base_element(element: &str) -> &str {
    element.split(':').next().unwrap_or(element)
}

fn parse_decor_index(element: &str) -> Option<usize> {
    base_element(element)
        .strip_prefix("decor.")
        .and_then(|s| s.parse::<usize>().ok())
}

/// Logical `[x, y, w, h]` of the dialogue box inside a canvas of `size = [w, h]`.
pub fn dialogue_box_logical_rect(skin: &Skin, size: [f32; 2]) -> [f32; 4] {
    let resolved = nanatype_theme::layout_dialogue(skin, size);
    let d = &resolved.dialogue;
    let overscan = d.overscan;
    let [mt, mr, mb, ml] = d.box_.margin;
    let pad_l = (overscan + ml).min(size[0] * 0.20);
    let pad_r = (overscan + mr).min(size[0] * 0.20);
    let pad_t = (overscan + mt).min(size[1] * 0.20);
    let pad_b = (overscan + mb).min(size[1] * 0.20);
    let avail_w = (size[0] - pad_l - pad_r).max(1.0);
    let bw = avail_w * d.box_.width_fraction;
    let bx = pad_l + (avail_w - bw) * 0.5;
    let by = pad_t;
    let bh = (size[1] - pad_t - pad_b).max(1.0);
    [bx, by, bw, bh]
}

/// Logical tail bounding rect `[x, y, w, h]` and tip position `[tx, ty]` when tail is enabled.
pub fn tail_logical_geometry(skin: &Skin, size: [f32; 2]) -> Option<([f32; 4], [f32; 2])> {
    let resolved = nanatype_theme::layout_dialogue(skin, size);
    let t = resolved.dialogue.tail.as_ref()?;
    let [bx, by, bw, bh] = dialogue_box_logical_rect(skin, size);
    let border = resolved.dialogue.box_.border_widths()[t.side.index()];
    let g = nanatype_theme::tail_geometry(t, border);
    let (ax, ay, tip) = match t.side {
        Edge::Bottom => {
            let ax = bx + bw * t.at;
            let ay = by + bh;
            (ax, ay, [ax + t.width * 0.5 + t.lean, ay + t.length])
        }
        Edge::Top => {
            let ax = bx + bw * t.at;
            let ay = by;
            (ax, ay, [ax + t.width * 0.5 + t.lean, ay - t.length])
        }
        Edge::Right => {
            let ax = bx + bw;
            let ay = by + bh * t.at;
            (ax, ay, [ax + t.length, ay + t.width * 0.5 + t.lean])
        }
        Edge::Left => {
            let ax = bx;
            let ay = by + bh * t.at;
            (ax, ay, [ax - t.length, ay + t.width * 0.5 + t.lean])
        }
    };
    let rect = [ax + g.rect[0], ay + g.rect[1], g.rect[2], g.rect[3]];
    Some((rect, tip))
}

/// Logical preview size used by the editor canvas.
pub fn logical_canvas_size(proj: crate::ui::ProjectUi, skin: &Skin) -> [f32; 2] {
    let size = super::ui::preview::draft(
        proj.preview_host,
        &skin.meta.id,
        Some(skin.dialogue.overscan),
    )
    .display;
    let fallback = super::ui::preview::default_size(skin, false);
    [
        size.width
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(fallback[0]),
        size.height
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(fallback[1]),
    ]
}

/// Deepest matching responsive layer that applies at `size`, or `None` if base (`dialogue`) wins.
pub fn deepest_matching_layer(
    skin: &Skin,
    size: [f32; 2],
    local: Option<&TomlTable>,
) -> Option<(Vec<String>, Option<usize>, bool)> {
    let spec = skin.dialogue.responsive.as_ref()?;
    let portrait = nanatype_theme::dialogue_is_portrait(skin, size);
    let matched_rule = spec
        .rules
        .iter()
        .enumerate()
        .rfind(|(_, r)| {
            size[0] <= r.max_width
                && size[1] <= r.max_height
                && r.portrait.is_none_or(|p| p == portrait)
        })
        .map(|(i, _)| i);
    if let Some(i) = matched_rule {
        return Some((
            vec![
                "dialogue".into(),
                "responsive".into(),
                "rules".into(),
                i.to_string(),
                "layout".into(),
            ],
            Some(i),
            portrait,
        ));
    }
    let orient_key = if portrait { "portrait" } else { "landscape" };
    let orient_declared = if portrait {
        spec.portrait != Default::default()
    } else {
        spec.landscape != Default::default()
    } || local.is_some_and(|t| {
        editor::value_at(t, &["dialogue".into(), "responsive".into(), orient_key.into()]).is_some()
    });
    if orient_declared {
        return Some((
            vec!["dialogue".into(), "responsive".into(), orient_key.into()],
            None,
            portrait,
        ));
    }
    None
}

/// Automatically select the highest matching responsive layer for `size`.
pub fn auto_target_layer(skin: &Skin, size: [f32; 2], local: Option<&TomlTable>) -> Vec<String> {
    deepest_matching_layer(skin, size, local)
        .map(|(path, _, _)| path)
        .unwrap_or_else(|| vec!["dialogue".into()])
}

fn len_px(l: Len, axis: f32) -> f32 {
    match l {
        Len::Px(v) => v,
        Len::Percent(v) => v * axis / 100.0,
    }
}

fn wrap_angle_deg(deg: f32) -> f32 {
    let mut a = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    (a * 10.0).round() / 10.0
}

pub fn preview(skin: &Skin, edit: &Edit) -> Result<Skin, String> {
    let mut skin = nanatype_theme::layout_dialogue(skin, edit.size);
    skin.dialogue.responsive = skin
        .dialogue
        .responsive
        .as_ref()
        .map(|_| Default::default());
    let [dx, dy] = edit.delta;
    if let Some(index) = parse_decor_index(&edit.element) {
        let d = skin
            .dialogue
            .decor
            .get_mut(index)
            .ok_or("decoration no longer exists")?;
        if edit.element.ends_with(":rotate") {
            d.rotate = wrap_angle_deg(d.rotate + dx);
            return Ok(skin);
        }
        let resize_handle = edit
            .element
            .split_once(":resize:")
            .map(|(_, h)| h)
            .or_else(|| edit.resize.then_some("br"));
        if let Some(handle) = resize_handle {
            if let Some([t, r, b, l]) = d.inset {
                d.inset = Some(match handle {
                    "tl" => [t + dy, r, b, l + dx],
                    "tr" => [t + dy, r - dx, b, l],
                    "bl" => [t, r, b - dy, l + dx],
                    "t" => [t + dy, r, b, l],
                    "b" => [t, r, b - dy, l],
                    "l" => [t, r, b, l + dx],
                    "r" => [t, r - dx, b, l],
                    _ => [t, r - dx, b - dy, l],
                });
            } else {
                let radians = -d.rotate.to_radians();
                let (sn, cs) = radians.sin_cos();
                let (ldx, ldy) = (dx * cs - dy * sn, dx * sn + dy * cs);
                let (dw, dh, left_moved, top_moved) = match handle {
                    "tl" => (-ldx, -ldy, true, true),
                    "tr" => (ldx, -ldy, false, true),
                    "bl" => (-ldx, ldy, true, false),
                    "t" => (0.0, -ldy, false, true),
                    "b" => (0.0, ldy, false, false),
                    "l" => (-ldx, 0.0, true, false),
                    "r" => (ldx, 0.0, false, false),
                    _ => (ldx, ldy, false, false),
                };
                let old_px = [
                    len_px(d.size[0], edit.size[0]),
                    len_px(d.size[1], edit.size[1]),
                ];
                if dw != 0.0 {
                    d.size[0] = resized(d.size[0], dw, edit.size[0]);
                }
                if dh != 0.0 {
                    d.size[1] = resized(d.size[1], dh, edit.size[1]);
                }
                let new_px = [
                    len_px(d.size[0], edit.size[0]),
                    len_px(d.size[1], edit.size[1]),
                ];
                let fraction = anchor_frac(d.anchor);
                if dw != 0.0 {
                    let delta_w = new_px[0] - old_px[0];
                    d.offset[0] += if left_moved {
                        -(1.0 - fraction[0]) * delta_w
                    } else {
                        fraction[0] * delta_w
                    };
                }
                if dh != 0.0 {
                    let delta_h = new_px[1] - old_px[1];
                    d.offset[1] += if top_moved {
                        -(1.0 - fraction[1]) * delta_h
                    } else {
                        fraction[1] * delta_h
                    };
                }
            }
        } else if let Some([t, r, b, l]) = d.inset {
            d.inset = Some([t + dy, r - dx, b - dy, l + dx]);
        } else {
            d.offset[0] += dx;
            d.offset[1] += dy;
        }
    } else if base_element(&edit.element) == "portrait" {
        let p = &mut skin.dialogue.portrait;
        let resize_handle = edit
            .element
            .split_once(":resize:")
            .map(|(_, h)| h)
            .or_else(|| edit.resize.then_some("br"));
        if let Some(handle) = resize_handle {
            let (dw, dh, bottom_moved) = match handle {
                "tl" => (-dx, -dy, false),
                "tr" => (dx, -dy, false),
                "bl" => (-dx, dy, true),
                _ => (dx, dy, true),
            };
            let old_w = p.size[0];
            let old_h = p.size[1];
            p.size[0] = (old_w + dw).max(16.0);
            p.size[1] = (old_h + dh).max(16.0);
            let actual_dw = p.size[0] - old_w;
            let actual_dh = p.size[1] - old_h;
            p.offset[0] += if matches!(handle, "tl" | "bl") {
                -actual_dw * 0.5
            } else {
                actual_dw * 0.5
            };
            if bottom_moved {
                p.offset[1] -= actual_dh;
            }
        } else {
            p.offset[0] += dx;
            p.offset[1] -= dy;
        }
    } else if base_element(&edit.element) == "tail" {
        let [_, _, bw, bh] = dialogue_box_logical_rect(&skin, edit.size);
        let t = skin
            .dialogue
            .tail
            .as_mut()
            .ok_or("speech tail is not enabled")?;
        if edit.element == "tail:tip" {
            match t.side {
                Edge::Bottom => {
                    t.length = (t.length + dy).clamp(4.0, 120.0);
                    t.lean = (t.lean + dx).clamp(-80.0, 80.0);
                }
                Edge::Top => {
                    t.length = (t.length - dy).clamp(4.0, 120.0);
                    t.lean = (t.lean + dx).clamp(-80.0, 80.0);
                }
                Edge::Right => {
                    t.length = (t.length + dx).clamp(4.0, 120.0);
                    t.lean = (t.lean + dy).clamp(-80.0, 80.0);
                }
                Edge::Left => {
                    t.length = (t.length - dx).clamp(4.0, 120.0);
                    t.lean = (t.lean + dy).clamp(-80.0, 80.0);
                }
            }
        } else {
            match t.side {
                Edge::Top | Edge::Bottom => {
                    t.at = ((t.at + dx / bw.max(1.0)).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                }
                Edge::Left | Edge::Right => {
                    t.at = ((t.at + dy / bh.max(1.0)).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                }
            }
        }
    } else if let Some(edge) = edit
        .element
        .strip_prefix("dialogue:pad:")
        .and_then(|s| s.parse::<usize>().ok())
        && edge < 4
    {
        let delta = match edge {
            0 => dx,
            1 => dy,
            2 => -dx,
            _ => -dy,
        };
        skin.dialogue.padding[edge] = (skin.dialogue.padding[edge] + delta).clamp(0.0, 256.0);
    } else {
        let offset = match edit.element.as_str() {
            "nameplate" => &mut skin.dialogue.nameplate.offset,
            "continue" => &mut skin.dialogue.continue_.offset,
            _ => return Err("select an editable element".into()),
        };
        offset[0] += dx;
        offset[1] += dy;
    }
    Ok(skin)
}

pub fn commit(
    project: &mut PackageProject,
    skin: &Skin,
    authored: &nanatype_theme::TomlTable,
    edit: &Edit,
) -> Result<(), String> {
    let mut next = project.clone();
    let before = nanatype_theme::layout_dialogue(skin, edit.size);
    let after = preview(skin, edit)?;
    let mut inherited = editor::authored_layout(authored, edit.size);
    // Seed the selected layer once, preserving the full authored array and its bindings.
    if edit.target != ["dialogue".to_owned()]
        && let Some(list) =
            editor::value_at(&inherited, &["dialogue".into(), "decor".into()]).cloned()
    {
        let mut layer = nanatype_theme::TomlTable::from_iter([("decor".into(), list)]);
        for key in edit.target.iter().rev() {
            layer = [(key.clone(), PropertyValue::Table(layer))]
                .into_iter()
                .collect();
        }
        nanatype_theme::deep_merge(&mut inherited, &layer);
    }
    let patch_field = |next: &mut PackageProject,
                       elem: &str,
                       field: &str,
                       value: Option<PropertyValue>|
     -> Result<(), String> {
        let mut target = edit.target.clone();
        if !elem.is_empty() {
            target.extend(elem.split('.').map(str::to_owned));
        }
        target.push(field.into());
        editor::set_declaration(
            next,
            "skin.toml",
            &target,
            value.as_ref().map(editor::literal).as_deref(),
            Some(&inherited),
            false,
        )
        .map_err(|e| e.to_string())
    };
    if let Some(index) = parse_decor_index(&edit.element) {
        let elem = format!("decor.{index}");
        let prev = before
            .dialogue
            .decor
            .get(index)
            .ok_or("decoration no longer exists")?;
        let curr = after
            .dialogue
            .decor
            .get(index)
            .ok_or("decoration no longer exists")?;
        if prev.offset != curr.offset {
            let val = PropertyValue::try_from(curr.offset).map_err(|e| e.to_string())?;
            patch_field(&mut next, &elem, "offset", Some(val))?;
        }
        if prev.size != curr.size {
            let val = PropertyValue::try_from(curr.size).map_err(|e| e.to_string())?;
            patch_field(&mut next, &elem, "size", Some(val))?;
        }
        if prev.inset != curr.inset {
            let val = curr
                .inset
                .map(PropertyValue::try_from)
                .transpose()
                .map_err(|e| e.to_string())?;
            patch_field(&mut next, &elem, "inset", val)?;
        }
        if (prev.rotate - curr.rotate).abs() > 1e-3 {
            let val = PropertyValue::Float(f64::from(curr.rotate));
            patch_field(&mut next, &elem, "rotate", Some(val))?;
        }
    } else if base_element(&edit.element) == "portrait" {
        if before.dialogue.portrait.offset != after.dialogue.portrait.offset {
            let val =
                PropertyValue::try_from(after.dialogue.portrait.offset).map_err(|e| e.to_string())?;
            patch_field(&mut next, "portrait", "offset", Some(val))?;
        }
        if before.dialogue.portrait.size != after.dialogue.portrait.size {
            let val =
                PropertyValue::try_from(after.dialogue.portrait.size).map_err(|e| e.to_string())?;
            patch_field(&mut next, "portrait", "size", Some(val))?;
        }
    } else if base_element(&edit.element) == "tail" {
        let prev = before
            .dialogue
            .tail
            .as_ref()
            .ok_or("speech tail is not enabled")?;
        let curr = after
            .dialogue
            .tail
            .as_ref()
            .ok_or("speech tail is not enabled")?;
        if (prev.at - curr.at).abs() > 1e-4 {
            patch_field(
                &mut next,
                "tail",
                "at",
                Some(PropertyValue::Float(f64::from(curr.at))),
            )?;
        }
        if (prev.length - curr.length).abs() > 1e-3 {
            patch_field(
                &mut next,
                "tail",
                "length",
                Some(PropertyValue::Float(f64::from(curr.length))),
            )?;
        }
        if (prev.lean - curr.lean).abs() > 1e-3 {
            patch_field(
                &mut next,
                "tail",
                "lean",
                Some(PropertyValue::Float(f64::from(curr.lean))),
            )?;
        }
    } else if edit.element.starts_with("dialogue:pad:") {
        if before.dialogue.padding != after.dialogue.padding {
            let val = PropertyValue::try_from(after.dialogue.padding).map_err(|e| e.to_string())?;
            patch_field(&mut next, "", "padding", Some(val))?;
        }
    } else {
        let (prev_offset, curr_offset) = match edit.element.as_str() {
            "nameplate" => (
                before.dialogue.nameplate.offset,
                after.dialogue.nameplate.offset,
            ),
            "continue" => (
                before.dialogue.continue_.offset,
                after.dialogue.continue_.offset,
            ),
            _ => return Err("select an editable element".into()),
        };
        if prev_offset != curr_offset {
            let val = PropertyValue::try_from(curr_offset).map_err(|e| e.to_string())?;
            patch_field(&mut next, &edit.element, "offset", Some(val))?;
        }
    }
    *project = next;
    Ok(())
}

/// Refuse a gesture hidden by another responsive override. The committed
/// renderer must reproduce the feedback shown during the gesture.
pub fn check_result(before: &Skin, after: &Skin, edit: &Edit) -> Result<(), String> {
    fn decor_matches(a: &Skin, b: &Skin, index: usize) -> bool {
        let idx = |s: &Skin| {
            if s.dialogue.responsive.is_some() {
                s.decor_indices.iter().position(|v| *v == index)
            } else {
                Some(index)
            }
        };
        match (
            idx(a).and_then(|i| a.dialogue.decor.get(i)),
            idx(b).and_then(|i| b.dialogue.decor.get(i)),
        ) {
            (Some(x), Some(y)) => x == y,
            (None, None) => true,
            _ => false,
        }
    }
    let expected = nanatype_theme::responsive_dialogue(&preview(before, edit)?, edit.size);
    let actual = nanatype_theme::responsive_dialogue(after, edit.size);
    let matched = if let Some(index) = parse_decor_index(&edit.element) {
        decor_matches(&expected, &actual, index)
    } else if edit.element.starts_with("dialogue:pad:") {
        expected.dialogue.padding == actual.dialogue.padding
    } else {
        match base_element(&edit.element) {
            "nameplate" => expected.dialogue.nameplate == actual.dialogue.nameplate,
            "portrait" => expected.dialogue.portrait == actual.dialogue.portrait,
            "continue" => expected.dialogue.continue_ == actual.dialogue.continue_,
            "tail" => expected.dialogue.tail == actual.dialogue.tail,
            _ => false,
        }
    };
    if !matched {
        return Err("the selected layer is overridden at this preview size; select the matching orientation or breakpoint layer".into());
    }
    Ok(())
}

/// Apply 4px snap alignment against dialogue box edges, box center axes, and canvas center axes.
fn apply_snap(
    skin: &Skin,
    size: [f32; 2],
    canvas_rect: [f32; 4],
    part_rect: [f32; 4],
    scale: f32,
    raw_delta: [f32; 2],
) -> ([f32; 2], Option<SnapGuides>) {
    let [bx, by, bw, bh] = dialogue_box_logical_rect(skin, size);
    let x_targets = [bx, bx + bw * 0.5, bx + bw, size[0] * 0.5];
    let y_targets = [by, by + bh * 0.5, by + bh, size[1] * 0.5];

    let lx = (part_rect[0] - canvas_rect[0]) / scale + raw_delta[0];
    let ly = (part_rect[1] - canvas_rect[1]) / scale + raw_delta[1];
    let lw = part_rect[2] / scale;
    let lh = part_rect[3] / scale;

    let el_x = [lx, lx + lw * 0.5, lx + lw];
    let el_y = [ly, ly + lh * 0.5, ly + lh];

    const THRESHOLD: f32 = 4.0;
    let mut best_x: Option<(f32, f32)> = None; // (abs_dist, snap_delta, target) -> (dist, diff, target)
    let mut snap_x = None;
    for &ex in &el_x {
        for &tx in &x_targets {
            let d = (tx - ex).abs();
            if d <= THRESHOLD && best_x.is_none_or(|(bd, _)| d < bd) {
                best_x = Some((d, tx - ex));
                snap_x = Some(tx);
            }
        }
    }

    let mut best_y: Option<(f32, f32)> = None;
    let mut snap_y = None;
    for &ey in &el_y {
        for &ty in &y_targets {
            let d = (ty - ey).abs();
            if d <= THRESHOLD && best_y.is_none_or(|(bd, _)| d < bd) {
                best_y = Some((d, ty - ey));
                snap_y = Some(ty);
            }
        }
    }

    let dx = raw_delta[0] + best_x.map_or(0.0, |(_, diff)| diff);
    let dy = raw_delta[1] + best_y.map_or(0.0, |(_, diff)| diff);
    let guides = (snap_x.is_some() || snap_y.is_some()).then_some(SnapGuides {
        x: snap_x,
        y: snap_y,
    });
    ([dx, dy], guides)
}

fn hit_decor_handles(part_rect: [f32; 4], p: [f32; 2]) -> Option<(&'static str, bool)> {
    let [x, y, w, h] = part_rect;
    // Top rotation handle 18px above top center
    if point(handle_rect(x + w * 0.5, y - 18.0, 14.0), p) {
        return Some(("rotate", false));
    }
    let handles = [
        ("tl", x, y),
        ("tr", x + w, y),
        ("bl", x, y + h),
        ("br", x + w, y + h),
        ("t", x + w * 0.5, y),
        ("b", x + w * 0.5, y + h),
        ("l", x, y + h * 0.5),
        ("r", x + w, y + h * 0.5),
    ];
    for (name, hx, hy) in handles {
        if point(handle_rect(hx, hy, 14.0), p) {
            return Some((name, true));
        }
    }
    None
}

fn hit_portrait_handles(part_rect: [f32; 4], p: [f32; 2]) -> Option<&'static str> {
    let [x, y, w, h] = part_rect;
    for (name, hx, hy) in [
        ("tl", x, y),
        ("tr", x + w, y),
        ("bl", x, y + h),
        ("br", x + w, y + h),
    ] {
        if point(handle_rect(hx, hy, 14.0), p) {
            return Some(name);
        }
    }
    None
}

pub fn input(ui: Ui, event: &InputPayload, drag: &mut Option<Drag>) -> Option<Action> {
    if let InputPayload::Key(k) = event {
        let pressed = k.state == KeyState::Pressed;
        if matches!(&*k.logical.0, "Alt" | "AltLeft" | "AltRight") {
            ALT_HELD.store(pressed, Ordering::Relaxed);
        } else {
            ALT_HELD.store(k.modifiers.alt, Ordering::Relaxed);
        }
        if matches!(&*k.logical.0, "Shift" | "ShiftLeft" | "ShiftRight") {
            SHIFT_HELD.store(pressed, Ordering::Relaxed);
        } else {
            SHIFT_HELD.store(k.modifiers.shift, Ordering::Relaxed);
        }
    }

    let proj = ui.proj();
    if !proj.canvas_enabled.get_untracked() {
        return None;
    }
    let Some(view) = proj.package_editor.get_untracked() else {
        return None;
    };
    if view.validating || view.preview_stale {
        *drag = None;
        set_guides(None);
        proj.canvas_preview.set(None);
        return None;
    }
    let skin = view.report.skin.clone()?;
    let geometry = proj.canvas_geometry.get_untracked();
    let rect = geometry.iter().find(|p| p.key == "canvas")?.rect;
    let size = logical_canvas_size(proj, &skin);
    let scale = (rect[2] / size[0]).max(0.001);

    let resolve_target = || {
        if proj.canvas_auto_target.get_untracked() {
            let local = view
                .documents
                .get(nanatype_theme::MANIFEST)
                .and_then(|t| editor::parse_document(t).ok());
            let target = auto_target_layer(&skin, size, local.as_ref());
            proj.canvas_target.set_if_changed(target.clone());
            target
        } else {
            proj.canvas_target.get_untracked()
        }
    };

    let make = |element: String, delta: [f32; 2], resize: bool, target: Vec<String>| Edit {
        element,
        target,
        size,
        delta,
        resize,
    };

    match event {
        InputPayload::Pointer(p) => match p.phase {
            PointerPhase::Down if p.button == 0 => {
                set_guides(None);
                proj.canvas_focus.set(point(rect, [p.x, p.y]));
                if !proj.canvas_focus.get_untracked() {
                    return None;
                }
                proj.preview_mode.set(0);
                let sel_key = proj.canvas_selection.get_untracked();
                let selected = sel_key
                    .as_deref()
                    .and_then(|key| geometry.iter().find(|part| part.key == key));

                // 1. Check handles on currently selected part first
                if let Some(part) = selected {
                    if let Some(index) = parse_decor_index(&part.key)
                        && let Some((handle, is_resize)) = hit_decor_handles(part.rect, [p.x, p.y])
                    {
                        let target = resolve_target();
                        if !is_resize {
                            let resolved = nanatype_theme::layout_dialogue(&skin, size);
                            let initial_rotate = resolved
                                .dialogue
                                .decor
                                .get(index)
                                .map_or(0.0, |d| d.rotate);
                            let center = [
                                part.rect[0] + part.rect[2] * 0.5,
                                part.rect[1] + part.rect[3] * 0.5,
                            ];
                            let start_angle =
                                (p.y - center[1]).atan2(p.x - center[0]).to_degrees();
                            *drag = Some(Drag {
                                start: [p.x, p.y],
                                scale,
                                edit: make(format!("{}:rotate", part.key), [0., 0.], false, target),
                                skin,
                                kind: DragKind::Rotate {
                                    center,
                                    start_angle,
                                    initial_rotate,
                                },
                                part_rect: Some(part.rect),
                                canvas_rect: rect,
                            });
                            return None;
                        }
                        let (elem, resize_flag) = if handle == "br" {
                            (part.key.clone(), true)
                        } else {
                            (format!("{}:resize:{handle}", part.key), true)
                        };
                        *drag = Some(Drag {
                            start: [p.x, p.y],
                            scale,
                            edit: make(elem, [0., 0.], resize_flag, target),
                            skin,
                            kind: DragKind::Standard,
                            part_rect: Some(part.rect),
                            canvas_rect: rect,
                        });
                        return None;
                    }
                    if part.key == "portrait"
                        && let Some(handle) = hit_portrait_handles(part.rect, [p.x, p.y])
                    {
                        let target = resolve_target();
                        *drag = Some(Drag {
                            start: [p.x, p.y],
                            scale,
                            edit: make(format!("portrait:resize:{handle}"), [0., 0.], true, target),
                            skin,
                            kind: DragKind::Standard,
                            part_rect: Some(part.rect),
                            canvas_rect: rect,
                        });
                        return None;
                    }
                }

                // 2. Check tail tip & body when tail is active
                let resolved_now = nanatype_theme::layout_dialogue(&skin, size);
                if let Some((tail_lrect, tail_ltip)) = tail_logical_geometry(&skin, size) {
                    let tip_sx = rect[0] + tail_ltip[0] * scale;
                    let tip_sy = rect[1] + tail_ltip[1] * scale;
                    if sel_key.as_deref() == Some("tail")
                        && point(handle_rect(tip_sx, tip_sy, 14.0), [p.x, p.y])
                    {
                        let target = resolve_target();
                        *drag = Some(Drag {
                            start: [p.x, p.y],
                            scale,
                            edit: make("tail:tip".into(), [0., 0.], false, target),
                            skin,
                            kind: DragKind::Standard,
                            part_rect: None,
                            canvas_rect: rect,
                        });
                        return None;
                    }
                    let tail_srect = [
                        rect[0] + tail_lrect[0] * scale,
                        rect[1] + tail_lrect[1] * scale,
                        tail_lrect[2] * scale,
                        tail_lrect[3] * scale,
                    ];
                    if point(tail_srect, [p.x, p.y]) {
                        proj.canvas_selection.set(Some("tail".into()));
                        let target = resolve_target();
                        *drag = Some(Drag {
                            start: [p.x, p.y],
                            scale,
                            edit: make("tail".into(), [0., 0.], false, target),
                            skin,
                            kind: DragKind::Standard,
                            part_rect: Some(tail_srect),
                            canvas_rect: rect,
                        });
                        return None;
                    }
                }

                // 3. Check dialogue padding inset handles when dialogue root is selected
                if sel_key.as_deref() == Some("dialogue") {
                    let [bx, by, bw, bh] = dialogue_box_logical_rect(&skin, size);
                    let pad = resolved_now.dialogue.padding;
                    let left_x = rect[0] + (bx + pad[0].min(bw * 0.25)) * scale;
                    let top_y = rect[1] + (by + pad[1].min(bh * 0.20)) * scale;
                    let right_x = rect[0] + (bx + bw - pad[2].min(bw * 0.25)) * scale;
                    let bottom_y = rect[1] + (by + bh - pad[3].min(bh * 0.20)) * scale;
                    let mid_x = rect[0] + (bx + bw * 0.5) * scale;
                    let mid_y = rect[1] + (by + bh * 0.5) * scale;
                    let pad_handles = [
                        (0usize, handle_rect(left_x, mid_y, 16.0)),
                        (1usize, handle_rect(mid_x, top_y, 16.0)),
                        (2usize, handle_rect(right_x, mid_y, 16.0)),
                        (3usize, handle_rect(mid_x, bottom_y, 16.0)),
                    ];
                    for (edge, hrect) in pad_handles {
                        if point(hrect, [p.x, p.y]) {
                            let target = resolve_target();
                            *drag = Some(Drag {
                                start: [p.x, p.y],
                                scale,
                                edit: make(format!("dialogue:pad:{edge}"), [0., 0.], false, target),
                                skin,
                                kind: DragKind::Standard,
                                part_rect: None,
                                canvas_rect: rect,
                            });
                            return None;
                        }
                    }
                }

                // 4. Hit-test rendered parts (smallest bounding box wins)
                let part = geometry
                    .iter()
                    .filter(|part| part.key != "canvas" && point(part.rect, [p.x, p.y]))
                    .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])));
                if let Some(part) = part {
                    proj.canvas_selection.set(Some(part.key.clone()));
                    let target = resolve_target();
                    *drag = Some(Drag {
                        start: [p.x, p.y],
                        scale,
                        edit: make(part.key.clone(), [0., 0.], false, target),
                        skin,
                        kind: DragKind::Standard,
                        part_rect: Some(part.rect),
                        canvas_rect: rect,
                    });
                } else {
                    // Clicking inside dialogue box selects "dialogue" root (showing padding handles)
                    let [bx, by, bw, bh] = dialogue_box_logical_rect(&skin, size);
                    let box_srect = [
                        rect[0] + bx * scale,
                        rect[1] + by * scale,
                        bw * scale,
                        bh * scale,
                    ];
                    if point(box_srect, [p.x, p.y]) {
                        proj.canvas_selection.set(Some("dialogue".into()));
                    } else {
                        proj.canvas_selection.set(None);
                    }
                }
            }
            PointerPhase::Move => {
                if let Some(d) = drag.as_mut() {
                    match d.kind {
                        DragKind::Rotate {
                            center,
                            start_angle,
                            initial_rotate,
                        } => {
                            let angle = (p.y - center[1]).atan2(p.x - center[0]).to_degrees();
                            let mut next_rot = initial_rotate + (angle - start_angle);
                            if SHIFT_HELD.load(Ordering::Relaxed) {
                                next_rot = (next_rot / 15.0).round() * 15.0;
                            }
                            d.edit.delta = [next_rot - initial_rotate, 0.0];
                            set_guides(None);
                        }
                        DragKind::Standard => {
                            let raw = [(p.x - d.start[0]) / d.scale, (p.y - d.start[1]) / d.scale];
                            let can_snap = !ALT_HELD.load(Ordering::Relaxed)
                                && !d.edit.resize
                                && !d.edit.element.starts_with("tail")
                                && !d.edit.element.starts_with("dialogue:pad:");
                            if can_snap && let Some(part_rect) = d.part_rect {
                                let (snapped, guides) = apply_snap(
                                    &d.skin,
                                    d.edit.size,
                                    d.canvas_rect,
                                    part_rect,
                                    d.scale,
                                    raw,
                                );
                                d.edit.delta = snapped;
                                set_guides(guides);
                            } else {
                                d.edit.delta = raw;
                                set_guides(None);
                            }
                        }
                    }
                    if let Ok(skin) = preview(&d.skin, &d.edit) {
                        proj.canvas_preview.set(Some(Arc::new(skin)));
                    }
                }
            }
            PointerPhase::Up => {
                set_guides(None);
                if let Some(d) = drag.take() {
                    if d.edit.delta.iter().any(|v| v.abs() > 0.01) {
                        return Some(Action::CanvasEdit(d.edit));
                    }
                    proj.canvas_preview.set(None);
                }
            }
            PointerPhase::Cancel => {
                set_guides(None);
                *drag = None;
                proj.canvas_preview.set(None);
            }
            _ => {}
        },
        InputPayload::Key(k)
            if k.state == KeyState::Pressed && proj.canvas_focus.get_untracked() =>
        {
            if k.logical.0 == "Escape" {
                set_guides(None);
                *drag = None;
                proj.canvas_preview.set(None);
                return None;
            }
            if matches!(&*k.logical.0, "Delete" | "Backspace")
                && let Some(key) = proj.canvas_selection.get_untracked()
                && key.starts_with("decor.")
            {
                let target = resolve_target();
                proj.canvas_selection.set(None);
                proj.canvas_preview.set(None);
                return Some(Action::CanvasList {
                    element: key,
                    operation: "remove".into(),
                    target,
                });
            }
            let step = if k.modifiers.shift { 10. } else { 1. };
            let delta = match k.logical.0.as_ref() {
                "ArrowLeft" => [-step, 0.],
                "ArrowRight" => [step, 0.],
                "ArrowUp" => [0., -step],
                "ArrowDown" => [0., step],
                _ => return None,
            };
            let target = resolve_target();
            return proj
                .canvas_selection
                .get_untracked()
                .filter(|k| k != "dialogue")
                .map(|key| Action::CanvasEdit(make(key, delta, false, target)));
        }
        _ => {}
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_theme::SkinRegistry;

    #[test]
    fn expanded_canvas_gestures_commit_and_validate() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
        let mut s = crate::session::create(editor::ProjectKind::Skin, "editor.gestures").unwrap();
        s.edit(
            "skin.toml",
            "[dialogue]\npadding=[20,16,20,16]\ndecor=[{size=['25%',40],offset=[10,10],text='A'}]\n[dialogue.portrait]\nvisible=true\nsize=[120,160]\noffset=[0,0]\n[dialogue.tail]\nside='bottom'\nat=0.25\nwidth=32\nlength=20\nlean=0\n",
        )
        .unwrap();
        let report = crate::session::validate(&registry, &s.project);
        assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
        let skin = report.skin.unwrap();
        let authored = report.properties;

        // 1. Decor top-left resize preserves percentage width & px height
        let edit = Edit {
            element: "decor.0:resize:tl".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [-80., -10.],
            resize: true,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit).unwrap();
        assert_eq!(after.dialogue.decor[0].size[0], Len::Percent(35.0));
        assert_eq!(after.dialogue.decor[0].size[1], Len::Px(50.0));

        // 2. Decor rotate
        let edit = Edit {
            element: "decor.0:rotate".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [45., 0.],
            resize: false,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit).unwrap();
        assert!((after.dialogue.decor[0].rotate - 45.0).abs() < 0.1);

        // 3. Portrait resize
        let edit = Edit {
            element: "portrait:resize:br".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [20., 30.],
            resize: true,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit).unwrap();
        assert_eq!(after.dialogue.portrait.size, [140., 190.]);

        // 4. Tail drag along edge & tip drag
        let edit_at = Edit {
            element: "tail".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [100., 0.],
            resize: false,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit_at).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit_at).unwrap();
        assert!(after.dialogue.tail.as_ref().unwrap().at > 0.25);

        let edit_tip = Edit {
            element: "tail:tip".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [12., 10.],
            resize: false,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit_tip).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit_tip).unwrap();
        assert_eq!(after.dialogue.tail.as_ref().unwrap().length, 30.0);
        assert_eq!(after.dialogue.tail.as_ref().unwrap().lean, 12.0);

        // 5. Dialogue padding inset drag
        let edit_pad = Edit {
            element: "dialogue:pad:0".into(),
            target: vec!["dialogue".into()],
            size: [800., 240.],
            delta: [12., 0.],
            resize: false,
        };
        let mut next = s.project.clone();
        commit(&mut next, &skin, &authored, &edit_pad).unwrap();
        let after = crate::session::validate(&registry, &next).skin.unwrap();
        check_result(&skin, &after, &edit_pad).unwrap();
        assert_eq!(after.dialogue.padding[0], 32.0);
    }

    #[test]
    fn auto_target_picks_deepest_matching_layer_and_snap_aligns_to_edges() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SkinRegistry::new(Some(dir.path().join("packages")), "1.0.0");
        let mut s = crate::session::create(editor::ProjectKind::Skin, "editor.autotarget").unwrap();
        s.edit(
            "skin.toml",
            "[dialogue]\npadding=[20,16,20,16]\n[dialogue.responsive]\nrules=[{max_width=320,layout={padding=[10,10,10,10]}}]\n[dialogue.responsive.portrait.text]\nsize=22\n",
        )
        .unwrap();
        let report = crate::session::validate(&registry, &s.project);
        let skin = report.skin.unwrap();
        let local = editor::parse_document(std::str::from_utf8(&s.project.files["skin.toml"]).unwrap()).unwrap();
        assert_eq!(
            auto_target_layer(&skin, [800., 240.], Some(&local)),
            vec!["dialogue".to_owned()]
        );
        assert_eq!(
            auto_target_layer(&skin, [400., 600.], Some(&local)),
            vec![
                "dialogue".to_owned(),
                "responsive".to_owned(),
                "portrait".to_owned()
            ]
        );
        assert_eq!(
            auto_target_layer(&skin, [300., 600.], Some(&local)),
            vec![
                "dialogue".to_owned(),
                "responsive".to_owned(),
                "rules".to_owned(),
                "0".to_owned(),
                "layout".to_owned()
            ]
        );

        let [bx, by, _bw, bh] = dialogue_box_logical_rect(&skin, [800., 240.]);
        let (snapped, guides) = apply_snap(
            &skin,
            [800., 240.],
            [0., 0., 800., 240.],
            [bx + 2.0, by + bh * 0.5 - 20.0 + 1.5, 40.0, 40.0],
            1.0,
            [0.0, 0.0],
        );
        assert!((snapped[0] - (-2.0)).abs() < 1e-3);
        assert!((snapped[1] - (-1.5)).abs() < 1e-3);
        assert_eq!(
            guides,
            Some(SnapGuides {
                x: Some(bx),
                y: Some(by + bh * 0.5)
            })
        );
    }
}
