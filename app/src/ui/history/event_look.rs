use nanatype_model::{Document, EventKind, HistoryItem, Inline, Rgba8, SourceKind};
use nanatype_skin::{EventPriceColor, HistoryEventLayout, Skin};
use nanatype_template::Edges;

/// A gift, paid message or membership as the skin dresses it, every
/// fallback to the message row already applied.
#[derive(Clone)]
pub(crate) struct EventLook {
    pub layout: HistoryEventLayout,
    pub style: nanatype_skin::HistoryEventStyle,
    /// The colour under the text; the bubble's when the row has no own fill.
    pub fill: Rgba8,
    pub text: Rgba8,
    pub name: Rgba8,
    pub icon: Rgba8,
    pub opacity: f32,
    pub scale: f32,
    pub pad: Edges,
    /// The platform's colour for the amount, where the skin wants it.
    pub price: Option<(EventPriceColor, Rgba8)>,
    /// The kind's own table asks for that colour, so the kind's rules in the
    /// stylesheet don't replace it.
    pub price_for_kind: bool,
    /// The amount in its pill: text, fill, lettering.
    pub badge: Option<(String, Rgba8, Rgba8)>,
}

impl EventLook {
    pub(crate) fn of(skin: &Skin, item: &HistoryItem) -> Option<Self> {
        let h = &skin.history;
        if item.kind != SourceKind::Event {
            return None;
        }
        let info = item.event.as_ref();
        let events = h.event.as_ref()?;
        let kind = info.map_or(EventKind::Notice, |e| e.kind);
        let style = events.resolve(kind);
        let colors = &events.colors[&kind];
        let placement = style.price_color.unwrap_or_default();
        let price = info
            .and_then(|e| e.color)
            .filter(|_| placement != EventPriceColor::None)
            .map(|rgb| Rgba8::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
        let filled = price.filter(|_| placement == EventPriceColor::Fill);
        let fill = filled.unwrap_or(colors.fill);
        // Only a fill that hides what is behind it can be measured against.
        let opaque = fill.a >= 128;
        let readable = |wanted: Rgba8, least: f32, otherwise: Rgba8| {
            if opaque && crate::skin_theme::contrast(wanted, fill) < least {
                otherwise
            } else {
                wanted
            }
        };
        let text = readable(colors.text, 4.5, crate::skin_theme::on(fill));
        // The skin chose its name and icon colours for its own fill, not
        // for whichever colour the platform hands over.
        let on_fill = |wanted: Rgba8| match filled {
            Some(_) => text,
            None => readable(wanted, 3.0, text),
        };
        let name = on_fill(colors.name);
        let icon = on_fill(colors.icon.unwrap_or(name));
        let badge = info
            .and_then(|e| e.amount.clone())
            .filter(|_| style.badge == Some(true) || placement == EventPriceColor::Badge)
            .map(|amount| {
                let (plate, lettering) = match price {
                    Some(price) if placement == EventPriceColor::Badge => {
                        (price, crate::skin_theme::on(price))
                    }
                    // On the platform's colour the pill takes the text's.
                    Some(_) if filled.is_some() => (text, fill),
                    _ => {
                        let plate = colors.badge.unwrap_or(skin.palette().accent);
                        let lettering = colors.badge_text.unwrap_or(Rgba8::WHITE);
                        if crate::skin_theme::contrast(lettering, plate) < 4.5 {
                            (plate, crate::skin_theme::on(plate))
                        } else {
                            (plate, lettering)
                        }
                    }
                };
                (amount, plate, lettering)
            });
        Some(Self {
            layout: style.layout.unwrap_or_default(),
            fill,
            text,
            name,
            icon,
            opacity: style
                .opacity
                .unwrap_or(if colors.has_surface || filled.is_some() {
                    1.0
                } else {
                    h.chat.bubble_opacity
                })
                .clamp(0.0, 1.0),
            scale: style.text_scale.unwrap_or(h.chat.text_scale),
            pad: colors.padding,
            price: price.map(|price| (placement, price)),
            price_for_kind: events.of(kind).is_some_and(|own| own.price_color.is_some()),
            badge,
            style,
        })
    }

    /// The row's text as this look shows it: without the amount the badge
    /// already carries.
    pub(crate) fn dress(&self, doc: &Document) -> Document {
        let mut inlines: Vec<Inline> = doc
            .paragraphs
            .iter()
            .flat_map(|p| p.inlines.iter().cloned())
            .collect();
        if let Some((amount, ..)) = &self.badge
            && matches!(inlines.first(), Some(Inline::Text(run)) if run.text.trim_end() == amount)
        {
            inlines.remove(0);
        }
        if inlines.is_empty() {
            Document::new()
        } else {
            Document::from_inlines(inlines)
        }
    }
}
