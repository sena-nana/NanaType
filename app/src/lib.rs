//! NanaType: typewriter dialogue for VTubers.
//!
//! Three windows share one session: the input window (toolbar, a live
//! preview identical to the typewriter, and the editor), the transparent
//! dialogue box, and the live-chat history. Both overlays can be
//! captured by OBS through window capture or Spout2. With chat linked, a
//! chat panel lists the live chat for the streamer to answer.

#![recursion_limit = "512"]

pub mod app;
pub mod archive;
pub mod assets;
pub(crate) mod bg;
pub(crate) mod canvas;
pub mod chat;
pub mod clock;
pub mod completion;
#[doc(hidden)]
pub mod core_bridge;
pub mod diag;
pub mod domain;
pub(crate) mod fonts;
pub mod host;
pub mod i18n;
pub(crate) mod instance;
pub(crate) mod localtime;
pub mod media;
pub mod msg;
pub mod output;
pub(crate) mod paths;
mod perf;
pub(crate) mod pipeline_cache;
pub mod plugins;
pub(crate) mod scheduler;
pub(crate) mod scheduling;
pub mod services;
pub(crate) mod shell;
pub mod skin_fonts;
pub mod skin_theme;
pub mod stickers;
pub mod ui;
pub mod windows;

use std::process::ExitCode;
use std::sync::Arc;

use nana_ui::NanaApplication;

use crate::pipeline_cache::DiskPipelineCache;
use crate::windows::AppWindow;

/// The GitHub Releases update check.
pub const UPDATES: bool = cfg!(feature = "updates");

pub(crate) const LICENSE_LABEL: &str = "NanaType · MIT";
pub(crate) const LICENSE_TEXT: &str = concat!(
    include_str!("../../LICENSE"),
    "\n",
    include_str!("../../LICENSE-MIT")
);

/// Run the application; returns when the user quits.
pub fn run() -> ExitCode {
    let paths = paths::Paths::of_app();
    let startup = nanatype_settings::peek_startup(&paths.settings());
    // The renderer picks its GPU from the environment once, at startup; the
    // single-instance listener is the first thread that could race the write.
    // SAFETY: no other thread runs yet.
    unsafe { crate::scheduling::choose_adapter(startup.performance.gpu_adapter.as_deref()) };
    if !instance::claim() {
        return ExitCode::SUCCESS;
    }
    clock::now_ms();

    // The macro embeds the identity marker the packager validates against.
    let identity = nana_ui_platform::application_identity!(
        id: "dev.sena-nana.nanatype",
        name: "NanaType",
        version: env!("CARGO_PKG_VERSION"),
        vendor: "sena-nana",
    );
    debug_assert_eq!(identity.id, paths::APP_ID);
    // The primary window is the input window. Resolve its native startup frame
    // before creating it, while settings initialization controls when it is shown.
    let defaults = nanatype_settings::Settings {
        accessibility: startup.accessibility,
        ..Default::default()
    };
    let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
        .load(nanatype_skin::DEFAULT_SKIN)
        .expect("built-in skin")
        .skin;
    let primary = windows::descriptor(&AppWindow::Input, "NanaType", &skin, &defaults);
    #[cfg(windows)]
    let primary = {
        let mut primary = primary;
        windows::place_startup_input(&mut primary, &paths, &defaults);
        primary
    };
    // The session log starts with the runtime, before settings load.
    let pipeline_cache = DiskPipelineCache::new(paths.pipeline_cache());
    match NanaApplication::builder(identity)
        .diagnostics(nanatype_diag::config(startup.diagnostics.verbose))
        .pipeline_cache(Arc::new(pipeline_cache))
        .run::<host::Host>(primary)
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("NanaType: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The interface language the settings ask for, else the system's.
pub(crate) fn locale_of(s: &nanatype_settings::Settings) -> i18n::Locale {
    s.general
        .locale
        .as_deref()
        .and_then(i18n::Locale::from_tag)
        .unwrap_or_else(i18n::Locale::system)
}

/// Whether `doc` still has reactive updates or layout/world work before its
/// geometry can be read safely. Outbound program messages do not invalidate
/// the current layout.
pub(crate) fn needs_layout(doc: &nana_ui::runtime::RuntimeDocument) -> bool {
    let cx = doc.context();
    cx.has_pending_reactive() || cx.world().has_pending_work()
}

/// Whether `doc` has reactive updates or scheduled work left, so its window
/// must draw again.
pub(crate) fn needs_redraw(doc: &nana_ui::runtime::RuntimeDocument) -> bool {
    needs_layout(doc) || doc.context().has_program_messages()
}

/// Put a window's document in `locale`: the language its text shapes in, so
/// Han characters take that language's glyph forms, and what NanaUI's own
/// controls say. Both are set before a window's views are built and again
/// on a switch; NanaUI rewrites the controls already built.
pub fn apply_locale(cx: &mut nana_ui::runtime::AppContext, locale: i18n::Locale) {
    cx.set_default_language(nana_ui::runtime::LanguageTag::new(locale.tag()));
    if let Err(e) = cx.set_framework_strings(i18n::framework_strings(locale)) {
        nanatype_diag::report!(diag::LOCALE_STRINGS_FAILED; "framework strings: {e}");
    }
}
