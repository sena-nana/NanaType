//! The framework NanaType and NanaType Editor share: the skin renderer
//! (dialogue box, history, input box), the UI kit, the isolated skin preview,
//! the plugin worker host, the media server and where files live.
//!
//! Neither product's features live here: live chat, P2P, stickers, outputs
//! and hotkeys stay in `nanatype`; drafts, signing and the debugger stay in
//! `nanatype-editor`.

#![recursion_limit = "512"]

pub mod assets;
pub mod canvas;
pub mod clock;
pub mod diag;
pub mod instance;
pub mod localtime;
pub mod media;
pub mod packages;
pub mod paths;
pub mod pipeline_cache;
pub mod plugin_host;
pub mod shell;
pub mod skin_fonts;
pub mod skin_theme;
pub mod ui;

/// Run as a plugin worker when this process was started as one. Both products
/// call this first in `main`: the host re-launches its own executable with
/// [`nanatype_plugins::WORKER_ARG`], so live plugins and the debugger need no
/// extra binary.
pub fn worker_entry() -> bool {
    if std::env::args().nth(1).as_deref() == Some(nanatype_plugins::WORKER_ARG) {
        nanatype_plugins::run_worker();
        return true;
    }
    false
}

/// The interface language the settings ask for, else the system's.
pub fn locale_of(s: &nanatype_settings::Settings) -> nanatype_i18n::Locale {
    s.general
        .locale
        .as_deref()
        .and_then(nanatype_i18n::Locale::from_tag)
        .unwrap_or_else(nanatype_i18n::Locale::system)
}

/// Whether `doc` has reactive updates or scheduled work left, so its window
/// must draw again.
pub fn needs_redraw(doc: &nana_ui::runtime::RuntimeDocument) -> bool {
    let cx = doc.context();
    cx.has_pending_reactive() || cx.world().has_pending_work()
}

/// Put a window's document in `locale`: the language its text shapes in, so
/// Han characters take that language's glyph forms, and what NanaUI's own
/// controls say. Both are set before a window's views are built and again
/// on a switch; NanaUI rewrites the controls already built.
pub fn apply_locale(cx: &mut nana_ui::runtime::AppContext, locale: nanatype_i18n::Locale) {
    cx.set_default_language(nana_ui::runtime::LanguageTag::new(locale.tag()));
    if let Err(e) = cx.set_framework_strings(nanatype_i18n::framework_strings(locale)) {
        nanatype_diag::report!(diag::LOCALE_STRINGS_FAILED; "framework strings: {e}");
    }
}
