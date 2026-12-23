//! The left column: the whole skin, then every component in use with its
//! window and output switches. Picking one opens its settings beside it.

use nana_ui::runtime::view::untrack;

use super::*;
use crate::ui::preview::{pending, skin_of, staged};
use crate::ui::settings::pages::skin_grid::flush_thumb_well;

/// Height of the skin card's thumbnail.
const THUMB_H: f32 = 84.0;

/// Select what the editor shows: a component, or the whole skin. In a narrow
/// window the editor is under the list, so bring it into view.
pub(super) fn select(ui: Ui, id: Option<OverlayId>) {
    ui.settings_ui.component.set(id);
    ui.settings_ui.reveal.set(Some((
        crate::ui::settings::SettingsAnchor {
            anchor_id: "component-editor",
            ..crate::ui::settings::SettingsAnchor::CUSTOM_OVERLAYS
        },
        std::time::Instant::now(),
    )));
}

/// A selectable card or row's frame.
fn item(name: String) -> ListItem {
    let mut item = ListItem::new(name).auto_height(true);
    item.style.set_radius(Some(RadiusTier::Md));
    let l = Arc::make_mut(&mut item.style.layout);
    l.width = Some(LengthSpec::Fill);
    l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
    l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
    item
}

/// `view` inside its card by what its own padding leaves of the card's, so
/// its text lines up with other cards' rows.
fn inset_in_card(view: AnyView) -> Row {
    Row::inset(
        widget(
            Stack::column(0.0)
                .padding_step(inset::step::BAR_Y, inset::step::CHIP_Y)
                .width(LengthSpec::Fill),
        )
        .children(view),
    )
}

/// "Has unapplied changes", or `rest`, under a name.
fn subtitle(
    ui: Ui,
    changed: impl Fn() -> bool + Send + 'static,
    rest: impl Fn() -> String + Send + 'static,
) -> AnyView {
    widget(
        Text::new("")
            .style(Type::Caption.one_line())
            .color(SemanticColorRole::Muted),
    )
    .bind(move |t: &mut Text| {
        let (text, role) = if changed() {
            (
                I18N.t_in(ui.chrome.locale.get(), "look-unapplied"),
                SemanticColorRole::Warning,
            )
        } else {
            (rest(), SemanticColorRole::Muted)
        };
        if t.value != text {
            t.value = text;
        }
        t.style.set_foreground(Some(role));
    })
    .into_any()
}

/// The whole skin: its miniature, name and tags.
fn skin_card(ui: Ui) -> AnyView {
    let card = dynamic(
        move || {
            (
                staged(*ui).skin.id.clone(),
                ui.media.skins.with(|rows| Arc::as_ptr(rows) as usize),
                ui.chrome.chrome_dark.get(),
                ui.chrome.locale.get(),
            )
        },
        move |(id, _, dark, locale)| {
            let row = ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == *id).cloned());
            let name = row.as_ref().map_or_else(|| id.clone(), |r| r.name.clone());
            let thumb = row
                .as_ref()
                .filter(|r| r.skin.is_some())
                .map(|r| flush_thumb_well(r, THUMB_H, *dark));
            let (locale, id) = (*locale, id.clone());
            let tags = row.map_or_else(String::new, |r| match &r.error {
                Some(_) => I18N.t_in(locale, "skins-broken"),
                None => skins::tag_line(locale, &r),
            });
            let mut item = item(name.clone());
            // The thumbnail runs to the card's edges; the card has the border.
            item.style = item.style.border(SemanticColorRole::BorderSoft, 0.0);
            item.style.set_control_padding_x(None);
            Arc::make_mut(&mut item.style.layout).padding_top = Some(LengthSpec::Px(0.0));
            widget(item)
                .key("component-select-skin")
                .bind(move |i: &mut ListItem| i.selected = open_component(ui).is_none())
                .on(move |_: &Activate| select(ui, None))
                .content(crate::ui::kit::skin_card_tile(
                    thumb.into_any(),
                    widget(Text::new(name).style(Type::Label.one_line())).into_any(),
                    Some(subtitle(
                        ui,
                        move || pending(ui).touches_skin(&id),
                        move || tags.clone(),
                    )),
                    gap::step::TIGHT,
                    inset::CARD - crate::ui::kit::HAIRLINE,
                ))
                .into_any()
        },
    );
    anchor(
        "skins",
        widget(Stack::column(0.0).gap_step(gap::step::GROUP)).children((
            crate::ui::kit::section_heading(ui.now_t("components-whole-skin"), ().into_any()),
            // The card is the choice itself, so its selected fill covers it.
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .radius(RadiusTier::Md)
                    .surface(SemanticColorRole::Surface)
                    .border(SemanticColorRole::BorderSoft, crate::ui::kit::HAIRLINE)
                    .with_layout(|l| {
                        l.overflow_x = nana_ui_core::OverflowSpec::Hidden;
                        l.overflow_y = nana_ui_core::OverflowSpec::Hidden;
                    }),
            )
            .children(card),
        )),
    )
}

/// What a component shows and, when it is its own, the skin it wears.
fn component_detail(ui: Ui, id: &OverlayId, name: &str) -> String {
    let s = staged(*ui);
    let drawn = choices::drawn(ui, id);
    let template = id
        .template(&s, &drawn.skin, Some(&drawn.external))
        .map(|t| nanatype_pkg::localized(&t.spec.name, ui.chrome.locale.get().tag(), "").to_owned())
        .unwrap_or_default();
    let skin = skin_of(&s, id);
    if skin == s.skin.id {
        // Named after its template, it would only say its name twice.
        return if template == name {
            I18N.t_in(ui.chrome.locale.get(), "components-follows-skin")
        } else {
            template
        };
    }
    let skin = ui.media.skins.with(|rows| {
        rows.iter()
            .find(|r| r.id == skin)
            .map_or_else(|| skin.to_owned(), |r| r.name.clone())
    });
    if template == name {
        skin
    } else {
        format!("{template} · {skin}")
    }
}

fn component_row(ui: Ui, id: OverlayId, name: String) -> AnyView {
    let key = component_key(&id);
    let (selected, pick) = (id.clone(), id.clone());
    let (changed, detail, own_name) = (id.clone(), id.clone(), name.clone());
    widget(item(name.clone()))
        .key(format!("component-select-{key}"))
        .bind(move |i: &mut ListItem| {
            i.selected = open_component(ui).as_ref() == Some(&selected);
        })
        .on(move |_: &Activate| select(ui, Some(pick.clone())))
        .content(
            widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children((
                widget(Text::new(name.clone()).style(Type::Label.one_line())),
                subtitle(
                    ui,
                    move || pending(ui).touches(&changed, skin_of(&staged(*ui), &changed)),
                    move || component_detail(ui, &detail, &own_name),
                ),
            )),
        )
        .trailing(crate::ui::kit::hstack((
            window::visible_toggle(ui, &id, &name),
            window::output_toggle(ui, &id, &name),
        )))
        .into_any()
}

/// The components in use and the button that adds one.
fn component_list(ui: Ui) -> AnyView {
    dynamic(
        move || {
            // What names and orders the rows; everything else in them
            // follows the settings by itself.
            let s = staged(*ui);
            let rows: Vec<(OverlayId, String)> = in_use(&s)
                .into_iter()
                .map(|id| {
                    let name = name_in(ui, &s, &id);
                    (id, name)
                })
                .collect();
            (rows, ui.chrome.locale.get())
        },
        move |(ids, _)| {
            let rows: Vec<Row> = ids
                .iter()
                .cloned()
                .map(|(id, name)| inset_in_card(component_row(ui, id, name)))
                .collect();
            let add = widget(
                Button::new(ui.now_t("components-add"))
                    .icon(ti::PLUS)
                    .size(ControlSize::Small),
            )
            .key("components-add")
            .on(move |_: &Activate| ui.settings_ui.component_add.set(true));
            // The anchor sits on a box of its own: a switch over views lays
            // out none to scroll to.
            anchor(
                "components",
                widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::GROUP)
                        .align(AlignSpec::Stretch)
                        .width(LengthSpec::Fill),
                )
                .children((section(ui, "components-in-use", rows), add)),
            )
        },
    )
    .into_any()
}

pub(super) fn list(ui: Ui) -> AnyView {
    untrack(|| {
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::GROUP)
                .width(LengthSpec::Fill),
        )
        .children((skin_card(ui), component_list(ui)))
        .into_any()
    })
}
