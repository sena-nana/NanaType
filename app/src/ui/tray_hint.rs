//! Startup system-tray guide popup shown in the bottom-right corner when
//! NanaType launches with a tray icon.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{IntoView, widget};
use nana_ui::runtime::{Activate, Button, IconButton, Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ControlSize, ElevationRole, LengthSpec,
    RadiusTier, SemanticColorRole,
};

use super::{I18N, Ui};
use crate::msg::{Msg, WindowMsg};
use crate::ui::kit::theme::{Chrome, palette};
use crate::ui::kit::{self, Type, float_shadow, gap, inset};
use crate::windows::AppWindow;

const ILLUSTRATION_W: f32 = 112.0;
const ILLUSTRATION_H: f32 = 80.0;

fn hex(color: nana_ui::theme::SemanticColor) -> String {
    let c = crate::skin_theme::rgba8(color);
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// Pure-vector illustration of the taskbar notification area, overflow chevron,
/// and NanaType's tray icon being clicked.
pub fn tray_guide_svg(chrome: Chrome) -> String {
    let p = palette(chrome);
    let bg = hex(p.background);
    let surface = hex(p.surface);
    let subtle = hex(p.subtle);
    let border = hex(p.border);
    let border_soft = hex(p.border_soft);
    let text = hex(p.text);
    let muted = hex(p.muted);
    let faint = hex(p.faint);
    let accent = hex(p.accent);
    let accent_soft_bg = hex(p.selected);

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="224" height="160" viewBox="0 0 112 80" fill="none">
  <defs>
    <linearGradient id="nt-tray-bg" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#35adff"/>
      <stop offset="100%" stop-color="#0b66d4"/>
    </linearGradient>
    <clipPath id="nt-screen-clip">
      <rect x="1" y="1" width="110" height="78" rx="10"/>
    </clipPath>
  </defs>
  <g clip-path="url(#nt-screen-clip)">
    <rect x="1" y="1" width="110" height="78" fill="{bg}"/>
    <rect x="1" y="56" width="110" height="23" fill="{subtle}"/>
    <line x1="1" y1="56" x2="111" y2="56" stroke="{border_soft}" stroke-width="1"/>
    <rect x="29" y="60" width="18" height="14" rx="4" fill="{accent_soft_bg}" stroke="{accent}" stroke-width="1"/>
    <polyline points="34.5,68.5 38,65 41.5,68.5" stroke="{accent}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>
    <circle cx="57" cy="67" r="2.2" fill="{faint}"/>
    <circle cx="67" cy="67" r="2.2" fill="{faint}"/>
    <circle cx="77" cy="67" r="2.2" fill="{muted}"/>
    <rect x="86" y="63.5" width="16" height="2.6" rx="1.3" fill="{muted}"/>
    <rect x="90" y="68.5" width="12" height="2.2" rx="1.1" fill="{faint}"/>
  </g>
  <rect x="1" y="1" width="110" height="78" rx="10" stroke="{border_soft}" stroke-width="1"/>
  <path d="M 18 8 H 66 A 8 8 0 0 1 74 16 V 38 A 8 8 0 0 1 66 46 H 42.5 L 38 51.5 L 33.5 46 H 18 A 8 8 0 0 1 10 38 V 16 A 8 8 0 0 1 18 8 Z" fill="{surface}" stroke="{border}" stroke-width="1.1"/>
  <rect x="16" y="18" width="12" height="12" rx="3.5" fill="{subtle}" stroke="{border_soft}" stroke-width="0.9"/>
  <rect x="56" y="18" width="12" height="12" rx="3.5" fill="{subtle}" stroke="{border_soft}" stroke-width="0.9"/>
  <circle cx="42" cy="24" r="12" stroke="{accent}" stroke-width="1.1" stroke-dasharray="2.4 2.4" opacity="0.75"/>
  <g transform="translate(33 15)">
    <rect width="18" height="18" rx="5" fill="url(#nt-tray-bg)"/>
    <path d="M 4.2 4.3 H 13.8 A 2.1 2.1 0 0 1 15.9 6.4 V 10.6 A 2.1 2.1 0 0 1 13.8 12.7 H 7.6 L 4.6 15.2 L 5.6 12.7 H 4.2 A 2.1 2.1 0 0 1 2.1 10.6 V 6.4 A 2.1 2.1 0 0 1 4.2 4.3 Z" fill="#ffffff"/>
    <circle cx="6.7" cy="8.5" r="1.25" fill="#0b74d6"/>
    <circle cx="9.8" cy="8.5" r="1.25" fill="#0b74d6"/>
    <rect x="12.1" y="6.2" width="1.7" height="4.6" rx="0.85" fill="#e86a92"/>
  </g>
  <path d="M 45.5 26.5 L 45.5 40.5 L 48.8 37.2 L 51.3 42.4 L 53.5 41.3 L 51.0 36.1 L 55.7 36.1 Z" fill="{text}" stroke="{surface}" stroke-width="1.3" stroke-linejoin="round"/>
</svg>"##
    )
}

fn svg_data_url(chrome: Chrome) -> String {
    let svg = tray_guide_svg(chrome);
    format!(
        "data:image/svg+xml;base64,{}",
        crate::assets::base64(svg.as_bytes())
    )
}

/// Startup popup card in the bottom-right corner introducing the tray icon.
pub fn tray_hint_window(ui: Ui) -> impl IntoView {
    let mut title_style = Type::Strong.style();
    {
        let l = Arc::make_mut(&mut title_style.layout);
        l.flex_grow = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let title = widget(Text::new(ui.now_t("tray-hint-title")).style(title_style)).bind(
        move |t: &mut Text| {
            let next = I18N.t_in(ui.chrome.locale.get(), "tray-hint-title");
            if t.value != next {
                t.value = next;
            }
        },
    );

    let close_label = ui.now_t("tray-hint-close");
    let close = widget(
        IconButton::new(ti::X, close_label.clone())
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .with_tooltip(close_label),
    )
    .key("tray-hint-close")
    .bind(move |button: &mut IconButton| {
        let label: Arc<str> = I18N.t_in(ui.chrome.locale.get(), "tray-hint-close").into();
        if button.label != label {
            button.label = Arc::clone(&label);
            if let Some(tooltip) = &mut button.tooltip {
                tooltip.label = label;
            }
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Window(WindowMsg::DismissTrayHint(None)));
    });

    let header = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((title, close));

    let mut body_style = Type::Caption.style();
    {
        let l = Arc::make_mut(&mut body_style.layout);
        l.width = Some(LengthSpec::Fill);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let body = widget(
        Text::new(ui.now_t("tray-hint-body"))
            .style(body_style)
            .color(SemanticColorRole::Muted),
    )
    .bind(move |t: &mut Text| {
        let next = I18N.t_in(ui.chrome.locale.get(), "tray-hint-body");
        if t.value != next {
            t.value = next;
        }
    });

    let reopen = widget(
        Button::new(ui.now_t("tray-hint-reopen"))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("tray-hint-reopen")
    .bind(move |b: &mut Button| {
        let next = I18N.t_in(ui.chrome.locale.get(), "tray-hint-reopen");
        if b.label != next {
            b.label = next;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Input)));
    });

    let quit = widget(
        Button::new(ui.now_t("tray-hint-quit"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("tray-hint-quit")
    .bind(move |b: &mut Button| {
        let next = I18N.t_in(ui.chrome.locale.get(), "tray-hint-quit");
        if b.label != next {
            b.label = next;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Quit);
    });

    let actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((reopen, quit));

    let illustration = widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(ILLUSTRATION_W))
            .height(LengthSpec::Px(ILLUSTRATION_H))
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .key("tray-hint-svg")
    .bind(move |box_: &mut Stack| {
        let url = svg_data_url(Chrome {
            dark: ui.chrome.chrome_dark.get(),
            accent: ui.chrome.chrome_accent.get(),
            high_contrast: ui.chrome.chrome_contrast.get(),
        });
        let paint = &mut box_.layout_mut().paint;
        let changed = !matches!(
            paint.primary_background_image(),
            Some(BackgroundImage::Url { url: current, .. }) if *current == url
        );
        if changed {
            paint.background_layers = vec![BackgroundImage::url_with_fit(
                url,
                BackgroundImageFit::Contain,
            )];
        }
    });

    let card = widget(
        Stack::fill_row(0.0)
            .height(LengthSpec::Fill)
            .gap_step(gap::step::GROUP)
            .padding_step(inset::step::PANEL, inset::step::PANEL)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .border(SemanticColorRole::Border, kit::HAIRLINE)
            .radius(RadiusTier::Lg)
            .elevation(ElevationRole::Overlay),
    )
    .key("tray-hint-window")
    .children((
        illustration,
        widget(kit::grow_column_step(gap::step::CONTROL)).children((
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((header, body)),
            actions,
        )),
    ));

    widget(Stack::fill_column(0.0).with_layout(|l| {
        l.padding_left = Some(LengthSpec::Px(float_shadow::PAD_X));
        l.padding_right = Some(LengthSpec::Px(float_shadow::PAD_X));
        l.padding_top = Some(LengthSpec::Px(float_shadow::PAD_TOP));
        l.padding_bottom = Some(LengthSpec::Px(float_shadow::PAD_BOTTOM));
    }))
    .children(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_settings::{ChromeAccent, Settings};

    #[test]
    fn tray_guide_svg_renders_valid_vector_markup_without_text_elements() {
        for dark in [false, true] {
            for accent in [ChromeAccent::Blue, ChromeAccent::Pink] {
                for high_contrast in [false, true] {
                    let svg = tray_guide_svg(Chrome {
                        dark,
                        accent,
                        high_contrast,
                    });
                    assert!(svg.starts_with("<svg "), "{svg}");
                    assert!(svg.ends_with("</svg>"));
                    assert!(!svg.contains("<text"), "resvg loads no fonts: {svg}");
                    let url = svg_data_url(Chrome {
                        dark,
                        accent,
                        high_contrast,
                    });
                    assert!(url.starts_with("data:image/svg+xml;base64,"));
                }
            }
        }
    }

    #[test]
    fn tray_hint_window_paints_svg_keeps_bounds_and_dispatches_actions() {
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load(nanatype_skin::DEFAULT_SKIN)
            .unwrap()
            .skin;
        let (w, h) = crate::windows::TRAY_HINT_SIZE;

        for locale in Locale::ALL {
            for dark in [false, true] {
                for scale in [1.0f32, 1.5, 2.0] {
                    let ui = Ui::new(Arc::new(Settings::default()), skin.clone(), locale);
                    ui.chrome.chrome_dark.set(dark);
                    let id = DocumentId::new(1).unwrap();
                    let mut doc = RuntimeDocument::new(id);
                    doc.context_mut()
                        .set_theme_tokens(crate::ui::kit::theme::compile(dark))
                        .unwrap();
                    crate::apply_locale(doc.context_mut(), locale);
                    doc.context_mut()
                        .mount_view_root(id, move || tray_hint_window(ui))
                        .unwrap();
                    let mut session =
                        RuntimeAgentSession::new_scaled(doc, w as u32, h as u32, scale).unwrap();
                    for _ in 0..4 {
                        session.flush().unwrap();
                    }

                    let dump = session.accessibility_dump();
                    let find_btn = |key: &str| {
                        let expected = I18N.t_in(locale, key);
                        dump.iter()
                            .find(|n| {
                                n.role == "button" && n.label.as_deref() == Some(expected.as_str())
                            })
                            .cloned()
                            .unwrap_or_else(|| {
                                panic!("missing {key} ({expected}) in {locale:?}@{scale}")
                            })
                    };
                    let close = find_btn("tray-hint-close");
                    let reopen = find_btn("tray-hint-reopen");
                    let quit = find_btn("tray-hint-quit");

                    for btn in [&close, &reopen, &quit] {
                        assert!(
                            btn.bounds.x >= 0.0 && btn.bounds.x + btn.bounds.width <= w + 0.5,
                            "{locale:?}@{scale} button horizontal overflow: {btn:?}"
                        );
                        assert!(
                            btn.bounds.y >= 0.0 && btn.bounds.y + btn.bounds.height <= h + 0.5,
                            "{locale:?}@{scale} button vertical overflow: {btn:?}"
                        );
                    }

                    // Check that all text nodes stay inside the window bounds without clipping.
                    for node in &dump {
                        if node.role == "text" && node.bounds.width > 0.0 {
                            assert!(
                                node.bounds.x >= 0.0
                                    && node.bounds.x + node.bounds.width <= w + 0.5,
                                "{locale:?}@{scale} text horizontal overflow: {:?}",
                                node
                            );
                            assert!(
                                node.bounds.y >= 0.0
                                    && node.bounds.y + node.bounds.height <= h + 0.5,
                                "{locale:?}@{scale} text vertical overflow: {:?}",
                                node
                            );
                        }
                    }

                    // Confirm resvg decoded and painted the SVG illustration on the left side,
                    // that the card surface fills the inner card height, and that the overlay
                    // drop shadow bleeds into the transparent bottom margin.
                    if scale == 1.0 && !dark {
                        nana_ui_devtools::agent::AgentSession::set_clear(
                            &mut session,
                            Some([0.0, 0.0, 0.0, 0.0]),
                        );
                        let (size, rgba) = session.screenshot_rgba().unwrap();
                        let pad_x = float_shadow::PAD_X as u32;
                        let pad_top = float_shadow::PAD_TOP as u32;
                        let pad_bottom = float_shadow::PAD_BOTTOM as u32;
                        let bottom_y = size.height.saturating_sub(pad_bottom + 4);
                        let bottom_idx = ((bottom_y * size.width + size.width / 2) * 4) as usize;
                        assert_eq!(
                            rgba[bottom_idx + 3],
                            255,
                            "{locale:?}: tray-hint-window surface must fill bottom of {w}x{h}"
                        );
                        let shadow_y = size.height.saturating_sub(pad_bottom).saturating_add(6);
                        let shadow_idx = ((shadow_y * size.width + size.width / 2) * 4) as usize;
                        let shadow_alpha = rgba[shadow_idx + 3];
                        assert!(
                            shadow_alpha > 0 && shadow_alpha < 255,
                            "{locale:?}: expected translucent drop shadow under tray-hint-window at y={shadow_y}, got alpha={shadow_alpha}"
                        );
                        let mut unique_colors = std::collections::HashSet::new();
                        for py in (pad_top + 24)..size.height.saturating_sub(pad_bottom + 24) {
                            for px in (pad_x + 20)..(pad_x + 120).min(size.width) {
                                let idx = ((py * size.width + px) * 4) as usize;
                                unique_colors.insert([
                                    rgba[idx],
                                    rgba[idx + 1],
                                    rgba[idx + 2],
                                    rgba[idx + 3],
                                ]);
                            }
                        }
                        assert!(
                            unique_colors.len() > 8,
                            "{locale:?}: expected non-uniform SVG pixels, got {}",
                            unique_colors.len()
                        );
                    }

                    if scale == 1.0 && !dark {
                        let click = |s: &mut RuntimeAgentSession,
                                     btn: &nana_ui_devtools::agent::AccessibilityDumpNode| {
                            s.click_xy(
                                btn.bounds.x + btn.bounds.width / 2.0,
                                btn.bounds.y + btn.bounds.height / 2.0,
                            )
                            .unwrap();
                            s.flush().unwrap();
                            s.document_mut().context_mut().take_program_messages()
                        };

                        let msgs = click(&mut session, &close);
                        assert!(
                            msgs.into_iter().any(|m| m.downcast::<Msg>().is_ok_and(
                                |msg| matches!(*msg, Msg::Window(WindowMsg::DismissTrayHint(None)))
                            )),
                            "{locale:?}: close click must emit DismissTrayHint"
                        );

                        let msgs = click(&mut session, &reopen);
                        assert!(
                            msgs.into_iter().any(|m| m.downcast::<Msg>().is_ok_and(
                                |msg| matches!(
                                    *msg,
                                    Msg::Window(WindowMsg::Show(AppWindow::Input))
                                )
                            )),
                            "{locale:?}: reopen click must emit Show(Input)"
                        );

                        let msgs = click(&mut session, &quit);
                        assert!(
                            msgs.into_iter().any(|m| m
                                .downcast::<Msg>()
                                .is_ok_and(|msg| matches!(*msg, Msg::Quit))),
                            "{locale:?}: quit click must emit Quit"
                        );
                    }
                }
            }
        }
    }
}
