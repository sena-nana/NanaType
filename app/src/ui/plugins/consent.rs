//! Script plugin consent review dialog, source inspection, and risk disclosures.
use super::provenance::{Provenance, fingerprint, integrity_label, provenance_label};
use super::{caption, provided, readable};
use crate::msg::{Msg, PackageMsg};
use crate::ui::kit::{self, Tone, gap, icon};
use crate::ui::{ChromeStage, Ui};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, Checkbox, Dialog, DialogCloseRequested, IconButton, IconGlyph, ScrollAxes,
    ScrollView, Stack, ToggleChanged,
};
use nana_ui_core::{ControlSize, DialogSize, LengthSpec, SemanticColorRole};
use std::sync::Arc;

/// The script source shown for review before it is trusted.
const SOURCE_PREVIEW_H: f32 = 160.0;

/// Modal [`Dialog`] presenting plugin activation consent inside `settings_window`'s `OverlayHost`.
pub fn activation_dialog(ui: Ui) -> AnyView {
    let chrome = ui.chrome_stage();
    let reviewing = move || {
        ui.plugins.activation.with(Option::is_some)
            || ui.plugins.activation_busy.get()
            || ui.plugins.activation_error.with(Option::is_some)
    };
    let body = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
    }))
    .children(activation(ui));

    let close = widget(
        IconButton::new(ti::X, chrome.now_t("packages-consent-cancel"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .with_tooltip(chrome.now_t("packages-consent-cancel")),
    )
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation));
    });

    widget(
        Dialog::new(chrome.now_t("packages-consent-title")).size(DialogSize::capped(560.0, 88.0)),
    )
    .key("plugin-activation-dialog")
    .title_icon(widget(
        IconGlyph::new(ti::SHIELD_CHECK)
            .size(icon::MD)
            .role(SemanticColorRole::Warning)
            .decorative(),
    ))
    .close_action(close)
    .body(body)
    .bind(move |d: &mut Dialog| {
        let title: Arc<str> = chrome.now_t("packages-consent-title").into();
        if d.title != title {
            d.title = title;
        }
    })
    .open(reviewing)
    .on_cx(|_, _: &DialogCloseRequested, cx| {
        cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation));
    })
    .into_any()
}

/// Every declared read with its owner, format, size, source, license and signature coverage.
fn reads(chrome: ChromeStage, data: &nanatype_theme::DataAccess) -> String {
    let rows: Vec<_> = data
        .disclosures()
        .map(|d| {
            format!(
                "• {} · {} · {} v{} · {} B\n  {}: {}\n  {}: {}\n  {}",
                d.id,
                d.owner,
                d.format.name(),
                d.format_version,
                d.bytes,
                chrome.now_t("package-data-source"),
                d.source,
                chrome.now_t("package-data-license"),
                d.license,
                chrome.now_t(if d.protected {
                    "package-data-protected"
                } else {
                    "package-data-unprotected"
                }),
            )
        })
        .collect();
    if rows.is_empty() {
        chrome.now_t("packages-consent-reads-none")
    } else {
        format!(
            "{}\n{}",
            chrome.now_t("packages-consent-reads"),
            rows.join("\n")
        )
    }
}

/// Disclose statically extracted reactive state bindings and declared commands
/// so the consent prompt surfaces every UI and data extension the script exports.
fn script_exports(
    chrome: ChromeStage,
    review: &crate::plugins::ActivationReview,
) -> Option<String> {
    let mut parts = Vec::new();
    if !review.commands.is_empty() {
        parts.push(format!(
            "{}: {}",
            chrome.now_t("packages-consent-commands"),
            review.commands.join(", ")
        ));
    }
    if !review.state_keys.is_empty() {
        parts.push(format!(
            "{}: {}",
            chrome.now_t("packages-consent-bindings"),
            review.state_keys.join(", ")
        ));
    }
    (!parts.is_empty()).then(|| parts.join("\n"))
}

pub fn activation(ui: Ui) -> AnyView {
    let chrome = ui.chrome_stage();
    let show_source = signal(false);
    dynamic(
        move || ui.plugins.activation.get(),
        move |review| {
            let Some(review) = review else {
                return dynamic(
                    move || {
                        (
                            ui.plugins.activation_busy.get(),
                            ui.plugins.activation_error.get(),
                        )
                    },
                    move |(busy, error)| {
                        if *busy || error.is_some() {
                            widget(kit::panel())
                                .key("plugin-activation-status")
                                .children((
                                    widget(readable(error.clone().unwrap_or_else(|| {
                                        chrome.now_t("packages-consent-reviewing")
                                    })))
                                    .key("plugin-activation-message"),
                                    activation_cancel(chrome),
                                ))
                                .into_any()
                        } else {
                            widget(Stack::column(0.)).into_any()
                        }
                    },
                )
                .into_any();
            };

            show_source.set(false);
            let is_truncated = review.source.chars().count() > 16000;
            let preview_source = if is_truncated {
                review.source.chars().take(16000).collect::<String>()
            } else {
                review.source.clone()
            };
            let full_source = review.source.clone();

            widget(kit::panel())
                .key("plugin-activation-review")
                .children((
                    widget(readable(format!(
                        "{} · {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
                        review.id,
                        review.manifest.meta.version,
                        chrome.now_t("package-author"),
                        provided(chrome, &review.manifest.meta.author),
                        chrome.now_t("package-created-at"),
                        provided(chrome, &review.manifest.created_at),
                        chrome.now_t("package-licensed-to"),
                        provided(chrome, &review.manifest.licensed_to),
                        chrome.now_t("package-license"),
                        provided(chrome, &review.manifest.meta.license)
                    ))),
                    // Where it comes from, its seal, and the third-party warning.
                    (
                        {
                            let integrity = Ok(review.integrity.clone());
                            widget(readable(provenance_label(
                                *ui,
                                Provenance::of(&review.origin, &integrity),
                                &integrity,
                            )))
                        },
                        review.integrity.is_some().then(|| {
                            widget(readable(integrity_label(
                                *ui,
                                &Ok(review.integrity.clone()),
                            )))
                        }),
                        matches!(
                            review.origin,
                            nanatype_theme::SkinOrigin::Directory(_)
                                | nanatype_theme::SkinOrigin::Archive(_)
                        )
                        .then(|| {
                            kit::callout(Tone::Warning, chrome.now_t("package-third-party-warning"))
                        }),
                    ),
                    kit::callout(Tone::Warning, chrome.now_t("packages-consent-risk")),
                    widget(readable(chrome.now_t("packages-consent-data"))),
                    widget(readable(reads(chrome, &review.data))).key("plugin-consent-reads"),
                    script_exports(chrome, review)
                        .map(|text| widget(readable(text)).key("plugin-consent-exports")),
                    widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children((
                        widget(readable(format!(
                            "{}: {}",
                            chrome.now_t("packages-location"),
                            review.location
                        ))),
                        widget(readable(format!(
                            "{}: {}",
                            chrome.now_t("packages-script-entry"),
                            review.script_files.join(", ")
                        ))),
                        widget(readable(chrome.now_t(
                            if review.integrity.as_ref().is_some_and(|seal| {
                                !review.script_files.is_empty()
                                    && review
                                        .script_files
                                        .iter()
                                        .all(|entry| seal.protected.contains(entry))
                            }) {
                                "packages-entry-protected"
                            } else {
                                "packages-entry-unprotected"
                            },
                        ))),
                        widget(readable(format!(
                            "{}: {}",
                            chrome.now_t("packages-content-digest"),
                            fingerprint(&review.digest)
                        ))),
                    )),
                    widget(
                        Button::new(chrome.now_t("packages-review-source"))
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .visible(move || is_truncated && !show_source.get())
                    .on(move |_: &Activate| show_source.set(true)),
                    dynamic(
                        move || show_source.get(),
                        move |show| {
                            let text = if *show {
                                full_source.clone()
                            } else {
                                preview_source.clone()
                            };
                            widget({
                                let mut area = kit::text_area(text)
                                    .read_only(true)
                                    .height(SOURCE_PREVIEW_H);
                                crate::ui::mono(Arc::make_mut(&mut area.style.layout));
                                area
                            })
                            .key("plugin-source-code")
                        },
                    ),
                    widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children((
                        widget(caption(chrome.now_t("packages-source-preview-limit")))
                            .visible(move || is_truncated && !show_source.get()),
                        widget(readable(chrome.now_t("packages-consent-confirming")))
                            .visible(move || ui.plugins.activation_busy.get()),
                    )),
                    widget(Checkbox::new(
                        chrome.now_t("packages-source-trusted"),
                        false,
                    ))
                    .key("plugin-source-trusted")
                    .bind(move |s: &mut Checkbox| {
                        s.checked = ui.plugins.source_trusted.get();
                        s.disabled = ui.plugins.activation_busy.get();
                    })
                    .on(move |e: &ToggleChanged| ui.plugins.source_trusted.set(e.checked)),
                    widget(Stack::row(0.0).gap_step(gap::step::CONTROL).wrap(true)).children((
                        widget(
                            Button::new(chrome.now_t("packages-consent-confirm"))
                                .size(ControlSize::Small)
                                .kind(ButtonKind::Primary),
                        )
                        .key("plugin-consent-confirm")
                        .bind(move |button: &mut Button| {
                            button.disabled =
                                !ui.plugins.source_trusted.get() || ui.plugins.activation_busy.get()
                        })
                        .on_cx(|_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Package(PackageMsg::ConfirmActivation))
                        }),
                        activation_cancel(chrome),
                    )),
                ))
                .into_any()
        },
    )
    .into_any()
}

fn activation_cancel(chrome: ChromeStage) -> AnyView {
    widget(
        Button::new(chrome.now_t("packages-consent-cancel"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("plugin-consent-cancel")
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation))
    })
    .into_any()
}
