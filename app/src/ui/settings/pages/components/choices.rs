//! What a component is drawn with: the template it shows, the skin it wears,
//! why that pair cannot work, and the template's params. Every choice stays
//! in the preview until it is applied.

use std::collections::BTreeMap;

use nana_ui::runtime::view::{computed, untrack};
use nanatype_skin::PreparedSkin;
use nanatype_template::{TemplateSpec, bindings::BindingNamespace};

use crate::ui::preview::{catalogue_skin, change_overlay, set_template, skin_of, staged};
use crate::ui::settings::pages::*;
use crate::windows::OverlayId;

/// The skin and the packages' templates a component is drawn from.
pub(super) struct Drawn {
    pub(super) skin: Arc<PreparedSkin>,
    pub(super) external: Arc<BTreeMap<String, TemplateSpec>>,
}

/// What component `id` is drawn from under the unsaved choices, tracked.
pub(super) fn drawn(ui: Ui, id: &OverlayId) -> Drawn {
    Drawn {
        skin: catalogue_skin(ui, skin_of(&staged(*ui), id)),
        external: ui.scene.external_templates.get(),
    }
}

/// What decides a component's template: which one it asks for, whether the
/// skin's own version is skipped, and what it is drawn from. A changed param
/// or size leaves it as it is.
pub(super) type DrawnKey = (Option<String>, bool, String, usize, usize, Locale);

pub(super) fn drawn_key(ui: Ui, id: &OverlayId) -> DrawnKey {
    let s = staged(*ui);
    let drawn = drawn(ui, id);
    (
        id.template_id(&s).map(str::to_owned),
        id.window_config(&s)
            .is_some_and(|w| w.force_universal_template),
        skin_of(&s, id).to_owned(),
        Arc::as_ptr(&drawn.skin) as usize,
        Arc::as_ptr(&drawn.external) as usize,
        ui.chrome.locale.get(),
    )
}

/// Component `id`'s template as it is now drawn.
fn spec(ui: Ui, id: &OverlayId) -> Option<Arc<TemplateSpec>> {
    let drawn = drawn(ui, id);
    id.template(&staged(*ui), &drawn.skin, Some(&drawn.external))
        .map(|t| Arc::new(t.spec.clone()))
}

/// Why `skin` cannot draw component `id` under `s`, in a few words.
fn refused(
    s: &Settings,
    id: &OverlayId,
    skin: &PreparedSkin,
    external: &BTreeMap<String, TemplateSpec>,
    locale: Locale,
) -> Option<String> {
    let template = id.template(s, skin, Some(external))?;
    let compat = crate::ui::scene::check_skin_template(skin, template.spec);
    crate::ui::scene::format_compat_short(&compat, locale)
}

/// A template a custom scene can show: its id, its name and description in
/// `locale` and, when `skin` cannot draw it, why.
pub(crate) struct SceneTemplate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) unusable: Option<String>,
}

/// Every template a custom scene can show (built in, then the skin's, then
/// installed packages'), with what `skin` makes of each.
pub(crate) fn scene_templates(
    ui: Ui,
    skin: &PreparedSkin,
    force_universal: bool,
    locale: Locale,
) -> Vec<SceneTemplate> {
    let external = ui.scene.external_templates.get_untracked();
    let mut ids: Vec<String> = nanatype_template::builtin_templates()
        .keys()
        .cloned()
        .collect();
    for id in skin.templates.keys().chain(external.keys()) {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let tag = locale.tag();
    ids.into_iter()
        .map(|id| {
            let resolved = crate::canvas::resolve_overlay_template(
                &id,
                skin,
                Some(&*external),
                force_universal,
            );
            let name = resolved
                .as_ref()
                .map(|r| nanatype_pkg::localized(&r.spec.name, tag, ""))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let description = resolved
                .as_ref()
                .map(|r| nanatype_pkg::localized(&r.spec.description, tag, ""))
                .unwrap_or_default();
            let unusable = resolved.and_then(|r| {
                let compat = crate::ui::scene::check_skin_template(skin, r.spec);
                crate::ui::scene::format_compat_short(&compat, locale)
            });
            SceneTemplate {
                id,
                name,
                description,
                unusable,
            }
        })
        .collect()
}

/// The templates component `id` can choose from. The dialogue and lyrics
/// name their own template by an empty value.
pub(super) fn template_options(ui: Ui, id: &OverlayId) -> Vec<SelectOption> {
    use nanatype_template as t;
    let locale = ui.chrome.locale.get();
    if let Some(keys) = match id {
        OverlayId::Display => Some(
            &[
                ("", "components-template-dialogue"),
                (t::TEMPLATE_SUBTITLE_LINE, "skins-single-line"),
            ][..],
        ),
        OverlayId::Lyrics => Some(
            &[
                ("", "lyrics-display-mode-classic"),
                (
                    t::TEMPLATE_SUBTITLE_LINE,
                    "lyrics-display-mode-subtitle-line",
                ),
                (t::TEMPLATE_NOW_PLAYING, "lyrics-display-mode-now-playing"),
                (t::TEMPLATE_LYRICS, "lyrics-display-mode-lyrics"),
            ][..],
        ),
        _ => None,
    } {
        let s = staged(*ui);
        let drawn = drawn(ui, id);
        return keys
            .iter()
            .map(|(value, key)| {
                let mut with = (*s).clone();
                if let Some(o) = id.overlay_settings_mut(&mut with) {
                    o.template = (!value.is_empty()).then(|| (*value).to_owned());
                }
                let opt = SelectOption::new(*value, I18N.t_in(locale, key));
                match refused(&with, id, &drawn.skin, &drawn.external, locale) {
                    Some(reason) => opt.hint(reason).disabled(true),
                    None => opt,
                }
            })
            .collect();
    }
    let force = id
        .window_config(&staged(*ui))
        .is_some_and(|w| w.force_universal_template);
    scene_templates(ui, &drawn(ui, id).skin, force, locale)
        .into_iter()
        .map(|t| {
            let opt = SelectOption::new(t.id, t.name);
            match t.unusable {
                Some(reason) => opt.hint(reason).disabled(true),
                None => opt,
            }
        })
        .collect()
}

/// The skins component `id` can wear: the main one by an empty value, then
/// every one that loads.
pub(super) fn skin_options(ui: Ui, id: &OverlayId) -> Vec<SelectOption> {
    let locale = ui.chrome.locale.get();
    let s = staged(*ui);
    let external = ui.scene.external_templates.get();
    let option = |value: String, text: String, skin: &PreparedSkin| {
        let opt = SelectOption::new(value, text);
        match refused(&s, id, skin, &external, locale) {
            Some(reason) => opt.hint(reason).disabled(true),
            None => opt,
        }
    };
    let main = catalogue_skin(ui, &s.skin.id);
    ui.media.skins.with(|rows| {
        let name = rows
            .iter()
            .find(|r| r.id == s.skin.id)
            .map_or(s.skin.id.as_str(), |r| r.name.as_str());
        let follow = I18N.tr_in(locale, "components-skin-follow", &[("name", name.into())]);
        std::iter::once(option(String::new(), follow, &main))
            .chain(rows.iter().filter_map(|r| {
                let skin = r.skin.as_ref().filter(|_| r.error.is_none())?;
                Some(option(r.id.clone(), r.name.clone(), skin))
            }))
            .collect()
    })
}

/// A select over `options`, which follow what the component is drawn with.
fn choice(
    ui: Ui,
    id: &OverlayId,
    key: &'static str,
    label_key: &str,
    options: fn(Ui, &OverlayId) -> Vec<SelectOption>,
    get: fn(&Settings, &OverlayId) -> String,
    set: impl Fn(&OverlayId, Option<String>) + Send + 'static,
) -> AnyView {
    let (read, write, listed) = (id.clone(), id.clone(), id.clone());
    // Worked out again only when what it is drawn with changes, not with
    // every param and slider.
    let drawn = computed({
        let id = id.clone();
        move || {
            (
                drawn_key(ui, &id),
                staged(*ui).skin.id.clone(),
                ui.media.skins.with(|rows| Arc::as_ptr(rows) as usize),
            )
        }
    });
    let mut listed_for = None;
    let mut select = Select::new(Some(untrack(|| get(&staged(*ui), id))))
        .options(untrack(|| options(ui, id)))
        .accessible_name(ui.now_t(label_key))
        .size(ControlSize::Small);
    crate::ui::kit::dense_width(Arc::make_mut(&mut select.style.layout));
    widget(select)
        .key(key)
        .bind(move |s: &mut Select| {
            let now = drawn.get();
            if listed_for.as_ref() != Some(&now) {
                s.options = untrack(|| options(ui, &listed));
                listed_for = Some(now);
            }
            let v: Arc<str> = get(&staged(*ui), &read).into();
            if s.value.as_ref() != Some(&v) {
                s.value = Some(v);
            }
        })
        .on(move |e: &SelectChanged| {
            set(&write, (!e.value.is_empty()).then(|| e.value.to_string()));
        })
        .into_any()
}

/// The template picker of component `id`.
pub(super) fn template_select(ui: Ui, id: &OverlayId) -> AnyView {
    choice(
        ui,
        id,
        "component-template",
        "components-tab-template",
        template_options,
        |s, id| id.template_id(s).unwrap_or_default().to_owned(),
        move |id, template| set_template(*ui, id, template),
    )
}

/// The skin component `id` wears: the main one, or one of its own.
pub(super) fn skin_select(ui: Ui, id: &OverlayId) -> AnyView {
    choice(
        ui,
        id,
        "component-skin",
        "components-skin",
        skin_options,
        |s, id| id.skin_override(s).unwrap_or_default().trim().to_owned(),
        move |id, skin| change_overlay(*ui, id, |d| d.skin = Some(skin)),
    )
}

/// Whether the skin component `id` wears brings its own version of the
/// template it shows, tracked.
pub(super) fn has_own_version(ui: Ui, id: &OverlayId) -> bool {
    let s = staged(*ui);
    id.template_id(&s)
        .or(id.standard_template())
        .is_some_and(|t| drawn(ui, id).skin.templates.contains_key(t))
}

/// The skin's own version of the template, or the one every skin shares.
pub(super) fn version_select(ui: Ui, id: &OverlayId) -> AnyView {
    choice(
        ui,
        id,
        "component-version",
        "components-version",
        |ui, _| {
            [
                ("", "components-version-skin"),
                ("universal", "components-version-universal"),
            ]
            .into_iter()
            .map(|(v, key)| SelectOption::new(v, ui.now_t(key)))
            .collect()
        },
        |s, id| {
            let forced = id
                .window_config(s)
                .is_some_and(|w| w.force_universal_template);
            if forced { "universal" } else { "" }.to_owned()
        },
        move |id, v| {
            change_overlay(*ui, id, |d| {
                d.force_universal = Some(v.is_some());
                // The two versions may declare different params.
                d.raw.clear();
            });
        },
    )
}

/// Whether component `id`'s template reads the live counts, tracked.
pub(super) fn reads_stats(ui: Ui, id: &OverlayId) -> bool {
    spec(ui, id).is_some_and(|t| {
        t.used_namespaces
            .iter()
            .any(|ns| matches!(ns, BindingNamespace::Chat | BindingNamespace::Stream))
    })
}

/// Whether component `id`'s template declares params, tracked.
pub(super) fn has_params(ui: Ui, id: &OverlayId) -> bool {
    spec(ui, id).is_some_and(|t| !t.params.is_empty())
}

/// The params component `id`'s template declares, rebuilt when it switches
/// template or skin.
pub(super) fn params(ui: Ui, id: &OverlayId) -> AnyView {
    let (read, id) = (id.clone(), id.clone());
    dynamic(
        move || drawn_key(ui, &read),
        move |_| {
            let spec = untrack(|| spec(ui, &id))?;
            crate::ui::param_controls::overlay_view(*ui, id.clone(), spec)
        },
    )
    .into_any()
}

/// Why component `id`'s skin cannot draw its template, when it cannot.
pub(super) fn compat_banner(ui: Ui, id: &OverlayId) -> AnyView {
    let id = id.clone();
    dynamic(
        move || {
            let drawn = drawn(ui, &id);
            let s = staged(*ui);
            let template = id.template(&s, &drawn.skin, Some(&drawn.external))?;
            let compat = crate::ui::scene::check_skin_template(&drawn.skin, template.spec);
            crate::ui::scene::format_compat_reason(&template.id, &compat, ui.chrome.locale.get())
        },
        |reason| {
            reason
                .clone()
                .map(|text| crate::ui::kit::callout(crate::ui::kit::Tone::Danger, text))
        },
    )
    .into_any()
}
