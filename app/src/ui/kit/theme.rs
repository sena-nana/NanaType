//! The one application theme every window installs: NanaType's capsule design
//! system (Azure Blue and Sakura Pink accents, light and dark), the app's
//! radius steps, its shadows, scrollbar, toast and motion. It never reads the
//! selected skin — only content boxes use skin colours.
//!
//! [`Chrome`] picks the rendition: light or dark, accent palette, and high
//! contrast or not. Output windows always take the plain one
//! ([`Chrome::output`]). The UI scale is not here: the app's own windows zoom
//! their whole content.
//!
//! To change how the app looks, change it here: every window, every page
//! and every part in [`super`] reads these tokens.

use std::sync::Arc;

use nana_ui::theme::{
    ButtonVariantDraft, SemanticColor, SemanticPalette, ThemeDefinition, ThemeId,
};
use nana_ui::{ButtonKind, CompiledTheme, icons_tabler as ti};
use nana_ui_core::{
    EffectTokens, ElevationRole, RadiusTier, ScrollbarRecipe, SemanticColorMix, SemanticColorRole,
    ShadowToken, ShapeRecipe, ThemeMetrics, ToastGlyphs, ToastIndicator, ToastRecipe,
};
use nanatype_settings::ChromeAccent;

/// How the application's own windows are painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chrome {
    pub dark: bool,
    pub accent: ChromeAccent,
    /// Opaque black and white with the strongest accents (≥7:1 text).
    pub high_contrast: bool,
}

impl Chrome {
    /// The plain rendition of `dark`: what output windows always take.
    pub const fn output(dark: bool) -> Self {
        Self {
            dark,
            accent: ChromeAccent::Blue,
            high_contrast: false,
        }
    }
}

impl Chrome {
    /// The chrome `settings` ask for, given what the system reports.
    pub fn of(settings: &nanatype_settings::Settings, system_dark: bool, system_hc: bool) -> Self {
        Self {
            dark: crate::skin_theme::dark_mode(settings.accessibility.chrome, system_dark),
            accent: settings.accessibility.accent,
            high_contrast: settings.accessibility.high_contrast(system_hc),
        }
    }
}

/// The app windows' theme for `chrome`, and the output windows' plain one
/// (the same `Arc` when they agree).
pub fn compile_both(chrome: Chrome) -> (Arc<CompiledTheme>, Arc<CompiledTheme>) {
    let output = compile(Chrome::output(chrome.dark));
    if chrome == Chrome::output(chrome.dark) {
        (output.clone(), output)
    } else {
        (compile(chrome), output)
    }
}

impl From<bool> for Chrome {
    fn from(dark: bool) -> Self {
        Self::output(dark)
    }
}

/// Capsule shape recipe: interactive pills (`button`, `icon_button`, `tag`,
/// `segmented`, `list_item`, `tab`) are fully round; form fields, selects,
/// menus and trees keep `Md`.
pub const CAPSULE_SHAPE: ShapeRecipe = ShapeRecipe {
    button: RadiusTier::Full,
    icon_button: RadiusTier::Full,
    tag: RadiusTier::Full,
    field: RadiusTier::Md,
    select: RadiusTier::Md,
    list_item: RadiusTier::Full,
    segmented: RadiusTier::Full,
    menu_row: RadiusTier::Md,
    tab: RadiusTier::Full,
    radio_row: RadiusTier::Md,
    tree_row: RadiusTier::Md,
};

const BLUE_LIGHT: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(244, 248, 253),
    surface: SemanticColor::rgb8(255, 255, 255),
    subtle: SemanticColor::rgb8(235, 243, 252),
    raised: SemanticColor::rgb8(255, 255, 255),
    header: SemanticColor::rgb8(255, 255, 255),
    hover: SemanticColor::rgb8(223, 236, 250),
    active: SemanticColor::rgb8(202, 223, 247),
    selected: SemanticColor::rgb8(216, 234, 255),
    selected_hover: SemanticColor::rgb8(196, 223, 255),
    selected_pressed: SemanticColor::rgb8(174, 210, 254),
    border: SemanticColor::rgb8(198, 216, 238),
    border_soft: SemanticColor::rgb8(221, 232, 245),
    border_strong: SemanticColor::rgb8(151, 183, 220),
    text: SemanticColor::rgb8(21, 36, 56),
    muted: SemanticColor::rgb8(74, 96, 124),
    faint: SemanticColor::rgb8(124, 144, 168),
    accent: SemanticColor::rgb8(22, 114, 232),
    accent_strong: SemanticColor::rgb8(16, 95, 204),
    accent_soft: SemanticColor::rgba8(22, 114, 232, 0.12),
    accent_soft_hover: SemanticColor::rgba8(22, 114, 232, 0.20),
    accent_soft_pressed: SemanticColor::rgba8(22, 114, 232, 0.28),
    accent_on_soft: SemanticColor::rgb8(15, 78, 168),
    accent_text: SemanticColor::rgb8(255, 255, 255),
    focus_surface: SemanticColor::rgba8(16, 95, 204, 0.94),
    focus_border: SemanticColor::rgb8(16, 95, 204),
    focus_text: SemanticColor::rgb8(255, 255, 255),
    highlight: SemanticColor::rgb8(22, 114, 232),
    highlight_hover: SemanticColor::rgb8(16, 95, 204),
    highlight_pressed: SemanticColor::rgb8(15, 78, 168),
    highlight_text: SemanticColor::rgb8(255, 255, 255),
    success: SemanticColor::rgb8(14, 159, 110),
    warning: SemanticColor::rgb8(217, 130, 11),
    danger: SemanticColor::rgb8(224, 62, 101),
};

const BLUE_DARK: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(18, 22, 29),
    surface: SemanticColor::rgb8(28, 34, 45),
    subtle: SemanticColor::rgb8(23, 28, 37),
    raised: SemanticColor::rgb8(28, 34, 45),
    header: SemanticColor::rgb8(23, 28, 37),
    hover: SemanticColor::rgb8(38, 46, 60),
    active: SemanticColor::rgb8(49, 59, 76),
    selected: SemanticColor::rgb8(30, 54, 84),
    selected_hover: SemanticColor::rgb8(38, 67, 104),
    selected_pressed: SemanticColor::rgb8(25, 45, 72),
    border: SemanticColor::rgb8(60, 73, 94),
    border_soft: SemanticColor::rgb8(42, 52, 69),
    border_strong: SemanticColor::rgb8(88, 107, 135),
    text: SemanticColor::rgb8(236, 242, 248),
    muted: SemanticColor::rgb8(158, 174, 196),
    faint: SemanticColor::rgb8(118, 134, 156),
    accent: SemanticColor::rgb8(106, 176, 255),
    accent_strong: SemanticColor::rgb8(136, 193, 255),
    accent_soft: SemanticColor::rgba8(106, 176, 255, 0.14),
    accent_soft_hover: SemanticColor::rgba8(106, 176, 255, 0.22),
    accent_soft_pressed: SemanticColor::rgba8(106, 176, 255, 0.30),
    accent_on_soft: SemanticColor::rgb8(156, 204, 255),
    accent_text: SemanticColor::rgb8(11, 26, 46),
    focus_surface: SemanticColor::rgba8(106, 176, 255, 0.85),
    focus_border: SemanticColor::rgb8(106, 176, 255),
    focus_text: SemanticColor::rgb8(11, 26, 46),
    highlight: SemanticColor::rgb8(106, 176, 255),
    highlight_hover: SemanticColor::rgb8(136, 193, 255),
    highlight_pressed: SemanticColor::rgb8(74, 152, 245),
    highlight_text: SemanticColor::rgb8(11, 26, 46),
    success: SemanticColor::rgb8(52, 211, 153),
    warning: SemanticColor::rgb8(251, 191, 36),
    danger: SemanticColor::rgb8(251, 113, 133),
};

const PINK_LIGHT: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(253, 245, 249),
    surface: SemanticColor::rgb8(255, 255, 255),
    subtle: SemanticColor::rgb8(252, 238, 245),
    raised: SemanticColor::rgb8(255, 255, 255),
    header: SemanticColor::rgb8(255, 255, 255),
    hover: SemanticColor::rgb8(249, 226, 238),
    active: SemanticColor::rgb8(244, 207, 226),
    selected: SemanticColor::rgb8(255, 224, 239),
    selected_hover: SemanticColor::rgb8(252, 205, 229),
    selected_pressed: SemanticColor::rgb8(246, 184, 216),
    border: SemanticColor::rgb8(236, 204, 220),
    border_soft: SemanticColor::rgb8(244, 223, 234),
    border_strong: SemanticColor::rgb8(214, 158, 188),
    text: SemanticColor::rgb8(52, 24, 40),
    muted: SemanticColor::rgb8(116, 74, 97),
    faint: SemanticColor::rgb8(164, 126, 147),
    accent: SemanticColor::rgb8(214, 49, 122),
    accent_strong: SemanticColor::rgb8(184, 34, 102),
    accent_soft: SemanticColor::rgba8(214, 49, 122, 0.12),
    accent_soft_hover: SemanticColor::rgba8(214, 49, 122, 0.20),
    accent_soft_pressed: SemanticColor::rgba8(214, 49, 122, 0.28),
    accent_on_soft: SemanticColor::rgb8(152, 24, 84),
    accent_text: SemanticColor::rgb8(255, 255, 255),
    focus_surface: SemanticColor::rgba8(184, 34, 102, 0.94),
    focus_border: SemanticColor::rgb8(184, 34, 102),
    focus_text: SemanticColor::rgb8(255, 255, 255),
    highlight: SemanticColor::rgb8(214, 49, 122),
    highlight_hover: SemanticColor::rgb8(184, 34, 102),
    highlight_pressed: SemanticColor::rgb8(152, 24, 84),
    highlight_text: SemanticColor::rgb8(255, 255, 255),
    success: SemanticColor::rgb8(14, 159, 110),
    warning: SemanticColor::rgb8(217, 130, 11),
    danger: SemanticColor::rgb8(204, 42, 73),
};

const PINK_DARK: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(26, 18, 24),
    surface: SemanticColor::rgb8(39, 28, 36),
    subtle: SemanticColor::rgb8(32, 23, 30),
    raised: SemanticColor::rgb8(39, 28, 36),
    header: SemanticColor::rgb8(32, 23, 30),
    hover: SemanticColor::rgb8(52, 38, 48),
    active: SemanticColor::rgb8(66, 48, 61),
    selected: SemanticColor::rgb8(72, 34, 56),
    selected_hover: SemanticColor::rgb8(88, 43, 69),
    selected_pressed: SemanticColor::rgb8(59, 27, 46),
    border: SemanticColor::rgb8(96, 68, 86),
    border_soft: SemanticColor::rgb8(66, 48, 60),
    border_strong: SemanticColor::rgb8(136, 98, 122),
    text: SemanticColor::rgb8(249, 237, 244),
    muted: SemanticColor::rgb8(198, 164, 183),
    faint: SemanticColor::rgb8(154, 120, 140),
    accent: SemanticColor::rgb8(255, 134, 191),
    accent_strong: SemanticColor::rgb8(255, 163, 207),
    accent_soft: SemanticColor::rgba8(255, 134, 191, 0.14),
    accent_soft_hover: SemanticColor::rgba8(255, 134, 191, 0.22),
    accent_soft_pressed: SemanticColor::rgba8(255, 134, 191, 0.30),
    accent_on_soft: SemanticColor::rgb8(255, 180, 216),
    accent_text: SemanticColor::rgb8(43, 12, 28),
    focus_surface: SemanticColor::rgba8(255, 134, 191, 0.85),
    focus_border: SemanticColor::rgb8(255, 134, 191),
    focus_text: SemanticColor::rgb8(43, 12, 28),
    highlight: SemanticColor::rgb8(255, 134, 191),
    highlight_hover: SemanticColor::rgb8(255, 163, 207),
    highlight_pressed: SemanticColor::rgb8(236, 102, 166),
    highlight_text: SemanticColor::rgb8(43, 12, 28),
    success: SemanticColor::rgb8(52, 211, 153),
    warning: SemanticColor::rgb8(251, 191, 36),
    danger: SemanticColor::rgb8(255, 107, 138),
};

/// The palette controls and rich operator text share.
pub fn palette(chrome: impl Into<Chrome>) -> SemanticPalette {
    let chrome = chrome.into();
    if chrome.high_contrast {
        return high_contrast(chrome.dark);
    }
    match (chrome.accent, chrome.dark) {
        (ChromeAccent::Blue, false) => BLUE_LIGHT,
        (ChromeAccent::Blue, true) => BLUE_DARK,
        (ChromeAccent::Pink, false) => PINK_LIGHT,
        (ChromeAccent::Pink, true) => PINK_DARK,
    }
}

/// NanaUI's high-contrast palettes, every role opaque: white on black with
/// a yellow accent, or black on white with a deep blue one. The light faint
/// grey is a step darker than NanaUI's so it clears 7:1 on every surface.
fn high_contrast(dark: bool) -> SemanticPalette {
    if dark {
        SemanticPalette::high_contrast()
    } else {
        SemanticPalette {
            faint: SemanticColor::rgb8(72, 72, 72),
            ..SemanticPalette::high_contrast_light()
        }
    }
}

/// The fill behind selected text in a plain text field (the markup source).
/// NanaUI's default, `accent_soft`, is the accent at 10% (light) or 14%
/// (dark): on a field's background that is all but invisible. This is the
/// same accent, strong enough to stand off the field in either appearance
/// (1.5:1) while the text over it stays readable (4.5:1). Dark stops short of
/// light's alpha: past 0.40 the lighter fill starts to wash out the text.
///
/// In high contrast it is the palette's solid selected fill instead.
pub fn selection(chrome: impl Into<Chrome>) -> [f32; 4] {
    let chrome = chrome.into();
    let p = palette(chrome);
    if chrome.high_contrast {
        return p.selected.as_rgba_array();
    }
    SemanticColor {
        a: if chrome.dark { 0.40 } else { 0.45 },
        ..p.accent
    }
    .as_rgba_array()
}

/// Radius steps 4 / 8 / 12 / 16 / 20 (and 24), capsule horizontal padding,
/// and slender scrollbar metrics. High contrast draws a heavier focus ring
/// that stands further off the control.
/// Default medium corner radius shared by outer popovers and inner clip math.
pub const RADIUS_MD: f32 = 12.0;

fn metrics(chrome: Chrome) -> ThemeMetrics {
    let base = nana_ui_core::UI_METRICS;
    ThemeMetrics {
        radius_xs: 4.0,
        radius_sm: 8.0,
        radius_md: RADIUS_MD,
        radius_lg: 16.0,
        radius_xl: 20.0,
        radius_xxl: 24.0,
        compact_control_padding_x: 10.0,
        control_padding_x: 14.0,
        large_control_padding_x: 18.0,
        field_padding_x: 11.0,
        scrollbar: nana_ui_core::ScrollbarMetrics {
            thickness: 10.0,
            track_inset: 2.0,
            thumb_thickness: 5.0,
            thumb_active_thickness: 7.0,
            ..base.scrollbar
        },
        focus_ring: if chrome.high_contrast {
            nana_ui_core::FocusRingMetrics {
                width: 3.0,
                offset: 2.0,
            }
        } else {
            base.focus_ring
        },
        ..base
    }
}

/// The lifted-surface shadow menus, popovers, dropdowns, overlays and toasts
/// use. Cards in a page are flat, while anchored popovers (`Menu`/`Dropdown`)
/// and standalone floating windows/dialogs (`Overlay`) lift cleanly in linear
/// light compositing.
fn effects(chrome: Chrome) -> EffectTokens {
    let (base, surface, menu, dropdown, overlay) = if chrome.dark {
        (
            EffectTokens::DARK,
            ShadowToken {
                color: SemanticColor::rgba8(0, 0, 0, 0.48),
                offset_x: 0.0,
                offset_y: 8.0,
                blur_radius: 26.0,
                spread_radius: -8.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor::rgba8(0, 0, 0, 0.72),
                offset_x: 0.0,
                offset_y: 10.0,
                blur_radius: 28.0,
                spread_radius: 0.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor::rgba8(0, 0, 0, 0.68),
                offset_x: 0.0,
                offset_y: 8.0,
                blur_radius: 22.0,
                spread_radius: 0.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor::rgba8(0, 0, 0, 0.80),
                offset_x: 0.0,
                offset_y: 14.0,
                blur_radius: 34.0,
                spread_radius: 0.0,
                inset: false,
            },
        )
    } else {
        let ink = palette(chrome).text;
        (
            EffectTokens::LIGHT,
            ShadowToken {
                color: SemanticColor { a: 0.12, ..ink },
                offset_x: 0.0,
                offset_y: 6.0,
                blur_radius: 20.0,
                spread_radius: -4.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor { a: 0.44, ..ink },
                offset_x: 0.0,
                offset_y: 10.0,
                blur_radius: 28.0,
                spread_radius: 0.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor { a: 0.40, ..ink },
                offset_x: 0.0,
                offset_y: 8.0,
                blur_radius: 22.0,
                spread_radius: 0.0,
                inset: false,
            },
            ShadowToken {
                color: SemanticColor { a: 0.50, ..ink },
                offset_x: 0.0,
                offset_y: 12.0,
                blur_radius: 32.0,
                spread_radius: 0.0,
                inset: false,
            },
        )
    };
    EffectTokens {
        surface,
        overlay,
        menu,
        dropdown,
        ..base
    }
}

const fn button_variant(
    foreground: SemanticColorRole,
    background: Option<SemanticColorRole>,
    border: Option<SemanticColorRole>,
    hovered_background: SemanticColorRole,
    pressed_background: SemanticColorRole,
) -> ButtonVariantDraft {
    ButtonVariantDraft {
        foreground: Some(foreground),
        background: Some(background),
        border: Some(border),
        hovered_background: Some(hovered_background),
        pressed_background: Some(pressed_background),
    }
}

/// Two-step button ladder: `Primary` is solid `Accent` (`AccentText`),
/// `Subtle` is `Selected` (`AccentOnSoft`), and `Selected` steps up to
/// `AccentStrong` (`AccentText`). High contrast keeps `Subtle` on `Text` over
/// `Selected` with a `Border` outline so every state clears 7:1.
fn apply_buttons(chrome: Chrome, def: &mut ThemeDefinition) {
    let subtle = if chrome.high_contrast {
        button_variant(
            SemanticColorRole::Text,
            Some(SemanticColorRole::Selected),
            Some(SemanticColorRole::Border),
            SemanticColorRole::SelectedHover,
            SemanticColorRole::SelectedPressed,
        )
    } else {
        button_variant(
            SemanticColorRole::AccentOnSoft,
            Some(SemanticColorRole::Selected),
            None,
            SemanticColorRole::SelectedHover,
            SemanticColorRole::SelectedPressed,
        )
    };
    def.components.button = def
        .components
        .button
        .with(
            ButtonKind::Primary,
            button_variant(
                SemanticColorRole::AccentText,
                Some(SemanticColorRole::Accent),
                None,
                SemanticColorRole::AccentStrong,
                SemanticColorRole::AccentOnSoft,
            ),
        )
        .with(ButtonKind::Subtle, subtle)
        .with(
            ButtonKind::Selected,
            button_variant(
                SemanticColorRole::AccentText,
                Some(SemanticColorRole::AccentStrong),
                None,
                SemanticColorRole::Accent,
                SemanticColorRole::AccentOnSoft,
            ),
        );
}

fn apply_scrollbar(chrome: Chrome, def: &mut ThemeDefinition) {
    if chrome.high_contrast {
        return;
    }
    let base = def
        .components
        .scrollbar
        .complete()
        .unwrap_or(ScrollbarRecipe::DEFAULT);
    let (thumb, thumb_hot, thumb_active) = if chrome.dark {
        (
            SemanticColorMix::alpha(SemanticColorRole::Muted, 0.55),
            SemanticColorMix::alpha(SemanticColorRole::Accent, 0.78),
            SemanticColorMix::role(SemanticColorRole::Accent),
        )
    } else {
        (
            SemanticColorMix::alpha(SemanticColorRole::Muted, 0.40),
            SemanticColorMix::alpha(SemanticColorRole::Accent, 0.72),
            SemanticColorMix::role(SemanticColorRole::AccentStrong),
        )
    };
    def.components.scrollbar = ScrollbarRecipe {
        thumb,
        thumb_hot,
        thumb_active,
        track: None,
        track_hot: Some(SemanticColorMix::role(SemanticColorRole::Subtle)),
        track_resident: Some(SemanticColorMix::role(SemanticColorRole::Subtle)),
        track_border: None,
        thumb_border: None,
        thumb_border_hot: None,
        ..base
    }
    .into();
}

/// Compile the application theme for one rendition (a `bool` is the plain
/// light or dark one).
pub fn compile(chrome: impl Into<Chrome>) -> Arc<CompiledTheme> {
    let chrome = chrome.into();
    let dark = chrome.dark;
    let base = if dark {
        ThemeDefinition::NANA_DARK
    } else {
        ThemeDefinition::NANA_LIGHT
    };
    // Toasts arrive and leave on the app's motion tokens. Notices carry
    // actionable OS errors (often a path plus the system message), so let
    // their copy wrap instead of silently reducing it to one line.
    let toast = ToastRecipe {
        radius: RadiusTier::Xl,
        control_radius: RadiusTier::Full,
        background: SemanticColorRole::Surface,
        border: Some(SemanticColorRole::BorderSoft),
        elevation: Some(ElevationRole::Surface),
        action_kind: ButtonKind::Subtle,
        indicator: ToastIndicator::Glyph {
            size: 18.0,
            glyphs: ToastGlyphs {
                info: ti::INFO_CIRCLE,
                success: ti::CIRCLE_CHECK,
                warning: ti::ALERT_TRIANGLE,
                danger: ti::ALERT_CIRCLE,
            },
        },
        motion: crate::ui::motion::toast(),
        title_max_lines: 0,
        description_max_lines: 0,
        ..base
            .components
            .toast
            .complete()
            .unwrap_or(ToastRecipe::DEFAULT)
    };
    let mut def = base
        .with_palette(palette(chrome))
        .with_metrics(metrics(chrome))
        .with_effects(effects(chrome))
        .with_shape(CAPSULE_SHAPE)
        .with_toast(toast)
        .with_id(ThemeId::new(
            match (dark, chrome.accent, chrome.high_contrast) {
                (false, ChromeAccent::Blue, false) => "nanatype.ui.blue.light",
                (true, ChromeAccent::Blue, false) => "nanatype.ui.blue.dark",
                (false, ChromeAccent::Pink, false) => "nanatype.ui.pink.light",
                (true, ChromeAccent::Pink, false) => "nanatype.ui.pink.dark",
                (false, ChromeAccent::Blue, true) => "nanatype.ui.blue.light.high-contrast",
                (true, ChromeAccent::Blue, true) => "nanatype.ui.blue.dark.high-contrast",
                (false, ChromeAccent::Pink, true) => "nanatype.ui.pink.light.high-contrast",
                (true, ChromeAccent::Pink, true) => "nanatype.ui.pink.dark.high-contrast",
            },
        ))
        .with_display_name("NanaType");
    def.motion.hover_color_ms = crate::ui::motion::HOVER_MS as u16;
    def.motion.menu_opacity_ms = crate::ui::motion::STATE_MS as u16;
    def.motion.menu_pop_ms = crate::ui::motion::STATE_MS as u16;
    apply_buttons(chrome, &mut def);
    apply_scrollbar(chrome, &mut def);
    // Keep the focused field on a firmer neutral edge and focus fill, matching
    // NanaUI's neutral input recipe.
    // Inputs and select triggers share one field chrome.
    let focus_border = nana_ui_core::FieldChromeDraft {
        focus_border: Some(SemanticColorRole::BorderStrong),
        ..Default::default()
    };
    def.components.input = nana_ui_core::InputRecipeDraft {
        field: focus_border,
        ..Default::default()
    }
    .over(&def.components.input);
    def.components.select = nana_ui_core::SelectRecipeDraft {
        field: focus_border,
        ..Default::default()
    }
    .over(&def.components.select);
    def.components.menu = nana_ui_core::MenuRecipeDraft {
        surface_border: Some(SemanticColorRole::Border),
        ..Default::default()
    }
    .over(&def.components.menu);
    if chrome.high_contrast {
        // Outlines and rules twice as heavy, and a title bar that matches
        // the opaque background rather than a tinted strip.
        def.tokens.border.hairline = 2.0;
        def.tokens.titlebar = Some(def.tokens.palette.background);
    }
    def = def.bump();
    Arc::new(def.compile().expect("built-in application theme is valid"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_theme::{contrast, dark_mode, rgba8};
    use nana_ui_core::ThemeAppearance;
    use nanatype_settings::ChromeMode;

    fn all_normal_chromes() -> [Chrome; 4] {
        [
            Chrome {
                dark: false,
                accent: ChromeAccent::Blue,
                high_contrast: false,
            },
            Chrome {
                dark: true,
                accent: ChromeAccent::Blue,
                high_contrast: false,
            },
            Chrome {
                dark: false,
                accent: ChromeAccent::Pink,
                high_contrast: false,
            },
            Chrome {
                dark: true,
                accent: ChromeAccent::Pink,
                high_contrast: false,
            },
        ]
    }

    fn composite_over(fg: SemanticColor, bg: SemanticColor) -> SemanticColor {
        SemanticColor {
            r: fg.r * fg.a + bg.r * (1.0 - fg.a),
            g: fg.g * fg.a + bg.g * (1.0 - fg.a),
            b: fg.b * fg.a + bg.b * (1.0 - fg.a),
            a: 1.0,
        }
    }

    #[test]
    fn appearance_is_independent_of_skins() {
        for system_dark in [false, true] {
            assert_eq!(dark_mode(ChromeMode::System, system_dark), system_dark);
            assert!(!dark_mode(ChromeMode::Light, system_dark));
            assert!(dark_mode(ChromeMode::Dark, system_dark));
        }
        for chrome in all_normal_chromes() {
            let p = palette(chrome);
            assert!(contrast(rgba8(p.text), rgba8(p.surface)) >= 4.5);
            assert!(contrast(rgba8(p.text), rgba8(p.background)) >= 4.5);
            let compiled = compile(chrome);
            assert_eq!(
                compiled.appearance(),
                if chrome.dark {
                    ThemeAppearance::Dark
                } else {
                    ThemeAppearance::Light
                }
            );
        }
    }

    #[test]
    fn the_compiled_theme_carries_the_app_palette_and_steps() {
        for chrome in all_normal_chromes() {
            let compiled = compile(chrome);
            assert_eq!(compiled.palette(), palette(chrome));
            assert_eq!(compiled.metrics().radius_sm, 8.0);
            assert_eq!(compiled.metrics().radius_md, 12.0);
            assert_eq!(compiled.metrics().radius_lg, 16.0);
            assert_eq!(compiled.metrics().radius_xl, 20.0);
            assert_eq!(compiled.metrics().compact_control_padding_x, 10.0);
            assert_eq!(compiled.metrics().control_padding_x, 14.0);
            assert_eq!(compiled.metrics().large_control_padding_x, 18.0);
            assert_eq!(compiled.metrics().field_padding_x, 11.0);
            assert_eq!(compiled.metrics().scrollbar.thickness, 10.0);
            assert_eq!(compiled.metrics().scrollbar.track_inset, 2.0);
            assert_eq!(compiled.metrics().scrollbar.thumb_thickness, 5.0);
            assert_eq!(compiled.metrics().scrollbar.thumb_active_thickness, 7.0);
            assert_eq!(*compiled.recipes().shape(), CAPSULE_SHAPE);
        }
    }

    #[test]
    fn capsule_shape_and_recipes_follow_design_system() {
        assert_eq!(CAPSULE_SHAPE.button, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.icon_button, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.tag, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.segmented, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.list_item, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.tab, RadiusTier::Full);
        assert_eq!(CAPSULE_SHAPE.field, RadiusTier::Md);
        assert_eq!(CAPSULE_SHAPE.select, RadiusTier::Md);
        assert_eq!(CAPSULE_SHAPE.menu_row, RadiusTier::Md);
        assert_eq!(CAPSULE_SHAPE.radio_row, RadiusTier::Md);
        assert_eq!(CAPSULE_SHAPE.tree_row, RadiusTier::Md);

        for chrome in all_normal_chromes() {
            let compiled = compile(chrome);
            let btn = compiled.recipes().button();
            let primary = btn.variant(ButtonKind::Primary);
            assert_eq!(primary.foreground, SemanticColorRole::AccentText);
            assert_eq!(primary.background, Some(SemanticColorRole::Accent));
            assert_eq!(primary.border, None);
            assert_eq!(primary.hovered_background, SemanticColorRole::AccentStrong);
            assert_eq!(primary.pressed_background, SemanticColorRole::AccentOnSoft);

            let subtle = btn.variant(ButtonKind::Subtle);
            assert_eq!(subtle.foreground, SemanticColorRole::AccentOnSoft);
            assert_eq!(subtle.background, Some(SemanticColorRole::Selected));
            assert_eq!(subtle.border, None);
            assert_eq!(subtle.hovered_background, SemanticColorRole::SelectedHover);
            assert_eq!(
                subtle.pressed_background,
                SemanticColorRole::SelectedPressed
            );

            let selected = btn.variant(ButtonKind::Selected);
            assert_eq!(selected.foreground, SemanticColorRole::AccentText);
            assert_eq!(selected.background, Some(SemanticColorRole::AccentStrong));
            assert_eq!(selected.border, None);
            assert_eq!(selected.hovered_background, SemanticColorRole::Accent);
            assert_eq!(selected.pressed_background, SemanticColorRole::AccentOnSoft);

            let menu = compiled.recipes().menu();
            assert_eq!(menu.surface_border, SemanticColorRole::Border);

            let input = compiled.recipes().input();
            assert_eq!(input.field.focus_border, SemanticColorRole::BorderStrong);

            let select = compiled.recipes().select();
            assert_eq!(select.field.focus_border, SemanticColorRole::BorderStrong);
            assert_eq!(select.select_focus_border, SemanticColorRole::BorderStrong);

            let toast = compiled.recipes().toast();
            assert_eq!(toast.radius, RadiusTier::Xl);
            assert_eq!(toast.control_radius, RadiusTier::Full);
            assert_eq!(toast.background, SemanticColorRole::Surface);
            assert_eq!(toast.border, Some(SemanticColorRole::BorderSoft));
            assert_eq!(toast.elevation, Some(ElevationRole::Surface));
            assert_eq!(toast.action_kind, ButtonKind::Subtle);
            assert_eq!(toast.title_max_lines, 0);
            assert_eq!(toast.description_max_lines, 0);
            assert_eq!(
                toast.indicator,
                ToastIndicator::Glyph {
                    size: 18.0,
                    glyphs: ToastGlyphs {
                        info: ti::INFO_CIRCLE,
                        success: ti::CIRCLE_CHECK,
                        warning: ti::ALERT_TRIANGLE,
                        danger: ti::ALERT_CIRCLE,
                    },
                }
            );
        }

        let hc = compile(Chrome {
            dark: false,
            accent: ChromeAccent::Pink,
            high_contrast: true,
        });
        let hc_subtle = hc.recipes().button().variant(ButtonKind::Subtle);
        assert_eq!(hc_subtle.foreground, SemanticColorRole::Text);
        assert_eq!(hc_subtle.background, Some(SemanticColorRole::Selected));
        assert_eq!(hc_subtle.border, Some(SemanticColorRole::Border));
    }

    #[test]
    fn all_four_palettes_meet_wcag_aa_contrast() {
        for chrome in all_normal_chromes() {
            let p = palette(chrome);
            let ratio = |fg: SemanticColor, bg: SemanticColor| contrast(rgba8(fg), rgba8(bg));

            for (bg_name, bg) in [
                ("background", p.background),
                ("surface", p.surface),
                ("subtle", p.subtle),
                ("raised", p.raised),
                ("header", p.header),
            ] {
                for (fg_name, fg) in [("text", p.text), ("muted", p.muted)] {
                    let r = ratio(fg, bg);
                    assert!(r >= 4.5, "{chrome:?}: {fg_name} on {bg_name} is {r:.2}:1");
                }
                let focus_bg = composite_over(p.focus_surface, bg);
                let focus_r = ratio(p.focus_text, focus_bg);
                assert!(
                    focus_r >= 4.5,
                    "{chrome:?}: focus_text on focus_surface over {bg_name} is {focus_r:.2}:1"
                );
                let soft_bg = composite_over(p.accent_soft, bg);
                let soft_r = ratio(p.accent_on_soft, soft_bg);
                assert!(
                    soft_r >= 4.5,
                    "{chrome:?}: accent_on_soft on accent_soft over {bg_name} is {soft_r:.2}:1"
                );
            }

            for (name, fg, bg) in [
                ("text on hover", p.text, p.hover),
                ("text on active", p.text, p.active),
                ("text on selected", p.text, p.selected),
                ("text on selected_hover", p.text, p.selected_hover),
                ("text on selected_pressed", p.text, p.selected_pressed),
                ("accent_on_soft on selected", p.accent_on_soft, p.selected),
                (
                    "accent_on_soft on selected_hover",
                    p.accent_on_soft,
                    p.selected_hover,
                ),
                (
                    "accent_on_soft on selected_pressed",
                    p.accent_on_soft,
                    p.selected_pressed,
                ),
                ("accent_text on accent", p.accent_text, p.accent),
                (
                    "accent_text on accent_strong",
                    p.accent_text,
                    p.accent_strong,
                ),
                (
                    "accent_text on accent_on_soft",
                    p.accent_text,
                    p.accent_on_soft,
                ),
                ("highlight_text on highlight", p.highlight_text, p.highlight),
                (
                    "highlight_text on highlight_hover",
                    p.highlight_text,
                    p.highlight_hover,
                ),
                (
                    "highlight_text on highlight_pressed",
                    p.highlight_text,
                    p.highlight_pressed,
                ),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{chrome:?}: {name} is {r:.2}:1");
            }
        }
    }

    #[test]
    fn a_text_selection_stands_off_the_field_and_keeps_its_text_readable() {
        let over = |fill: [f32; 4], bg: SemanticColor| {
            composite_over(SemanticColor::rgba(fill[0], fill[1], fill[2], fill[3]), bg)
        };
        for chrome in all_normal_chromes() {
            let p = palette(chrome);
            // A field rests on `background` and deepens toward `surface`.
            for bg in [p.background, p.surface, p.subtle] {
                let selected = over(selection(chrome), bg);
                let stand_off = contrast(rgba8(selected), rgba8(bg));
                assert!(stand_off >= 1.5, "{chrome:?}: selection {stand_off:.2}:1");
                let text = contrast(rgba8(p.text), rgba8(selected));
                assert!(text >= 4.5, "{chrome:?}: selected text {text:.2}:1");
                // NanaUI's default fill, for the record of what this fixes.
                let soft = over(p.accent_soft.as_rgba_array(), bg);
                assert!(contrast(rgba8(soft), rgba8(bg)) < stand_off);
            }
        }
    }

    #[test]
    fn the_quiet_text_roles_stay_readable() {
        for chrome in all_normal_chromes() {
            let p = palette(chrome);
            for bg in [p.surface, p.background, p.subtle] {
                let r = contrast(rgba8(p.muted), rgba8(bg));
                assert!(r >= 4.5, "muted on {chrome:?} is {r:.2}:1");
            }
        }
    }

    #[test]
    fn high_contrast_reaches_seven_to_one_and_paints_nothing_translucent() {
        for dark in [false, true] {
            let chrome = Chrome {
                dark,
                accent: ChromeAccent::Blue,
                high_contrast: true,
            };
            let p = palette(chrome);
            let ratio = |a: SemanticColor, b: SemanticColor| contrast(rgba8(a), rgba8(b));
            let roles = [
                p.background,
                p.surface,
                p.subtle,
                p.raised,
                p.header,
                p.hover,
                p.active,
                p.selected,
                p.selected_hover,
                p.selected_pressed,
                p.border,
                p.border_soft,
                p.border_strong,
                p.text,
                p.muted,
                p.faint,
                p.accent,
                p.accent_strong,
                p.accent_soft,
                p.accent_soft_hover,
                p.accent_soft_pressed,
                p.accent_on_soft,
                p.accent_text,
                p.focus_surface,
                p.focus_border,
                p.focus_text,
                p.highlight,
                p.highlight_text,
                p.success,
                p.warning,
                p.danger,
            ];
            assert!(
                roles.iter().all(|c| c.a == 1.0),
                "{dark}: a role is translucent"
            );
            let surfaces = [p.background, p.surface, p.subtle, p.raised, p.header];
            for bg in surfaces {
                for (name, fg) in [("text", p.text), ("muted", p.muted), ("faint", p.faint)] {
                    let r = ratio(fg, bg);
                    assert!(r >= 7.0, "{dark}: {name} is {r:.2}:1");
                }
                // Outlines, rules, the focus indicator and control marks.
                for (name, c) in [
                    ("border", p.border),
                    ("border_soft", p.border_soft),
                    ("border_strong", p.border_strong),
                    ("focus_border", p.focus_border),
                    ("focus_surface", p.focus_surface),
                    ("accent", p.accent),
                ] {
                    let r = ratio(c, bg);
                    assert!(r >= 3.0, "{dark}: {name} is {r:.2}:1");
                }
            }
            for (name, fg, bg) in [
                ("text on hover", p.text, p.hover),
                ("text on pressed", p.text, p.active),
                ("text on selected", p.text, p.selected),
                ("text on selected hover", p.text, p.selected_hover),
                ("accent text", p.accent_text, p.accent),
                ("accent text, strong", p.accent_text, p.accent_strong),
                ("soft accent text", p.accent_on_soft, p.accent_soft),
                ("focus text", p.focus_text, p.focus_surface),
                ("highlight text", p.highlight_text, p.highlight),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 7.0, "{dark}: {name} is {r:.2}:1");
            }
            // Selected text sits on the solid selected fill.
            let sel = selection(chrome);
            assert_eq!(sel[3], 1.0);
            let sel = SemanticColor::rgba(sel[0], sel[1], sel[2], 1.0);
            assert!(ratio(p.text, sel) >= 7.0);
            let compiled = compile(chrome);
            assert_eq!(compiled.palette(), p);
            assert_ne!(compiled.palette(), compile(dark).palette());
        }
    }

    #[test]
    fn high_contrast_draws_a_heavier_focus_ring_and_output_stays_plain() {
        let base = compile(false);
        let hc = compile(Chrome {
            dark: false,
            accent: ChromeAccent::Blue,
            high_contrast: true,
        });
        let (b, h) = (base.metrics().focus_ring, hc.metrics().focus_ring);
        assert_eq!(b, nana_ui_core::FOCUS_RING_METRICS);
        assert!(h.width > b.width && h.offset > b.offset);
        assert_eq!(hc.metrics().control_height, base.metrics().control_height);
        // Output windows never take it.
        assert_eq!(Chrome::from(true), Chrome::output(true));
        assert_eq!(*compile(Chrome::output(false)), *base);
    }
}
