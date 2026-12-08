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
pub mod bg;
pub mod canvas;
pub mod chat;
pub mod clock;
pub mod completion;
pub mod diag;
pub mod fonts;
pub mod host;
pub mod i18n;
pub mod instance;
pub mod localtime;
pub mod media;
pub mod msg;
pub mod output;
pub mod paths;
mod perf;
pub mod pipeline_cache;
pub mod plugin_host;
pub mod plugins;
pub mod scheduler;
pub mod scheduling;
pub mod services;
pub mod shell;
pub mod skin_fonts;
pub mod skin_theme;
pub mod stickers;
pub mod ui;
pub mod windows;

use std::process::ExitCode;
use std::sync::Arc;

use nana_ui::NanaApplication;

use crate::pipeline_cache::DiskPipelineCache;
use crate::windows::WindowKind;

/// The GitHub Releases update check.
pub const UPDATES: bool = cfg!(feature = "updates");

pub const LICENSE_LABEL: &str = "NanaType · MIT";
pub const LICENSE_TEXT: &str = concat!(
    include_str!("../../LICENSE"),
    "\n",
    include_str!("../../LICENSE-MIT")
);

/// Run the application; returns when the user quits.
pub fn run() -> ExitCode {
    if worker_entry() {
        return ExitCode::SUCCESS;
    }
    // The renderer picks its GPU from the environment once, at startup; the
    // single-instance listener is the first thread that could race the write.
    let saved = nanatype_settings::peek_performance(&paths::Paths::of_app().settings());
    // SAFETY: no other thread runs yet.
    unsafe { crate::scheduling::choose_adapter(saved.gpu_adapter.as_deref()) };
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
    // The primary window is the input window; it opens hidden and is placed
    // and shown once the monitor layout is known.
    let defaults = nanatype_settings::Settings {
        accessibility: nanatype_settings::peek_accessibility(&paths::Paths::of_app().settings()),
        ..Default::default()
    };
    let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
        .load(nanatype_theme::DEFAULT_SKIN)
        .expect("built-in skin")
        .skin;
    let primary = windows::descriptor(WindowKind::Input, "NanaType", &skin, &defaults);
    // The session log starts with the runtime, before settings load.
    let logging = nanatype_settings::peek_diagnostics(&paths::Paths::of_app().settings());
    let pipeline_cache = DiskPipelineCache::new(paths::Paths::of_app().pipeline_cache());
    match NanaApplication::builder(identity)
        .diagnostics(nanatype_diag::config(logging.verbose))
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

/// Run as a plugin worker when this process was started as one. The app calls
/// this first in `main`: the host re-launches its own executable with
/// [`nanatype_plugins::WORKER_ARG`], so plugins need no extra binary.
pub fn worker_entry() -> bool {
    if std::env::args().nth(1).as_deref() == Some(nanatype_plugins::WORKER_ARG) {
        nanatype_plugins::run_worker();
        return true;
    }
    false
}

/// The interface language the settings ask for, else the system's.
pub fn locale_of(s: &nanatype_settings::Settings) -> i18n::Locale {
    s.general
        .locale
        .as_deref()
        .and_then(i18n::Locale::from_tag)
        .unwrap_or_else(i18n::Locale::system)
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
pub fn apply_locale(cx: &mut nana_ui::runtime::AppContext, locale: i18n::Locale) {
    cx.set_default_language(nana_ui::runtime::LanguageTag::new(locale.tag()));
    if let Err(e) = cx.set_framework_strings(i18n::framework_strings(locale)) {
        nanatype_diag::report!(diag::LOCALE_STRINGS_FAILED; "framework strings: {e}");
    }
}
