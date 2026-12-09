//! Host-owned widgets and paths generated from a validated, retained value
//! tree: plugins' views on the display and history.
use super::Stage;
use super::kit::{Type, gap};
use super::scene::MediaSceneState;
use super::surface::{Surface, apply_text_style};
use nana_ui::runtime::view::{AnyView, El, IntoView, Signal, dynamic, untrack, widget};
use nana_ui::runtime::{
    Activate, BoxPaint, Button, ComponentView, LayoutBox, PaintContext, PaintPath, Painter, Stack,
    Text,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, OverflowSpec};
use nanatype_plugins::{DrawCommand, Mount, Node};
use nanatype_theme::{DesignSystem, Skin, SurfaceRole, TextRole};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

struct Canvas {
    draw: Vec<DrawCommand>,
    key: u64,
}
impl Painter for Canvas {
    fn paint(&self, cx: &mut PaintContext<'_>) {
        let bounds = cx.bounds();
        cx.save();
        cx.translate(bounds.x, bounds.y);
        for command in &self.draw {
            match command {
                DrawCommand::Rect {
                    rect,
                    color,
                    radius,
                } => {
                    cx.rounded_rect(
                        LayoutBox {
                            x: rect[0],
                            y: rect[1],
                            width: rect[2],
                            height: rect[3],
                        },
                        *radius,
                        BoxPaint::fill(color.map(|c| f32::from(c) / 255.)),
                    );
                }
                DrawCommand::Path {
                    points,
                    color,
                    closed,
                    width,
                } => {
                    let mut path = PaintPath::new();
                    if let Some(first) = points.first() {
                        path.move_to(first[0], first[1]);
                        for p in &points[1..] {
                            path.line_to(p[0], p[1]);
                        }
                    }
                    if *closed {
                        path.close();
                    }
                    let color = color.map(|c| f32::from(c) / 255.);
                    if *width > 0. {
                        cx.stroke_path(&path, *width, color);
                    } else {
                        cx.fill_path(&path, color);
                    }
                }
            }
        }
        cx.restore();
    }
    fn paint_key(&self) -> u64 {
        self.key
    }
}

fn draw_key(draw: &[DrawCommand]) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for command in draw {
        std::mem::discriminant(command).hash(&mut hash);
        match command {
            DrawCommand::Rect {
                rect,
                color,
                radius,
            } => {
                rect.map(f32::to_bits).hash(&mut hash);
                color.hash(&mut hash);
                radius.to_bits().hash(&mut hash);
            }
            DrawCommand::Path {
                points,
                color,
                closed,
                width,
            } => {
                points.len().hash(&mut hash);
                for point in points {
                    point.map(f32::to_bits).hash(&mut hash);
                }
                color.hash(&mut hash);
                closed.hash(&mut hash);
                width.to_bits().hash(&mut hash);
            }
        }
    }
    hash.finish()
}

/// Sends a plugin command's event to wherever that plugin runs.
pub type Command<M> = Arc<dyn Fn(serde_json::Value) -> M + Send + Sync>;

/// Reactive template-prop values passed from `TemplateNode::Component.props`.
pub type PropsProvider = Arc<dyn Fn() -> BTreeMap<String, String> + Send + Sync>;

/// Optional skin styling context when rendering a plugin component inside a scene.
#[derive(Clone)]
pub struct SceneTheme {
    pub skin: Arc<Skin>,
    pub ds: Arc<DesignSystem>,
    pub materials_enabled: bool,
    pub media: Signal<Arc<MediaSceneState>>,
}

#[derive(Clone)]
enum PlaceTarget {
    Slot { slot: Mount, view: usize },
    Component { name: String },
}

/// Where a mounted widget's node sits in the latest updates: its package,
/// its target mount or component name, and the child indices down from root.
#[derive(Clone)]
struct Place {
    ui: Stage,
    package: String,
    target: PlaceTarget,
    path: Vec<usize>,
}

impl Place {
    fn child(&self, index: usize) -> Self {
        let mut child = self.clone();
        child.path.push(index);
        child
    }

    /// The node here now, tracked; `None` once it is gone.
    fn with<R>(&self, read: impl FnOnce(&Node) -> R) -> Option<R> {
        self.ui.plugin_views.with(|updates| {
            let update = updates.get(&self.package)?;
            let mut node = match &self.target {
                PlaceTarget::Slot { slot, view } => &update
                    .views
                    .iter()
                    .filter(|v| v.slot == *slot)
                    .nth(*view)?
                    .root,
                PlaceTarget::Component { name } => &update
                    .components
                    .iter()
                    .find(|c| &c.name == name)?
                    .root,
            };
            for &index in &self.path {
                let (Node::Column { children, .. } | Node::Row { children, .. }) = node else {
                    return None;
                };
                node = children.get(index)?;
            }
            Some(read(node))
        })
    }
}

fn parse_surface_role(name: &str) -> SurfaceRole {
    SurfaceRole::parse(name).unwrap_or(SurfaceRole::Primary)
}

fn parse_text_role(name: &str) -> TextRole {
    TextRole::parse(name).unwrap_or(TextRole::Body)
}

fn interpolate_props(text: &str, props: Option<&BTreeMap<String, String>>) -> String {
    let Some(map) = props.filter(|m| !m.is_empty()) else {
        return text.to_owned();
    };
    if !text.contains("{prop.") {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    for (k, v) in map {
        let needle = format!("{{prop.{k}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, v);
        }
    }
    out
}

fn build_plugin_text_style(
    theme: Option<&SceneTheme>,
    role: Option<&str>,
    accent: Option<nanatype_model::Rgba8>,
) -> nana_ui::runtime::NodeStyle {
    let mut st = nana_ui::runtime::NodeStyle::default();
    if let Some(t) = theme {
        let tr = role.map(parse_text_role).unwrap_or(TextRole::Body);
        let spec = t.ds.resolve_text_style(&tr).cloned().unwrap_or_default();
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(1.0);
        apply_text_style(l, &t.skin, &t.ds, &spec, accent, None, None, None);
    } else {
        st = Type::Body.style();
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(1.0);
    }
    st
}

/// Keeps a mounted widget showing its node as updates of the same shape
/// arrive; one built once, for the debugger, stays as it is.
fn follow<C: ComponentView>(
    el: El<C>,
    place: Option<&Place>,
    mut write: impl FnMut(&mut C, &Node) + Send + 'static,
) -> El<C> {
    match place.cloned() {
        Some(place) => el.bind(move |c: &mut C| {
            place.with(|n| write(c, n));
        }),
        None => el,
    }
}

fn node<M: Send + 'static>(
    package: &str,
    n: &Node,
    command: &Command<M>,
    place: Option<&Place>,
    theme: Option<&SceneTheme>,
    props: Option<&PropsProvider>,
) -> AnyView {
    match n {
        Node::Column {
            id,
            children,
            gap: explicit_gap,
            surface,
        }
        | Node::Row {
            id,
            children,
            gap: explicit_gap,
            surface,
        } => {
            let is_row = matches!(n, Node::Row { .. });
            let is_pill = surface.as_deref() == Some("pill");
            let stack = match (is_row, explicit_gap) {
                (true, Some(g)) => Stack::row(*g)
                    .align(AlignSpec::Center)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                (true, None) => Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                (false, Some(g)) => Stack::column(*g).with_layout(move |l| {
                    l.min_width = Some(LengthSpec::Px(0.0));
                    if is_pill {
                        l.width = Some(LengthSpec::Shrink);
                        l.flex_shrink = Some(0.0);
                    }
                }),
                (false, None) => Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .with_layout(move |l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        if is_pill {
                            l.width = Some(LengthSpec::Shrink);
                            l.flex_shrink = Some(0.0);
                        }
                    }),
            };
            let surface_spec = theme.zip(surface.as_deref()).and_then(|(t, surf_name)| {
                let role = parse_surface_role(surf_name);
                t.ds.resolve_surface(&role).cloned()
            });
            let stack = if let (Some(t), Some(spec)) = (theme, surface_spec.as_ref()) {
                let accent = untrack(|| t.media.with(|m| m.cover_accent));
                let surf = Surface::from_design_surface(
                    &t.skin,
                    &t.ds,
                    spec,
                    accent,
                    None,
                    t.materials_enabled,
                );
                let [pad_l, pad_t, pad_r, pad_b] = spec.padding;
                surf.stack(stack).with_layout(move |l| {
                    if is_pill {
                        l.width = Some(LengthSpec::Shrink);
                        l.flex_shrink = Some(0.0);
                    }
                    l.padding_left = Some(LengthSpec::Px(pad_l));
                    l.padding_top = Some(LengthSpec::Px(pad_t));
                    l.padding_right = Some(LengthSpec::Px(pad_r));
                    l.padding_bottom = Some(LengthSpec::Px(pad_b));
                })
            } else {
                stack
            };
            let mut el = widget(stack).key(format!("plugin:{package}:{id}"));
            if let (Some(t), Some(spec)) = (theme.cloned(), surface_spec) {
                el = el.bind(move |s: &mut Stack| {
                    let accent = t.media.with(|m| m.cover_accent);
                    let surf = Surface::from_design_surface(
                        &t.skin,
                        &t.ds,
                        &spec,
                        accent,
                        None,
                        t.materials_enabled,
                    );
                    let [pad_l, pad_t, pad_r, pad_b] = spec.padding;
                    super::restyle(s, |l| {
                        surf.apply(l);
                        if is_pill {
                            l.width = Some(LengthSpec::Shrink);
                            l.flex_shrink = Some(0.0);
                        }
                        l.padding_left = Some(LengthSpec::Px(pad_l));
                        l.padding_top = Some(LengthSpec::Px(pad_t));
                        l.padding_right = Some(LengthSpec::Px(pad_r));
                        l.padding_bottom = Some(LengthSpec::Px(pad_b));
                    });
                });
            }
            el.children(
                children
                    .iter()
                    .enumerate()
                    .map(|(i, child)| {
                        node(
                            package,
                            child,
                            command,
                            place.map(|p| p.child(i)).as_ref(),
                            theme,
                            props,
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any()
        }
        Node::Text { id, text, role } => {
            let init_props = props.map(|p| untrack(|| p()));
            let init_text = interpolate_props(text, init_props.as_ref());
            let init_accent = theme.and_then(|t| untrack(|| t.media.with(|m| m.cover_accent)));
            let mut el = widget(Text::new(init_text).style(build_plugin_text_style(
                theme,
                role.as_deref(),
                init_accent,
            )))
            .key(format!("plugin:{package}:{id}"));
            if place.is_some() || props.is_some() || theme.is_some() {
                let place = place.cloned();
                let theme = theme.cloned();
                let props = props.cloned();
                let role = role.clone();
                let fallback_text = text.clone();
                el = el.bind(move |t_widget: &mut Text| {
                    let prop_map = props.as_ref().map(|p| p());
                    let raw = place
                        .as_ref()
                        .and_then(|p| {
                            p.with(|n| match n {
                                Node::Text { text, .. } => Some(text.clone()),
                                _ => None,
                            })
                            .flatten()
                        })
                        .unwrap_or_else(|| fallback_text.clone());
                    let want = interpolate_props(&raw, prop_map.as_ref());
                    if t_widget.value != want {
                        t_widget.value = want;
                    }
                    if let Some(t) = &theme {
                        let accent = t.media.with(|m| m.cover_accent);
                        let next_st = build_plugin_text_style(Some(t), role.as_deref(), accent);
                        if t_widget.style != next_st {
                            t_widget.style = next_st;
                        }
                    }
                });
            }
            el.into_any()
        }
        Node::Button {
            id,
            text,
            command: name,
        } => {
            let name = name.clone();
            let command = command.clone();
            let init_props = props.map(|p| untrack(|| p()));
            let init_label = interpolate_props(text, init_props.as_ref());
            let mut el = widget(Button::new(init_label).size(ControlSize::Small))
                .key(format!("plugin:{package}:{id}"))
                .on_cx(move |_, _: &Activate, cx| {
                    cx.dispatch_program_all(command(
                        serde_json::json!({"type":"command","id":name}),
                    ));
                });
            if place.is_some() || props.is_some() {
                let place = place.cloned();
                let props = props.cloned();
                let fallback_text = text.clone();
                el = el.bind(move |button: &mut Button| {
                    let prop_map = props.as_ref().map(|p| p());
                    let raw = place
                        .as_ref()
                        .and_then(|p| {
                            p.with(|n| match n {
                                Node::Button { text, .. } => Some(text.clone()),
                                _ => None,
                            })
                            .flatten()
                        })
                        .unwrap_or_else(|| fallback_text.clone());
                    let want = interpolate_props(&raw, prop_map.as_ref());
                    if button.label != want {
                        button.label = want;
                    }
                });
            }
            el.into_any()
        }
        Node::Progress {
            id,
            value,
            width,
            height,
        } => {
            let h = height.unwrap_or(6.0);
            let frac = value.clamp(0.0, 1.0);
            let specs = theme.map(|t| {
                (
                    t.ds.resolve_surface(&SurfaceRole::Track)
                        .cloned()
                        .unwrap_or_default(),
                    t.ds.resolve_surface(&SurfaceRole::Fill)
                        .cloned()
                        .unwrap_or_default(),
                )
            });
            let (track_surf, fill_surf) = if let (Some(t), Some((track_spec, fill_spec))) =
                (theme, specs.as_ref())
            {
                let accent = untrack(|| t.media.with(|m| m.cover_accent));
                (
                    Some(Surface::from_design_surface(
                        &t.skin,
                        &t.ds,
                        track_spec,
                        accent,
                        None,
                        t.materials_enabled,
                    )),
                    Some(Surface::from_design_surface(
                        &t.skin,
                        &t.ds,
                        fill_spec,
                        accent,
                        None,
                        t.materials_enabled,
                    )),
                )
            } else {
                (None, None)
            };

            let fill_stack = match fill_surf {
                Some(surf) => surf.stack(Stack::column(0.0)),
                None => Stack::column(0.0).with_layout(|l| {
                    l.paint_colors.background =
                        Some(nana_ui_core::PaintColor::srgb([0.24, 0.59, 0.82, 1.0]));
                }),
            }
            .with_layout(move |l| {
                l.height = Some(LengthSpec::Fill);
                l.width = Some(LengthSpec::Percent(frac * 100.0));
            });

            let mut fill_el = widget(fill_stack).key(format!("plugin:{package}:{id}:fill"));
            if place.is_some() || theme.is_some() {
                let place = place.cloned();
                let theme = theme.cloned();
                let fill_spec = specs.as_ref().map(|(_, f)| f.clone());
                let fallback_frac = frac;
                fill_el = fill_el.bind(move |stack: &mut Stack| {
                    let f = place
                        .as_ref()
                        .and_then(|p| {
                            p.with(|n| match n {
                                Node::Progress { value, .. } => Some(value.clamp(0.0, 1.0)),
                                _ => None,
                            })
                            .flatten()
                        })
                        .unwrap_or(fallback_frac);
                    let surf = theme.as_ref().zip(fill_spec.as_ref()).map(|(t, spec)| {
                        let accent = t.media.with(|m| m.cover_accent);
                        Surface::from_design_surface(
                            &t.skin,
                            &t.ds,
                            spec,
                            accent,
                            None,
                            t.materials_enabled,
                        )
                    });
                    super::restyle(stack, |l| {
                        if let Some(surf) = &surf {
                            surf.apply(l);
                        }
                        l.width = Some(LengthSpec::Percent(f * 100.0));
                        l.height = Some(LengthSpec::Fill);
                    });
                });
            }

            let track_stack = match track_surf {
                Some(surf) => surf.stack(Stack::row(0.0)),
                None => Stack::row(0.0).with_layout(move |l| {
                    l.paint_colors.background =
                        Some(nana_ui_core::PaintColor::srgb([0.5, 0.5, 0.5, 0.25]));
                    l.border_radius = Some(h * 0.5);
                }),
            }
            .with_layout(move |l| {
                l.width = Some(width.map_or(LengthSpec::Fill, LengthSpec::Px));
                l.height = Some(LengthSpec::Px(h));
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            });

            let mut track_el = widget(track_stack).key(format!("plugin:{package}:{id}"));
            if let (Some(t), Some((track_spec, _))) = (theme.cloned(), specs) {
                track_el = track_el.bind(move |stack: &mut Stack| {
                    let accent = t.media.with(|m| m.cover_accent);
                    let surf = Surface::from_design_surface(
                        &t.skin,
                        &t.ds,
                        &track_spec,
                        accent,
                        None,
                        t.materials_enabled,
                    );
                    super::restyle(stack, |l| {
                        surf.apply(l);
                    });
                });
            }
            track_el.children(fill_el).into_any()
        }
        Node::Canvas {
            id,
            width,
            height,
            draw,
        } => {
            // The painter is swapped only for other commands: one with the
            // same key would be kept anyway, so the copy is skipped too.
            let mut shown = draw_key(draw);
            follow(
                widget(
                    Stack::column(0.)
                        .width(LengthSpec::Px(*width))
                        .height(LengthSpec::Px(*height))
                        .painter(Canvas {
                            draw: draw.clone(),
                            key: shown,
                        })
                        .with_layout(|l| {
                            l.overflow_x = OverflowSpec::Hidden;
                            l.overflow_y = OverflowSpec::Hidden;
                        }),
                )
                .key(format!("plugin:{package}:{id}")),
                place,
                move |stack: &mut Stack, n| {
                    if let Node::Canvas { draw, .. } = n {
                        let key = draw_key(draw);
                        if key != shown {
                            shown = key;
                            *stack = stack.clone().painter(Canvas {
                                draw: draw.clone(),
                                key,
                            });
                        }
                    }
                },
            )
            .into_any()
        }
    }
}

/// What a mount's views are built from, leaving out what they show: while
/// it holds, updates are written into the widgets already there.
#[derive(Clone, PartialEq)]
enum Shape {
    Column {
        id: String,
        gap: Option<f32>,
        surface: Option<String>,
        children: Vec<Shape>,
    },
    Row {
        id: String,
        gap: Option<f32>,
        surface: Option<String>,
        children: Vec<Shape>,
    },
    Text {
        id: String,
        role: Option<String>,
    },
    Button {
        id: String,
        command: String,
    },
    Progress {
        id: String,
        width: Option<f32>,
        height: Option<f32>,
    },
    Canvas {
        id: String,
        width: f32,
        height: f32,
    },
}

impl Shape {
    fn of(n: &Node) -> Self {
        let children = |children: &[Node]| children.iter().map(Self::of).collect();
        match n {
            Node::Column {
                id,
                children: c,
                gap,
                surface,
            } => Self::Column {
                id: id.clone(),
                gap: *gap,
                surface: surface.clone(),
                children: children(c),
            },
            Node::Row {
                id,
                children: c,
                gap,
                surface,
            } => Self::Row {
                id: id.clone(),
                gap: *gap,
                surface: surface.clone(),
                children: children(c),
            },
            Node::Text { id, role, .. } => Self::Text {
                id: id.clone(),
                role: role.clone(),
            },
            Node::Button { id, command, .. } => Self::Button {
                id: id.clone(),
                command: command.clone(),
            },
            Node::Progress {
                id, width, height, ..
            } => Self::Progress {
                id: id.clone(),
                width: *width,
                height: *height,
            },
            Node::Canvas {
                id, width, height, ..
            } => Self::Canvas {
                id: id.clone(),
                width: *width,
                height: *height,
            },
        }
    }
}

/// The views running plugins mount at `slot`; `command(package)` routes a
/// widget's events back to that package's process.
pub fn mounted<M: Send + 'static>(
    ui: Stage,
    slot: Mount,
    command: impl Fn(String) -> Command<M> + Send + Sync + 'static,
) -> AnyView {
    let command = Arc::new(command);
    // Rebuilt only when this mount's shape changes: not on every update,
    // nor when another mount or another package changes.
    let shape = move || {
        ui.plugin_views.with(|updates| {
            let mut packages: Vec<(String, Vec<Shape>)> = updates
                .iter()
                .map(|(id, update)| {
                    let views: Vec<_> = update
                        .views
                        .iter()
                        .filter(|view| view.slot == slot)
                        .map(|view| Shape::of(&view.root))
                        .collect();
                    (id.clone(), views)
                })
                .filter(|(_, views)| !views.is_empty())
                .collect();
            packages.sort_by(|a, b| a.0.cmp(&b.0));
            packages
        })
    };
    dynamic(shape, move |packages| {
        let views = ui.plugin_views.with_untracked(|updates| {
            packages
                .iter()
                .filter_map(|(id, _)| updates.get_key_value(id))
                .flat_map(|(id, update)| {
                    let command = command(id.clone());
                    update
                        .views
                        .iter()
                        .filter(|view| view.slot == slot)
                        .enumerate()
                        .map(|(index, view)| {
                            let place = Place {
                                ui,
                                package: id.clone(),
                                target: PlaceTarget::Slot { slot, view: index },
                                path: Vec::new(),
                            };
                            node(id, &view.root, &command, Some(&place), None, None)
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        });
        widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
            .children(views)
            .into_any()
    })
    .into_any()
}

/// Mount a named scene component exported by `package` inside a declarative template,
/// applying the active skin's [`DesignSystem`] styling and mutating in place when shape matches.
pub fn scene_component<M: Send + 'static>(
    ui: Stage,
    package: String,
    component: String,
    theme: SceneTheme,
    props: Option<PropsProvider>,
    command: Command<M>,
) -> AnyView {
    let pkg_shape = package.clone();
    let comp_shape = component.clone();
    let shape = move || {
        ui.plugin_views.with(|updates| {
            updates
                .get(&pkg_shape)
                .and_then(|u| u.components.iter().find(|c| c.name == comp_shape))
                .map(|c| Shape::of(&c.root))
        })
    };
    dynamic(shape, move |maybe_shape| {
        if maybe_shape.is_none() {
            return widget(Stack::column(0.0)).into_any();
        }
        let Some(rendered) = ui.plugin_views.with_untracked(|updates| {
            let comp = updates
                .get(&package)?
                .components
                .iter()
                .find(|c| c.name == component)?;
            let place = Place {
                ui,
                package: package.clone(),
                target: PlaceTarget::Component {
                    name: component.clone(),
                },
                path: Vec::new(),
            };
            Some(node(
                &package,
                &comp.root,
                &command,
                Some(&place),
                Some(&theme),
                props.as_ref(),
            ))
        }) else {
            return widget(Stack::column(0.0)).into_any();
        };
        rendered
    })
    .into_any()
}

pub fn integrity_label(
    ui: Stage,
    status: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match status {
        Ok(Some(s)) => format!(
            "{} · {} · {} {}",
            ui.now_t("package-signature-valid"),
            fingerprint(&s.fingerprint),
            s.protected.len(),
            ui.now_t("package-protected-files")
        ),
        Ok(None) => ui.now_t("package-unsigned"),
        Err(error) => format!("{}: {error}", ui.now_t("package-integrity-failed")),
    }
}
/// Where an installed package comes from, as the package lists show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Shipped inside NanaType.
    Builtin,
    /// Imported from a file or folder; nothing vouches for its source.
    ThirdParty,
    /// Its seal no longer matches its files.
    Tampered,
}

impl Provenance {
    pub fn of(
        origin: &nanatype_theme::SkinOrigin,
        integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
    ) -> Self {
        use nanatype_theme::SkinOrigin;
        match origin {
            SkinOrigin::Builtin => Self::Builtin,
            _ if integrity.is_err() => Self::Tampered,
            SkinOrigin::Directory(_) | SkinOrigin::Archive(_) => Self::ThirdParty,
        }
    }
}

/// The source badge: built-in, third-party, or the failed integrity check.
pub fn provenance_label(
    ui: Stage,
    provenance: Provenance,
    integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match provenance {
        Provenance::Builtin => ui.now_t("package-source-builtin"),
        Provenance::ThirdParty => ui.now_t("package-source-third-party"),
        Provenance::Tampered => integrity_label(ui, integrity),
    }
}

pub fn fingerprint(hash: &str) -> String {
    hash.as_bytes()
        .chunks(8)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}
