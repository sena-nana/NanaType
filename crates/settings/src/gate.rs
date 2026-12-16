//! The settings schema gate: this build reads exactly [`SETTINGS_SCHEMA`].

use serde_json::Value;

use crate::schema::SETTINGS_SCHEMA;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaError {
    NotAnObject,
    /// Written by an older build, in a shape this one no longer reads.
    TooOld(u32),
    /// Written by a newer build; loading it would drop its fields' meaning.
    TooNew(u32),
}

/// Whether a parsed settings value is in this build's schema. A value that
/// names no schema is a hand-written one and reads as the current schema.
pub fn check_schema(value: &Value) -> Result<(), SchemaError> {
    let obj = value.as_object().ok_or(SchemaError::NotAnObject)?;
    match obj
        .get("schema")
        .and_then(Value::as_u64)
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
    {
        None => Ok(()),
        Some(schema) if schema == SETTINGS_SCHEMA => Ok(()),
        Some(schema) if schema > SETTINGS_SCHEMA => Err(SchemaError::TooNew(schema)),
        Some(schema) => Err(SchemaError::TooOld(schema)),
    }
}
