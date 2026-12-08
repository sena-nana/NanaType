//! Persistent settings and window geometry.

#![forbid(unsafe_code)]

mod geometry;
mod migrate;
mod schema;
mod store;
mod transfer;

#[cfg(test)]
mod tests;

pub use geometry::{
    GeometryStore, InputDockLayout, InputDockTab, MonitorInfo, MonitorKey, Placement, SavedFrame,
    layout_signature, monitor_for,
};
pub use migrate::{MigrateError, migrate};
pub use schema::*;
pub use store::{
    LoadNote, Loaded, StartupPeek, load_json, load_settings, peek_accessibility, peek_diagnostics,
    peek_performance, peek_startup, save_json, write_atomic, write_atomic_no_backup,
};
pub use transfer::{
    Applied, EXPORT_APP, EXPORT_FORMAT, EmbeddedFile, Envelope, ExportOptions, Exported,
    ImportError, ImportMode, Incoming, MAX_AVATAR_BYTES, PREVIOUS_FILE, PROFILE_DIR, PROFILE_SCOPE,
    Profile, ProfileFile, changed_sections, export, load_profiles, new_profile_id, parse_import,
    profile_sections, valid_profile_id,
};
