use super::toolbar::{GLYPH, TARGET, tool_button};
use super::*;
use crate::ui::InputPopupPanel;

/// A colour swatch in the colour and outline panels.
const SWATCH: f32 = 26.0;
/// A picture swatch (a sticker, an image) in its panel.
pub(super) const PICTURE_SWATCH: f32 = 52.0;
/// Horizontal inset subtracted from [`GLYPH`] for the colour indicator bar.
const COLOR_BAR_INSET: f32 = inset::CHIP_Y;

const SWATCHES: [&str; 12] = [
    "#e8505b", "#f08a3c", "#f7c948", "#7bc96f", "#2fb5a6", "#3d9be9", "#5b6be8", "#a066e0",
    "#e86a92", "#ffffff", "#8a8f98", "#1b1f27",
];

/// A small button painted with a colour.
fn swatch_button(label: String, color: [f32; 4]) -> Button {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Px(SWATCH));
        l.height = Some(LengthSpec::Px(SWATCH));
        l.min_width = Some(LengthSpec::Px(SWATCH));
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(color));
        l.border_width = Some(kit::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
    }
    st.set_radius(Some(nana_ui_core::RadiusTier::Xs));
    st.set_border(Some(SemanticColorRole::BorderStrong));
    {
        let l = Arc::make_mut(&mut st.layout);
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
    }
    Button::new("")
        .accessible_name(label)
        .kind(ButtonKind::Ghost)
        .style(st)
}

/// A button showing an image (sticker picker).
pub(super) fn image_button(label: String, url: String) -> Button {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Px(PICTURE_SWATCH));
        l.height = Some(LengthSpec::Px(PICTURE_SWATCH));
        l.paint.background_layers = vec![nana_ui_core::BackgroundImage::url_with_fit(
            url,
            nana_ui_core::BackgroundImageFit::Contain,
        )];
    }
    st.set_radius(Some(nana_ui_core::RadiusTier::Sm));
    Button::new("")
        .accessible_name(label)
        .kind(ButtonKind::Ghost)
        .style(st)
}

/// A small caption over a group in a toolbar panel.
pub(super) fn caption(text: String) -> AnyView {
    Type::Overline.view(text).into_any()
}

/// The colour tool's face: the glyph over a bar in the selection's colour.
pub(super) fn color_face(ui: Ui) -> AnyView {
    const BAR_H: f32 = 3.0;
    let label = ui.now_t("tb-color");
    let btn = tool_button(ti::LETTER_A, label.clone(), label.clone()).icon_size(GLYPH - BAR_H);
    let tooltip = btn.tooltip.clone();
    let base_style = btn.style.clone();
    let selected = nana_ui::runtime::view::computed(move || {
        super::popup::is_panel_active(ui, InputPopupPanel::Color)
    });
    let glyph = widget(btn)
        .key("input-tb-color")
        .bind(move |b: &mut IconButton| {
            let on = selected.get();
            let tip = if on { None } else { tooltip.clone() };
            if b.tooltip != tip {
                b.tooltip = tip;
            }
            super::popup::sync_icon_trigger_active(b, on, &base_style, false);
        })
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::Color.toggle(ui, cx);
        });
    let editor = ui.editor;
    let chrome = ui.chrome;
    let face = widget(Stack::row(0.0).with_layout(|l| {
        l.position = PositionSpec::Relative;
        l.width = Some(LengthSpec::Px(TARGET));
        l.height = Some(LengthSpec::Px(TARGET));
        l.flex_shrink = Some(0.0);
    }))
    .children((
        glyph,
        widget(Stack::row(0.0).radius(nana_ui_core::RadiusTier::Xs)).bind(move |s: &mut Stack| {
            let attrs = editor.sel_attrs.get();
            let colors = crate::ui::kit::theme::palette(chrome.chrome());
            let color = if attrs.mixed.contains(RichAttrMask::COLOR) {
                colors.faint.as_rgba_array()
            } else {
                match attrs.style.paint.color {
                    Some(nana_ui_core::PaintColor::Srgb { rgba }) => rgba,
                    _ => colors.text.as_rgba_array(),
                }
            };
            let l = s.layout_mut();
            // Under the glyph, which the button centres.
            l.position = PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px((TARGET - (GLYPH - COLOR_BAR_INSET)) / 2.0));
            l.offset_top = Some(LengthSpec::Px((TARGET + GLYPH - BAR_H) / 2.0));
            l.pointer_events = Some(PointerEventsSpec::None);
            l.width = Some(LengthSpec::Px(GLYPH - COLOR_BAR_INSET));
            l.height = Some(LengthSpec::Px(BAR_H));
            l.flex_shrink = Some(0.0);
            l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(color));
        }),
    ))
    .into_any();
    super::popup::single_popover(
        ui,
        InputPopupPanel::Color,
        label,
        nana_ui::runtime::PopoverPlacement::Top,
        nana_ui::runtime::PopoverAlignment::Center,
        face,
    )
}

pub(super) fn color_panel(ui: Ui) -> AnyView {
    let rows: Vec<AnyView> = SWATCHES
        .chunks(6)
        .map(|chunk| {
            let buttons: Vec<AnyView> = chunk
                .iter()
                .map(|hex| {
                    let rgba: Rgba8 = hex.parse().expect("swatch");
                    let color = c(rgba);
                    widget(swatch_button(hex.to_string(), color))
                        .on_cx(move |_, _: &Activate, cx| {
                            InputPopupPanel::None.show(cx);
                            cx.dispatch_program_all(act(Tool::Color(rgba)));
                        })
                        .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(buttons)
            .into_any()
        })
        .collect();
    let picked = signal([0.9_f32, 0.3, 0.4, 1.0]);
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        rows,
        widget(
            ColorField::new([0.9, 0.3, 0.4, 1.0]) // design-tokens: data
                .label(ui.now_t("tb-color"))
                .size(ControlSize::Small),
        )
        .on(move |e: &ColorChanged| picked.set(e.value)),
        widget(Stack::row(0.0).gap_step(gap::step::TIGHT).wrap(true)).children((
            widget(
                Button::new(ui.now_t("common-apply"))
                    .size(ControlSize::Small)
                    .kind(ButtonKind::Primary),
            )
            .on_cx(move |_, _: &Activate, cx| {
                let rgba = crate::skin_theme::rgba8_from_f32(picked.get_untracked());
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Color(rgba)));
            }),
            widget(
                Button::new(ui.now_t("tb-color-reset"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("input-color-reset")
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::ResetColor));
            }),
        )),
    ))
    .into_any()
}

fn typography_current(ui: Ui, value: &str) -> String {
    I18N.tr_in(
        ui.chrome.locale.get_untracked(),
        "tb-current-value",
        &[("value", value.into())],
    )
}

fn panel_action(label: String, action: impl Fn() -> Option<Tool> + Send + 'static) -> AnyView {
    widget(
        Button::new(label)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| {
        if let Some(tool) = action() {
            InputPopupPanel::None.show(cx);
            cx.dispatch_program_all(act(tool));
        }
    })
    .into_any()
}

/// A count of the times `panel` has opened, for keying a panel body that
/// reads the selection once per opening. It stays put on close, so the body is
/// not rebuilt while its exit animation plays, nor when other popups change.
fn open_count(ui: Ui, panel: InputPopupPanel) -> impl Fn() -> u32 + Send + Sync + 'static {
    let state = std::sync::Mutex::new((false, 0u32));
    move || {
        let open = super::popup::is_panel_active(ui, panel);
        let mut state = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if open && !state.0 {
            state.1 = state.1.wrapping_add(1);
        }
        state.0 = open;
        state.1
    }
}

pub(super) fn size_panel(ui: Ui) -> AnyView {
    let editor = ui.editor;
    let chrome = ui.chrome;
    let display = ui.display;
    let opened = open_count(ui, InputPopupPanel::Size);
    dynamic(
        move || (opened(), chrome.locale.get()),
        move |_| {
            let attrs = editor.sel_attrs.get_untracked();
            let base = display.skin.with_untracked(|s| s.dialogue.text.size);
            let em = attrs
                .style
                .shape
                .size_em
                .unwrap_or_else(|| attrs.style.shape.size_px.map_or(1.0, |px| px / base));
            let relative = signal(f64::from(em.clamp(0.5, 3.0)));
            let pixels = signal(f64::from(
                attrs
                    .style
                    .shape
                    .size_px
                    .unwrap_or(em * base)
                    .clamp(4.0, 400.0),
            ));
            let initial_relative = relative.get_untracked();
            let initial_pixels = pixels.get_untracked();
            let current = if attrs.mixed.contains(RichAttrMask::SIZE) {
                ui.now_t("tb-mixed")
            } else if let Some(em) = attrs.style.shape.size_em {
                format!("{em}×")
            } else if let Some(px) = attrs.style.shape.size_px {
                format!("{px}px")
            } else {
                ui.now_t("tb-inherit")
            };
            let size_known = !attrs.mixed.contains(RichAttrMask::SIZE);
            let presets = [0.75_f32, 1.25, 1.5, 2.0]
                .into_iter()
                .map(|v| {
                    let active = size_known
                        && attrs
                            .style
                            .shape
                            .size_em
                            .is_some_and(|e| (e - v).abs() < 0.01);
                    widget(
                        nana_ui::runtime::Chip::new(format!("{v}×"))
                            .selected(active)
                            .size(ControlSize::Small),
                    )
                    .key(format!("size-preset-{v}"))
                    .on_cx(move |_, _: &Activate, cx| {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(act(Tool::Size(Some(Size::Em(v)))));
                    })
                    .into_any()
                })
                .collect::<Vec<_>>();
            let apply_relative = widget(
                Button::new(ui.now_t("tb-apply-relative"))
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("size-apply-relative")
            .bind(move |b: &mut Button| {
                let dirty = (relative.get() - initial_relative).abs() > 1e-3;
                let kind = if dirty {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Subtle
                };
                if b.kind != kind {
                    b.kind = kind;
                }
            })
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Size(Some(Size::Em(
                    relative.get_untracked() as f32
                )))));
            });
            let apply_pixels = widget(
                Button::new(ui.now_t("tb-apply-pixels"))
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("size-apply-pixels")
            .bind(move |b: &mut Button| {
                let dirty = (pixels.get() - initial_pixels).abs() > 0.5;
                let kind = if dirty {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Subtle
                };
                if b.kind != kind {
                    b.kind = kind;
                }
            })
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Size(Some(Size::Px(
                    pixels.get_untracked() as f32
                )))));
            });
            let inherit_btn = widget(
                Button::new(ui.now_t("tb-inherit"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("size-inherit")
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Size(None)));
            });
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Type::Caption.text(typography_current(ui, &current))).key("size-current"),
                widget(Stack::row(0.0).gap_step(gap::step::TIGHT).wrap(true)).children(presets),
                widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::TIGHT)
                        .width(LengthSpec::Fill),
                )
                .children((
                    Type::Overline.view(format!("{} (×)", ui.now_t("tb-size-relative"))),
                    widget(
                        kit::number_input_continuous(relative.get_untracked())
                            .range(0.5, 3.0)
                            .step(0.05)
                            .size(ControlSize::Small)
                            .label(ui.now_t("tb-size-relative")),
                    )
                    .key("size-relative")
                    .on(move |e: &NumberChanged| relative.set(e.value))
                    .on_cx(
                        move |_, e: &nana_ui::runtime::NumberSubmitted, cx| {
                            relative.set(e.value);
                            InputPopupPanel::None.show(cx);
                            cx.dispatch_program_all(act(Tool::Size(Some(Size::Em(
                                e.value as f32,
                            )))));
                        },
                    ),
                    apply_relative,
                )),
                widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::TIGHT)
                        .width(LengthSpec::Fill),
                )
                .children((
                    Type::Overline.view(format!("{} (px)", ui.now_t("tb-size-pixels"))),
                    widget(
                        kit::number_input_continuous(pixels.get_untracked())
                            .range(4.0, 400.0)
                            .step(1.0)
                            .size(ControlSize::Small)
                            .label(ui.now_t("tb-size-pixels")),
                    )
                    .key("size-pixels")
                    .on(move |e: &NumberChanged| pixels.set(e.value))
                    .on_cx(
                        move |_, e: &nana_ui::runtime::NumberSubmitted, cx| {
                            pixels.set(e.value);
                            InputPopupPanel::None.show(cx);
                            cx.dispatch_program_all(act(Tool::Size(Some(Size::Px(
                                e.value as f32,
                            )))));
                        },
                    ),
                    apply_pixels,
                )),
                inherit_btn,
            ))
            .into_any()
        },
    )
    .into_any()
}

/// The most families the font panel lists for what is typed.
const FONT_MATCHES: usize = 8;

/// The families whose names hold what is typed into the font panel, each a
/// button applying it: a search over every built-in, installed and imported
/// family. Nothing while the field is blank or names one family exactly.
fn font_matches(ui: Ui, typed: Signal<String>) -> AnyView {
    dynamic(
        move || (typed.get(), ui.media.font_catalog.get()),
        move |(typed, catalog)| {
            let query = typed.trim().to_owned();
            let exact = catalog.iter().any(|f| f.name.eq_ignore_ascii_case(&query));
            let found: Vec<_> = if query.is_empty() || exact {
                Vec::new()
            } else {
                catalog
                    .iter()
                    .filter(|f| f.matches(&query))
                    .take(FONT_MATCHES)
                    .cloned()
                    .collect()
            };
            if found.is_empty() {
                return ().into_any();
            }
            let buttons: Vec<AnyView> = found
                .into_iter()
                .map(|f| {
                    let label = match f.hint() {
                        Some(hint) => format!("{} · {hint}", f.name),
                        None => f.name.clone(),
                    };
                    let name = f.name;
                    widget(
                        Button::new(label)
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Ghost),
                    )
                    .key(format!("font-match-{name}"))
                    .on_cx(move |_, _: &Activate, cx| {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(act(Tool::Font(Some(
                            nanatype_model::FontSlot::Family(name.clone()),
                        ))));
                    })
                    .into_any()
                })
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .width(LengthSpec::Fill),
            )
            .children(buttons)
            .into_any()
        },
    )
    .into_any()
}

pub(super) fn font_panel(ui: Ui) -> AnyView {
    let editor = ui.editor;
    let chrome = ui.chrome;
    let opened = open_count(ui, InputPopupPanel::Font);
    dynamic(
        move || (opened(), chrome.locale.get()),
        move |_| {
            use nanatype_model::FontSlot;
            let attrs = editor.sel_attrs.get_untracked();
            let current = if attrs.mixed.contains(RichAttrMask::FAMILY) {
                chrome.now_t("tb-mixed")
            } else if let Some(alias) = attrs.style.shape.family_alias.as_deref() {
                chrome.now_t(&format!("tb-font-{alias}"))
            } else {
                attrs
                    .style
                    .shape
                    .family
                    .as_ref()
                    .map_or_else(|| ui.now_t("tb-inherit"), |f| f.to_string())
            };
            let initial = if attrs.style.shape.family_alias.is_none() {
                attrs.style.shape.family.as_deref().unwrap_or("")
            } else {
                ""
            };
            let family = signal(initial.to_owned());
            let selected = move || {
                let name = family.get_untracked();
                (!name.trim().is_empty())
                    .then(|| Tool::Font(Some(FontSlot::Family(name.trim().into()))))
            };
            let choices = [
                ("tb-inherit", None),
                ("tb-font-body", Some(FontSlot::Body)),
                ("tb-font-name", Some(FontSlot::Name)),
                ("tb-font-accent", Some(FontSlot::Accent)),
            ]
            .into_iter()
            .map(|(key, font)| panel_action(ui.now_t(key), move || Some(Tool::Font(font.clone()))))
            .collect::<Vec<_>>();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Type::Caption.text(typography_current(ui, &current))).key("font-current"),
                choices,
                widget(
                    kit::text_input(initial)
                        .placeholder(ui.now_t("tb-font-family"))
                        .size(ControlSize::Small),
                )
                .key("font-family")
                .on(move |e: &TextChanged| family.set(e.value.to_string()))
                .on_cx(move |_, _: &TextSubmitted, cx| {
                    if let Some(tool) = selected() {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(act(tool));
                    }
                }),
                font_matches(ui, family),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((
                    widget(
                        Button::new(ui.now_t("common-apply"))
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Primary),
                    )
                    .bind(move |b: &mut Button| {
                        b.disabled = family.with(|n| n.trim().is_empty());
                    })
                    .on_cx(move |_, _: &Activate, cx| {
                        if let Some(tool) = selected() {
                            InputPopupPanel::None.show(cx);
                            cx.dispatch_program_all(act(tool));
                        }
                    }),
                    widget(
                        Button::new(ui.now_t("font-import"))
                            .icon(ti::UPLOAD)
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Ghost),
                    )
                    .key("font-import")
                    .on_cx(move |_, _: &Activate, cx| {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(Msg::ImportFont(
                            crate::msg::FontImportFor::Selection,
                        ));
                    }),
                )),
            ))
            .into_any()
        },
    )
    .into_any()
}

pub(super) fn alignment_panel(ui: Ui) -> AnyView {
    use nanatype_model::ParagraphAlign;
    let choices = [
        ("tb-inherit", None),
        ("tb-align-start", Some(ParagraphAlign::Start)),
        ("tb-align-center", Some(ParagraphAlign::Center)),
        ("tb-align-end", Some(ParagraphAlign::End)),
    ]
    .into_iter()
    .map(|(key, align)| panel_action(ui.now_t(key), move || Some(Tool::Align(align))))
    .collect::<Vec<_>>();
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(Type::Caption.text(""))
            .key("alignment-current")
            .bind(move |t: &mut Text| {
                let attrs = ui.editor.sel_attrs.get();
                let key = if attrs.paragraph_alignment_mixed {
                    "tb-mixed"
                } else {
                    match attrs
                        .paragraph_alignment
                        .and_then(super::super::rich::align_from_rich)
                    {
                        None => "tb-inherit",
                        Some(ParagraphAlign::Start) => "tb-align-start",
                        Some(ParagraphAlign::Center) => "tb-align-center",
                        Some(ParagraphAlign::End) => "tb-align-end",
                    }
                };
                t.value = typography_current(ui, &ui.now_t(key));
            }),
        choices,
    ))
    .into_any()
}

pub(super) fn ruby_panel(ui: Ui) -> AnyView {
    let reading = signal(String::new());
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            kit::text_input("")
                .placeholder(ui.now_t("tb-ruby-placeholder"))
                .size(ControlSize::Small),
        )
        .key("ruby-input")
        .bind(move |t: &mut nana_ui::runtime::TextInput| {
            let v = reading.get();
            if t.state.value.as_ref() != v.as_str() {
                t.state.replace_value(v);
            }
        })
        .on(move |e: &TextChanged| reading.set(e.value.to_string()))
        .on_cx(move |_, _: &TextSubmitted, cx| {
            let r = reading.get_untracked();
            if !r.trim().is_empty() {
                reading.set(String::new());
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Ruby(r)));
            }
        }),
        widget(Stack::row(0.0).gap_step(gap::step::TIGHT).wrap(true)).children((
            widget(
                Button::new(ui.now_t("tb-ruby-apply"))
                    .size(ControlSize::Small)
                    .kind(ButtonKind::Primary),
            )
            .bind(move |b: &mut Button| {
                b.disabled = reading.with(|r| r.trim().is_empty());
            })
            .on_cx(move |_, _: &Activate, cx| {
                let r = reading.get_untracked();
                if !r.trim().is_empty() {
                    reading.set(String::new());
                    InputPopupPanel::None.show(cx);
                    cx.dispatch_program_all(act(Tool::Ruby(r)));
                }
            }),
            widget(
                Button::new(ui.now_t("tb-ruby-remove"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(Tool::Ruby(String::new())));
            }),
        )),
    ))
    .into_any()
}

/// Outline and shadow: colour swatches for the outline, named looks for the
/// shadow, each with a way to take it off.
pub(super) fn stroke_panel(ui: Ui) -> AnyView {
    let accent = ui
        .display
        .skin
        .get_untracked()
        .effective_design_system()
        .palette
        .accent;
    let stroke = move |color: Rgba8| {
        Tool::Stroke(Some(Stroke {
            color,
            width_px: 2.0,
        }))
    };
    // A button that applies `tool` and closes the panel.
    let press = move |button: Button, tool: Tool| -> AnyView {
        widget(button)
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(act(tool.clone()));
            })
            .into_any()
    };
    let swatches: Vec<AnyView> = [
        ("tb-stroke-white", Rgba8::rgba(255, 255, 255, 255)), // design-tokens: data
        ("tb-stroke-black", Rgba8::rgba(0, 0, 0, 255)),       // design-tokens: data
        ("tb-stroke-accent", accent),
    ]
    .into_iter()
    .map(|(key, color)| press(swatch_button(ui.now_t(key), c(color)), stroke(color)))
    .collect();
    let small = |key: &str, kind: ButtonKind| {
        Button::new(ui.now_t(key))
            .kind(kind)
            .size(ControlSize::Small)
    };
    let drop = Shadow {
        color: Rgba8::rgba(0, 0, 0, 0x99), // design-tokens: data
        dx: 2.0,
        dy: 2.0,
        blur: 3.0,
    };
    let glow = Shadow {
        color: accent.with_alpha(220),
        dx: 0.0,
        dy: 0.0,
        blur: 8.0,
    };
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            caption(ui.now_t("tb-stroke")),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .align(AlignSpec::Center),
            )
            .children((
                swatches,
                press(
                    small("tb-stroke-none", ButtonKind::Ghost),
                    Tool::Stroke(None),
                ),
            )),
        )),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            caption(ui.now_t("tb-shadow")),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .align(AlignSpec::Center),
            )
            .children((
                press(
                    small("tb-shadow-drop", ButtonKind::Subtle),
                    Tool::Shadow(Some(drop)),
                ),
                press(
                    small("tb-shadow-glow", ButtonKind::Subtle).icon(ti::SPARKLES),
                    Tool::Shadow(Some(glow)),
                ),
                press(
                    small("tb-shadow-none", ButtonKind::Ghost),
                    Tool::Shadow(None),
                ),
            )),
        )),
    ))
    .into_any()
}
