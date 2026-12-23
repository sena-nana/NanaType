//! The bar under the Skins & components page: what has changed in the preview
//! only, and the two things to do with it.
use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, untrack, widget};
use nana_ui::runtime::{Activate, Button, Stack, Text};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, SemanticColorRole};

use crate::msg::{Msg, SkinMsg};
use crate::ui::Ui;
use crate::ui::kit::{self, Type, gap, inset};
use crate::ui::preview::{Change, Pending, discard, pending, skin_of, staged};
use crate::windows::OverlayId;

/// What the changes are of, each once: a component by its name, the whole
/// skin by its own. A component's changes in a skin it is not drawn in name
/// that skin too.
fn names(ui: Ui, pending: &Pending) -> Vec<String> {
    let s = staged(*ui);
    let skin_name = |id: &str| {
        ui.media.skins.with(|rows| {
            rows.iter()
                .find(|r| r.id == id)
                .map_or_else(|| id.to_owned(), |r| r.name.clone())
        })
    };
    let name = |c: &Change| match &c.surface {
        None => skin_name(c.skin.as_deref().unwrap_or(&s.skin.id)),
        Some(key) => {
            let id = OverlayId::all_in(&s)
                .into_iter()
                .find(|id| *id.surface_key() == **key);
            let name = id.as_ref().map_or_else(
                || key.clone(),
                |id| crate::ui::settings::name_in(ui, &s, id),
            );
            match &c.skin {
                Some(skin) if id.is_none_or(|id| skin_of(&s, &id) != skin) => {
                    format!("{name} ({})", skin_name(skin))
                }
                _ => name,
            }
        }
    };
    let mut names: Vec<String> = Vec::new();
    for change in &pending.changes {
        let name = name(change);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Nothing while everything is applied.
pub(in crate::ui::settings) fn apply_bar(ui: Ui) -> AnyView {
    dynamic(
        move || {
            let pending = pending(ui);
            (
                pending.changes.len(),
                pending.invalid,
                names(ui, &pending),
                ui.chrome.locale.get(),
            )
        },
        move |(count, invalid, names, _)| {
            if *count == 0 {
                return None;
            }
            let (detail, tone) = if *invalid {
                (ui.now_t("skin-edit-invalid"), SemanticColorRole::Danger)
            } else {
                (
                    names.join(&ui.now_t("look-changes-separator")),
                    SemanticColorRole::Muted,
                )
            };
            let mut apply = Button::new(ui.now_t("look-apply"))
                .icon(ti::CHECK)
                .size(ControlSize::Small)
                .kind(ButtonKind::Primary);
            apply.disabled = *invalid;
            Arc::make_mut(&mut apply.style.layout).flex_shrink = Some(0.0);
            Some(
                widget(
                    Stack::column(0.0)
                        .surface(SemanticColorRole::Surface)
                        .with_layout(|l| l.flex_shrink = Some(0.0)),
                )
                .key("look-apply-bar")
                .children((
                    kit::rule(),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill)
                            .padding_step(inset::step::PAGE, inset::step::BAR_Y),
                    )
                    .children((
                        widget(kit::grow_column_step(gap::step::HAIR)).children((
                            Type::Strong
                                .view(ui.tr("look-changes", &[("count", (*count as i64).into())])),
                            widget(
                                Text::new(detail)
                                    .style(Type::Caption.one_line())
                                    .color(tone),
                            ),
                        )),
                        widget(
                            Button::new(ui.now_t("look-discard"))
                                .size(ControlSize::Small)
                                .kind(ButtonKind::Subtle),
                        )
                        .key("look-discard")
                        .on(move |_: &Activate| discard(*ui)),
                        widget(apply)
                            .key("look-apply")
                            .on_cx(move |_, _: &Activate, cx| {
                                let pending = untrack(|| pending(ui));
                                if !pending.invalid && !pending.changes.is_empty() {
                                    cx.dispatch_program_all(Msg::Skin(SkinMsg::ApplyLook(
                                        Box::new(pending),
                                    )));
                                }
                            }),
                    )),
                )),
            )
        },
    )
    .into_any()
}
