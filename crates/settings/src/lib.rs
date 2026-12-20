//! Persistent settings and window geometry.

#![forbid(unsafe_code)]

mod gate;
mod geometry;
mod schema;
mod store;
mod transfer;

#[cfg(test)]
mod tests;

pub use gate::{SchemaError, check_schema};
pub use geometry::{
    GeometryStore, MonitorInfo, MonitorKey, Placement, SavedFrame, layout_signature, monitor_for,
};
pub use schema::*;
pub use store::{
    LoadNote, Loaded, StartupPeek, load_json, load_settings, peek_startup, save_json, write_atomic,
    write_atomic_no_backup,
};
pub use transfer::{
    Applied, EXPORT_APP, EXPORT_FORMAT, EmbeddedFile, Envelope, ExportOptions, Exported,
    ImportError, ImportMode, Incoming, MAX_AVATAR_BYTES, PREVIOUS_FILE, PROFILE_DIR, Profile,
    changed_sections, export, has_legacy_profiles, load_profiles, migrate_profiles, parse_import,
};
