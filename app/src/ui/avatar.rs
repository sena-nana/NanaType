//! Round avatars and pictures that update in place as their files arrive.

use std::sync::Arc;

use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{NodeStyle, Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, JustifySpec, LengthSpec, RadiusTier,
};

use super::Stage;

/// A round avatar: the name's first letter on the accent colour, with the
/// picture (when there is one) laid over it, so a picture that is still
/// loading, or cannot be read, leaves the initial rather than an empty
/// circle. (NanaUI's `Avatar` samples a host texture and leaves an empty
/// slot a plain grey circle, without initials, so it cannot stand in.)
pub fn asset_avatar(
    ui: Stage,
    asset: Option<String>,
    name: &str,
    size: f32,
    accent: [f32; 4],
) -> AnyView {
    let lum = 0.2126 * accent[0] + 0.7152 * accent[1] + 0.0722 * accent[2];
    let fg = if lum > 0.42 {
        [24.0 / 255.0, 24.0 / 255.0, 28.0 / 255.0, 1.0]
    } else {
        [1.0; 4]
    };
    asset_avatar_with_fg(ui, asset, name, size, accent, fg)
}

pub fn asset_avatar_with_fg(
    ui: Stage,
    asset: Option<String>,
    name: &str,
    size: f32,
    accent: [f32; 4],
    fg: [f32; 4],
) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        // Scale initial with avatar size without a TypeRole override resetting font_size.
        l.font_size = Some((size * 0.48).round().max(10.0));
        l.font_weight = Some(700);
        l.line_height = Some(nana_ui_core::LineHeightSpec::Relative(1.0));
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(fg));
    }
    let initial = name.chars().next().map(String::from).unwrap_or_default();
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(size))
            .height(LengthSpec::Px(size))
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .radius(RadiusTier::Full)
            .with_layout(move |l| {
                l.position = nana_ui_core::PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(accent));
            }),
    )
    .children((
        widget(Text::new(initial).decorative().style(st)),
        reactive_picture(ui, asset, size / 2.0),
    ))
    .into_any()
}

/// Updates only the image node; late downloads never remount a message.
pub fn reactive_picture(ui: Stage, asset: Option<String>, radius: f32) -> AnyView {
    widget(
        super::kit::corner(Stack::row(0.0), radius).with_layout(move |l| {
            l.position = nana_ui_core::PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.offset_top = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            l.pointer_events = Some(nana_ui_core::PointerEventsSpec::None);
        }),
    )
    .bind(move |s: &mut Stack| {
        let url = asset.as_ref().and_then(|a| {
            ui.display
                .asset_urls
                .with(|u| u.get(a).cloned())
                .or_else(|| {
                    if a.starts_with("blob:") {
                        None
                    } else if a.contains("://") || a.starts_with("data:") {
                        Some(a.clone())
                    } else {
                        crate::media::url(std::path::Path::new(a), None)
                    }
                })
        });
        let image = url.map(|u| BackgroundImage::url_with_fit(u, BackgroundImageFit::Cover));
        s.layout_mut().paint.background_layers = image.into_iter().collect();
    })
    .into_any()
}
