//! Local declaration patches preserve comments and sparse inheritance.
use super::*;
use crate::{DataSpec, PipelineSpec, clean_path};
use std::collections::BTreeSet;
pub use toml::Value as PropertyValue;
use toml_edit::{Item, Value};
pub fn parse_document(text: &str) -> Result<toml::Table, FileError> {
    toml::from_str(text).map_err(error)
}
pub fn skin_properties(skin: &crate::Skin) -> Result<toml::Table, FileError> {
    toml::Value::try_from(skin)
        .map_err(error)?
        .try_into()
        .map_err(error)
}
pub fn value_at<'a>(root: &'a toml::Table, path: &[String]) -> Option<&'a toml::Value> {
    let (first, rest) = path.split_first()?;
    let mut value = root.get(first)?;
    for key in rest {
        value = match value {
            toml::Value::Table(t) => t.get(key)?,
            toml::Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}
fn bindings(value: &PropertyValue, out: &mut BTreeMap<String, usize>) {
    match value {
        PropertyValue::Table(t)
            if t.len() == 1 && t.get("param").and_then(PropertyValue::as_str).is_some() =>
        {
            *out.entry(t["param"].as_str().unwrap().into()).or_default() += 1;
        }
        PropertyValue::Table(t) => {
            for v in t.values() {
                bindings(v, out)
            }
        }
        PropertyValue::Array(a) => {
            for v in a {
                bindings(v, out)
            }
        }
        _ => {}
    }
}
pub fn bound_at(root: &toml::Table, path: &[String]) -> bool {
    (1..=path.len()).any(|n| {
        value_at(root, &path[..n])
            .and_then(PropertyValue::as_table)
            .is_some_and(|t| {
                t.len() == 1 && t.get("param").and_then(PropertyValue::as_str).is_some()
            })
    }) || value_at(root, path).is_some_and(|v| {
        let mut found = BTreeMap::new();
        bindings(v, &mut found);
        !found.is_empty()
    })
}
pub fn literal(value: &toml::Value) -> String {
    edit_value(value).to_string()
}
fn edit_value(v: &toml::Value) -> Value {
    match v {
        toml::Value::String(v) => v.as_str().into(),
        toml::Value::Integer(v) => (*v).into(),
        toml::Value::Float(v) => (*v).into(),
        toml::Value::Boolean(v) => (*v).into(),
        toml::Value::Datetime(v) => v.to_string().parse().expect("valid datetime"),
        toml::Value::Array(v) => {
            let mut a = toml_edit::Array::new();
            for v in v {
                a.push(edit_value(v));
            }
            Value::Array(a)
        }
        toml::Value::Table(v) => {
            let mut t = toml_edit::InlineTable::new();
            for (k, v) in v {
                t.insert(k, edit_value(v));
            }
            Value::InlineTable(t)
        }
    }
}
pub fn set_declaration(
    project: &mut PackageProject,
    file: &str,
    path: &[String],
    raw: Option<&str>,
    inherited: Option<&toml::Table>,
    unbind: bool,
) -> Result<(), FileError> {
    if path.is_empty() || path.len() > 32 {
        return Err(error("select a declaration field"));
    }
    if file == PACKAGE_MANIFEST
        && matches!(
            path[0].as_str(),
            "id" | "format" | "schema" | "derived_from"
        )
    {
        return Err(error("package identity must be changed by deriving a copy"));
    }
    let text = project.text(file)?;
    let local = parse_document(text)?;
    if let Some(raw) = raw
        && !unbind
        && (bound_at(&local, path) || inherited.is_some_and(|t| bound_at(t, path)))
    {
        let before = value_at(&local, path).or_else(|| inherited.and_then(|t| value_at(t, path)));
        let parsed = parse_document(&format!("value={raw}"))?;
        let mut old = BTreeMap::new();
        let mut new = BTreeMap::new();
        if let Some(v) = before {
            bindings(v, &mut old);
        }
        if let Some(v) = parsed.get("value") {
            bindings(v, &mut new);
        }
        if old.is_empty() || old != new {
            return Err(error(
                "explicitly unlink the parameter before replacing a bound value",
            ));
        }
    }
    let value = raw
        .map(|raw| {
            format!("value = {raw}\n")
                .parse::<toml_edit::DocumentMut>()
                .map_err(error)
                .and_then(|d| {
                    if d.as_table().len() != 1 || !d["value"].is_value() {
                        return Err(error("enter exactly one TOML value"));
                    }
                    Ok(d["value"].clone())
                })
        })
        .transpose()?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(error)?;
    patch(doc.as_item_mut(), path, value, inherited, &mut Vec::new())?;
    let output = doc.to_string();
    if file == PACKAGE_MANIFEST {
        PackageManifest::parse(&output)?;
    }
    project.set(file, output.into_bytes())
}
fn seed(inherited: Option<&toml::Table>, path: &[String]) -> Option<Item> {
    Some(Item::Value(edit_value(value_at(inherited?, path)?)))
}
fn patch(
    item: &mut Item,
    keys: &[String],
    replacement: Option<Item>,
    inherited: Option<&toml::Table>,
    prefix: &mut Vec<String>,
) -> Result<(), FileError> {
    if keys.is_empty() {
        if let Some(mut next) = replacement {
            if let (Some(a), Some(b)) = (item.as_value(), next.as_value_mut()) {
                *b.decor_mut() = a.decor().clone();
            }
            *item = next;
        } else {
            *item = Item::None;
        }
        return Ok(());
    }
    if let Some(value) = item.as_value_mut() {
        return patch_value(value, keys, replacement, inherited, prefix);
    }
    if let Some(array) = item.as_array_of_tables_mut() {
        let i = keys[0].parse::<usize>().map_err(error)?;
        if keys.len() == 1 {
            if replacement.is_none() {
                if i >= array.len() {
                    return Err(error("array index is out of bounds"));
                }
                array.remove(i);
                return Ok(());
            }
            return Err(error("edit table array entries through their fields"));
        }
        let table = array
            .get_mut(i)
            .ok_or_else(|| error("array index is out of bounds"))?;
        prefix.push(keys[0].clone());
        let result = patch_table(table, &keys[1..], replacement, inherited, prefix);
        prefix.pop();
        return result;
    }
    if item.is_none() {
        *item = Item::Table(toml_edit::Table::new());
    }
    let table = item
        .as_table_mut()
        .ok_or_else(|| error("field parent is not a table"))?;
    patch_table(table, keys, replacement, inherited, prefix)
}
fn patch_table(
    table: &mut toml_edit::Table,
    keys: &[String],
    replacement: Option<Item>,
    inherited: Option<&toml::Table>,
    prefix: &mut Vec<String>,
) -> Result<(), FileError> {
    let key = &keys[0];
    prefix.push(key.clone());
    if keys.len() == 1 && replacement.is_none() {
        table.remove(key);
        prefix.pop();
        return Ok(());
    }
    if !table.contains_key(key) && keys.len() > 1 {
        let value = seed(inherited, prefix)
            .filter(|i| i.is_array() || i.is_array_of_tables())
            .unwrap_or_else(|| Item::Table(toml_edit::Table::new()));
        table.insert(key, value);
    }
    let result = patch(
        table.entry(key).or_insert(Item::None),
        &keys[1..],
        replacement,
        inherited,
        prefix,
    );
    prefix.pop();
    result
}
fn patch_value(
    value: &mut Value,
    keys: &[String],
    replacement: Option<Item>,
    inherited: Option<&toml::Table>,
    prefix: &mut Vec<String>,
) -> Result<(), FileError> {
    if keys.is_empty() {
        let mut next = replacement
            .ok_or_else(|| error("remove the containing field instead"))?
            .into_value()
            .map_err(|_| error("expected value"))?;
        *next.decor_mut() = value.decor().clone();
        *value = next;
        return Ok(());
    }
    let key = &keys[0];
    prefix.push(key.clone());
    let result = match value {
        Value::Array(array) => {
            let i = key.parse::<usize>().map_err(error)?;
            if i == array.len() && keys.len() == 1 {
                if let Some(next) = replacement {
                    array.push(
                        next.into_value()
                            .map_err(|_| error("expected array value"))?,
                    );
                }
                Ok(())
            } else if keys.len() == 1 && replacement.is_none() {
                if i >= array.len() {
                    return Err(error("array index is out of bounds"));
                }
                array.remove(i);
                Ok(())
            } else {
                patch_value(
                    array
                        .get_mut(i)
                        .ok_or_else(|| error("array index is out of bounds"))?,
                    &keys[1..],
                    replacement,
                    inherited,
                    prefix,
                )
            }
        }
        Value::InlineTable(table) => {
            if keys.len() == 1 && replacement.is_none() {
                table.remove(key);
                Ok(())
            } else {
                if !table.contains_key(key) {
                    table.insert(
                        key,
                        seed(inherited, prefix)
                            .and_then(|i| i.into_value().ok())
                            .unwrap_or_else(|| Value::InlineTable(toml_edit::InlineTable::new())),
                    );
                }
                patch_value(
                    table.get_mut(key).unwrap(),
                    &keys[1..],
                    replacement,
                    inherited,
                    prefix,
                )
            }
        }
        _ => Err(error("field parent is not a container")),
    };
    prefix.pop();
    result
}

/// Byte range of the source block that declares `path`: its `[a.b]` header
/// (or the n-th `[[a.b]]`) through its sub-tables, up to the next table.
pub fn table_range(text: &str, path: &[String]) -> Option<(usize, usize)> {
    enum Target<'a> {
        Table(&'a toml_edit::Table),
        Item(&'a toml_edit::Item),
    }

    fn lookup<'a>(root: &'a toml_edit::Table, path: &[String]) -> Option<&'a toml_edit::Table> {
        let mut cur = Target::Item(root.get(path.first()?)?);
        for key in &path[1..] {
            cur = match cur {
                Target::Item(toml_edit::Item::Table(t)) | Target::Table(t) => {
                    Target::Item(t.get(key)?)
                }
                Target::Item(toml_edit::Item::ArrayOfTables(a)) => {
                    let i = key.parse::<usize>().ok()?;
                    Target::Table(a.get(i)?)
                }
                Target::Item(_) => return None,
            };
        }
        match cur {
            Target::Table(t) => Some(t),
            Target::Item(toml_edit::Item::Table(t)) => Some(t),
            Target::Item(_) => None,
        }
    }

    fn collect_starts(item: &toml_edit::Item, skip: *const toml_edit::Table, out: &mut Vec<usize>) {
        match item {
            toml_edit::Item::Table(t) => {
                if std::ptr::eq(t, skip) {
                    return;
                }
                if !t.is_implicit()
                    && !t.is_dotted()
                    && let Some(span) = t.span()
                {
                    out.push(span.start);
                }
                for (_, child) in t.iter() {
                    collect_starts(child, skip, out);
                }
            }
            toml_edit::Item::ArrayOfTables(a) => {
                for t in a.iter() {
                    if std::ptr::eq(t, skip) {
                        continue;
                    }
                    if let Some(span) = t.span() {
                        out.push(span.start);
                    }
                    for (_, child) in t.iter() {
                        collect_starts(child, skip, out);
                    }
                }
            }
            _ => {}
        }
    }

    if path.is_empty() {
        return None;
    }
    let doc = toml_edit::Document::parse(text).ok()?;
    let target = lookup(doc.as_table(), path)?;
    if target.is_implicit() || target.is_dotted() {
        return None;
    }
    let begin = target.span()?.start;
    let mut others = Vec::new();
    for (_, child) in doc.as_table().iter() {
        collect_starts(child, target as *const toml_edit::Table, &mut others);
    }
    let end = others
        .into_iter()
        .filter(|&start| start > begin)
        .min()
        .unwrap_or(text.len());
    Some((begin, end))
}

/// Structural operation on a `[...]` dialogue/layout `decor` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorListOp {
    Add,
    Duplicate(usize),
    Remove(usize),
    MoveUp(usize),
    MoveDown(usize),
}

/// Curated starter kinds for adding a new decoration entry in `skin.toml`.
#[derive(Debug, Clone, PartialEq)]
pub enum DecorPresetKind {
    Image { path: String, size: [f32; 2] },
    Motif { motif: crate::MotifPreset },
    Text { text: String },
    Shape,
}

fn num_property(v: f32) -> Result<PropertyValue, FileError> {
    if !v.is_finite() {
        return Err(error("numeric value must be finite"));
    }
    if v.fract() == 0.0 && v >= -9_007_199_254_740_992.0 && v <= 9_007_199_254_740_992.0 {
        Ok(PropertyValue::Integer(v as i64))
    } else {
        Ok(PropertyValue::Float(f64::from(v)))
    }
}

fn resolve_decor_values(
    project: &PackageProject,
    target: &[String],
    inherited: Option<&toml::Table>,
    fallback_size: [f32; 2],
) -> (Vec<PropertyValue>, bool) {
    let mut path = target.to_vec();
    path.push("decor".into());
    let local = project
        .text(MANIFEST)
        .ok()
        .and_then(|t| parse_document(t).ok());
    if let Some(arr) = local
        .as_ref()
        .and_then(|t| value_at(t, &path))
        .or_else(|| inherited.and_then(|t| value_at(t, &path)))
        .and_then(PropertyValue::as_array)
    {
        return (arr.clone(), true);
    }
    let values = if target.first().map(String::as_str) == Some("dialogue") {
        let props = inherited
            .map(|p| super::authored_layout(p, fallback_size))
            .or_else(|| {
                local
                    .as_ref()
                    .map(|p| super::authored_layout(p, fallback_size))
            });
        props
            .as_ref()
            .and_then(|p| value_at(p, &["dialogue".into(), "decor".into()]))
            .and_then(PropertyValue::as_array)
            .cloned()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    (values, false)
}

fn write_decor_values(
    project: &mut PackageProject,
    target: &[String],
    values: Vec<PropertyValue>,
    inherited: Option<&toml::Table>,
) -> Result<(), FileError> {
    let mut path = target.to_vec();
    path.push("decor".into());
    set_declaration(
        project,
        MANIFEST,
        &path,
        Some(&literal(&PropertyValue::Array(values))),
        inherited,
        true,
    )
}

fn shape_decor_entry() -> toml::Table {
    let mut entry = toml::Table::new();
    entry.insert(
        "size".into(),
        PropertyValue::Array(vec![PropertyValue::Integer(48), PropertyValue::Integer(48)]),
    );
    entry.insert("color".into(), PropertyValue::String("#85a8ff".into()));
    entry.insert("radius".into(), PropertyValue::Integer(8));
    entry
}

/// Apply `op` to `<target>.decor` in `skin.toml`, returning `Ok(true)` if the
/// document changed or `Ok(false)` when an index was out of range.
pub fn apply_decor_list(
    project: &mut PackageProject,
    target: &[String],
    inherited: Option<&toml::Table>,
    fallback_size: [f32; 2],
    op: DecorListOp,
) -> Result<bool, FileError> {
    let (mut values, _) = resolve_decor_values(project, target, inherited, fallback_size);
    match op {
        DecorListOp::Add => values.push(PropertyValue::Table(shape_decor_entry())),
        DecorListOp::Duplicate(i) if i < values.len() => values.insert(i + 1, values[i].clone()),
        DecorListOp::Remove(i) if i < values.len() => {
            values.remove(i);
        }
        DecorListOp::MoveUp(i) if i + 1 < values.len() => values.swap(i, i + 1),
        DecorListOp::MoveDown(i) if i > 0 && i < values.len() => values.swap(i, i - 1),
        _ => return Ok(false),
    }
    write_decor_values(project, target, values, inherited)?;
    Ok(true)
}

/// Append a curated decoration preset (`Image`, `Motif`, `Text`, or `Shape`) to
/// `<target>.decor` in `skin.toml` and return the new entry's index.
pub fn add_decor_preset(
    project: &mut PackageProject,
    target: &[String],
    inherited: Option<&toml::Table>,
    fallback_size: [f32; 2],
    preset: DecorPresetKind,
) -> Result<usize, FileError> {
    if target.is_empty() || target.len() > 30 {
        return Err(error("select a decor target table"));
    }
    let (mut values, _) = resolve_decor_values(project, target, inherited, fallback_size);
    if values.len() >= crate::MAX_DECOR {
        return Err(error(format!("at most {} decorations", crate::MAX_DECOR)));
    }
    let entry = match preset {
        DecorPresetKind::Image { path, size } => {
            let clean = crate::clean_resource_path(&path)?;
            if !size.iter().all(|v| v.is_finite() && *v > 0.0 && *v <= 4096.0) {
                return Err(error("decor image size must be finite and within 1–4096"));
            }
            let mut t = toml::Table::new();
            t.insert("image".into(), PropertyValue::String(clean));
            t.insert("layer".into(), PropertyValue::String("above".into()));
            t.insert("anchor".into(), PropertyValue::String("top_left".into()));
            t.insert(
                "offset".into(),
                PropertyValue::Array(vec![PropertyValue::Integer(0), PropertyValue::Integer(0)]),
            );
            t.insert(
                "size".into(),
                PropertyValue::Array(vec![num_property(size[0])?, num_property(size[1])?]),
            );
            t
        }
        DecorPresetKind::Motif { motif } => {
            let motif_val = PropertyValue::try_from(motif).map_err(error)?;
            let mut t = toml::Table::new();
            t.insert("motif".into(), motif_val);
            t.insert("layer".into(), PropertyValue::String("above".into()));
            t.insert("anchor".into(), PropertyValue::String("top_left".into()));
            t.insert(
                "offset".into(),
                PropertyValue::Array(vec![PropertyValue::Integer(16), PropertyValue::Integer(16)]),
            );
            t.insert(
                "size".into(),
                PropertyValue::Array(vec![PropertyValue::Integer(32), PropertyValue::Integer(32)]),
            );
            t.insert("color".into(), PropertyValue::String("accent".into()));
            t
        }
        DecorPresetKind::Text { text } => {
            if text.chars().count() > 8 {
                return Err(error("decor text allows at most 8 characters"));
            }
            let mut t = toml::Table::new();
            t.insert("text".into(), PropertyValue::String(text));
            t.insert("text_color".into(), PropertyValue::String("accent".into()));
            t.insert("text_size".into(), PropertyValue::Integer(20));
            t.insert("layer".into(), PropertyValue::String("above".into()));
            t.insert("anchor".into(), PropertyValue::String("top_left".into()));
            t.insert(
                "offset".into(),
                PropertyValue::Array(vec![PropertyValue::Integer(0), PropertyValue::Integer(0)]),
            );
            t.insert(
                "size".into(),
                PropertyValue::Array(vec![PropertyValue::Integer(36), PropertyValue::Integer(36)]),
            );
            t
        }
        DecorPresetKind::Shape => {
            let mut t = shape_decor_entry();
            t.insert("layer".into(), PropertyValue::String("above".into()));
            t
        }
    };
    values.push(PropertyValue::Table(entry));
    let index = values.len() - 1;
    write_decor_values(project, target, values, inherited)?;
    Ok(index)
}

/// Set the paint `layer` (`above` or `below`) of decoration `index` under
/// `<target>.decor` in `skin.toml`, preserving existing comments and siblings.
/// Returns `Ok(false)` when `index` is out of range.
pub fn set_decor_layer(
    project: &mut PackageProject,
    target: &[String],
    index: usize,
    layer: crate::DecorLayer,
    inherited: Option<&toml::Table>,
    fallback_size: [f32; 2],
) -> Result<bool, FileError> {
    let (mut values, direct) = resolve_decor_values(project, target, inherited, fallback_size);
    if index >= values.len() {
        return Ok(false);
    }
    let layer_val = PropertyValue::try_from(layer).map_err(error)?;
    if direct {
        let mut path = target.to_vec();
        path.push("decor".into());
        path.push(index.to_string());
        path.push("layer".into());
        set_declaration(
            project,
            MANIFEST,
            &path,
            Some(&literal(&layer_val)),
            inherited,
            true,
        )?;
    } else {
        let entry = values[index]
            .as_table_mut()
            .ok_or_else(|| error("decor entry must be a table"))?;
        entry.insert("layer".into(), layer_val);
        write_decor_values(project, target, values, inherited)?;
    }
    Ok(true)
}

/// Recompute an element's `offset` so switching its [`crate::Anchor`] from
/// `from` to `to` preserves its exact visual position inside a box of
/// `box_size`.
pub fn anchor_offset_preserve_position(
    from: crate::Anchor,
    to: crate::Anchor,
    current_offset: [f32; 2],
    box_size: [f32; 2],
    elem_size: [f32; 2],
) -> [f32; 2] {
    let f_from = crate::anchor_frac(from);
    let f_to = crate::anchor_frac(to);
    [
        current_offset[0] + (f_from[0] - f_to[0]) * (box_size[0] - elem_size[0]),
        current_offset[1] + (f_from[1] - f_to[1]) * (box_size[1] - elem_size[1]),
    ]
}

/// Every declared pipeline in the skin, parsed one by one so a malformed
/// declaration shows its error instead of hiding the others.
pub fn pipelines(project: &PackageProject) -> Vec<(String, Result<PipelineSpec, String>)> {
    let Some(table) = project
        .text(MANIFEST)
        .ok()
        .and_then(|t| toml::from_str::<toml::Table>(t).ok())
    else {
        return Vec::new();
    };
    table
        .get("pipelines")
        .and_then(|p| p.as_table())
        .into_iter()
        .flatten()
        .map(|(name, spec)| {
            let spec = spec
                .clone()
                .try_into::<PipelineSpec>()
                .map_err(|e| e.message().trim().to_owned());
            (name.clone(), spec)
        })
        .collect()
}

/// Set `key` to `value`, keeping the comment and spacing the old value had.
pub(super) fn set_kept(table: &mut toml_edit::Table, key: &str, mut value: toml_edit::Value) {
    if let Some(old) = table.get(key).and_then(toml_edit::Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table[key] = toml_edit::Item::Value(value);
}

pub(super) fn manifest_doc_of_skin(
    project: &PackageProject,
) -> Result<toml_edit::DocumentMut, FileError> {
    project.text(MANIFEST)?.parse().map_err(error)
}

/// Find or create `[<parent>.<name>]`, preserving existing comments and keys.
pub(super) fn upsert_entry_table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    parent: &str,
    name: &str,
) -> Result<&'a mut toml_edit::Table, FileError> {
    if !doc.contains_key(parent) {
        let mut table = toml_edit::Table::new();
        table.set_implicit(true);
        doc[parent] = toml_edit::Item::Table(table);
    }
    let parent_table = doc[parent]
        .as_table_mut()
        .ok_or_else(|| error(format!("`{parent}` must be a table")))?;
    if !parent_table.contains_key(name) {
        parent_table.insert(name, toml_edit::Item::Table(toml_edit::Table::new()));
    } else if let Some(inline) = parent_table
        .get(name)
        .and_then(toml_edit::Item::as_value)
        .and_then(toml_edit::Value::as_inline_table)
        .cloned()
    {
        parent_table.insert(name, toml_edit::Item::Table(inline.into_table()));
    }
    parent_table
        .get_mut(name)
        .and_then(toml_edit::Item::as_table_mut)
        .ok_or_else(|| error(format!("`{parent}.{name}` must be a table")))
}

/// The `[<parent>.<name>]` tables: `previous` is renamed to (or replaced by)
/// `name`, keeping the comments inside it, or removed when `name` is `None`.
/// Returns the table to fill in.
fn entry_table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    parent: &str,
    previous: Option<&str>,
    name: Option<&str>,
) -> Result<Option<&'a mut toml_edit::Table>, FileError> {
    if !doc.contains_key(parent) {
        let mut table = toml_edit::Table::new();
        table.set_implicit(true);
        doc[parent] = toml_edit::Item::Table(table);
    }
    let parent_table = doc[parent]
        .as_table_mut()
        .ok_or_else(|| error(format!("`{parent}` must be a table")))?;
    let mut kept = previous.and_then(|p| parent_table.remove(p));
    let Some(name) = name else {
        if kept.is_none() {
            return Err(error(format!(
                "{parent}.{} does not exist",
                previous.unwrap_or("")
            )));
        }
        if parent_table.is_empty() {
            doc.remove(parent);
        }
        return Ok(None);
    };
    let parent_table = doc[parent]
        .as_table_mut()
        .ok_or_else(|| error(format!("`{parent}` must be a table")))?;
    if previous != Some(name) && parent_table.contains_key(name) {
        return Err(error(format!("{parent}.{name} already exists")));
    }
    let item = match kept.take() {
        Some(toml_edit::Item::Table(t)) => toml_edit::Item::Table(t),
        // An inline declaration becomes a table of its own.
        Some(toml_edit::Item::Value(toml_edit::Value::InlineTable(t))) => {
            toml_edit::Item::Table(t.into_table())
        }
        _ => toml_edit::Item::Table(toml_edit::Table::new()),
    };
    parent_table.insert(name, item);
    Ok(parent_table
        .get_mut(name)
        .and_then(toml_edit::Item::as_table_mut))
}

fn json_to_toml(value: &serde_json::Value) -> Option<toml_edit::Value> {
    Some(match value {
        serde_json::Value::Bool(b) => (*b).into(),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64()?.into(),
        },
        serde_json::Value::String(s) => s.as_str().into(),
        serde_json::Value::Array(items) => {
            toml_edit::Value::Array(items.iter().map(json_to_toml).collect::<Option<_>>()?)
        }
        serde_json::Value::Object(map) => {
            let mut table = toml_edit::InlineTable::new();
            for (k, v) in map {
                table.insert(k, json_to_toml(v)?);
            }
            toml_edit::Value::InlineTable(table)
        }
        serde_json::Value::Null => return None,
    })
}

/// Add, change, rename or (with `entry` = `None`) remove a `[data.<id>]`
/// declaration in `package.toml`, keeping comments and every other key. A
/// rename follows into `[lua] reads`. The project is unchanged unless the
/// result parses strictly and the declared file is part of the package.
pub fn apply_data(
    project: &mut PackageProject,
    previous: Option<&str>,
    entry: Option<(&str, &DataSpec)>,
) -> Result<(), FileError> {
    let mut doc = manifest_doc(project)?;
    if let Some((id, spec)) = entry {
        spec.validate(id).map_err(error)?;
        if spec.path.starts_with("dependencies/")
            || [PACKAGE_MANIFEST, INTEGRITY_FILE].contains(&spec.path.as_str())
            || !project.files.contains_key(&clean_path(&spec.path)?)
        {
            return Err(error(format!(
                "data.{id}: {} is not a file of this package",
                spec.path
            )));
        }
    }
    let name = entry.map(|(id, _)| id);
    if let Some(table) = entry_table(&mut doc, "data", previous, name)? {
        let (_, spec) = entry.expect("a table is only returned for an entry");
        set_kept(table, "path", spec.path.as_str().into());
        set_kept(table, "format", spec.format.name().into());
        set_kept(
            table,
            "format_version",
            i64::from(spec.format_version).into(),
        );
        set_kept(table, "source", spec.source.as_str().into());
        set_kept(table, "license", spec.license.as_str().into());
        match &spec.constraints {
            Some(c) => {
                let value = serde_json::to_value(c)
                    .ok()
                    .and_then(|v| json_to_toml(&v))
                    .ok_or_else(|| error("invalid constraints"))?;
                set_kept(table, "constraints", value);
            }
            None => {
                table.remove("constraints");
            }
        }
    }
    if let (Some(previous), Some(name)) = (previous, name)
        && previous != name
        && let Some(reads) = doc
            .get_mut("lua")
            .and_then(|l| l.get_mut("reads"))
            .and_then(toml_edit::Item::as_array_mut)
    {
        for read in reads.iter_mut() {
            if read.as_str() == Some(previous) {
                let decor = read.decor().clone();
                *read = name.into();
                *read.decor_mut() = decor;
            }
        }
    }
    write_manifest(project, &doc)
}

/// Pipeline errors of a `skin.toml` text, checked against the registered
/// processors with the skin's own materials (inherited ones are not seen).
fn pipeline_errors(text: &str) -> Result<BTreeSet<(String, String)>, FileError> {
    let table: toml::Table = toml::from_str(text).map_err(|e| error(e.message().trim()))?;
    let pipelines = match table.get("pipelines") {
        Some(p) => p
            .clone()
            .try_into()
            .map_err(|e: toml::de::Error| error(format!("pipelines: {}", e.message().trim())))?,
        None => BTreeMap::new(),
    };
    let skin = crate::Skin {
        pipelines,
        materials: table
            .get("materials")
            .cloned()
            .and_then(|m| m.try_into().ok())
            .unwrap_or_default(),
        ..Default::default()
    };
    Ok(crate::pipeline::validate(&skin, crate::PROCESSORS)
        .into_iter()
        .filter(|d| d.severity == crate::Severity::Error)
        .map(|d| (d.field, d.message))
        .collect())
}

/// Add, change, rename or (with `entry` = `None`) remove a
/// `[pipelines.<name>]` declaration in `skin.toml`, keeping comments and
/// every other key. The project is unchanged when the edit adds a pipeline
/// error (unknown processor, unbound or mistyped input, cycle, a material
/// losing its source) or names data this package does not declare.
pub fn apply_pipeline(
    project: &mut PackageProject,
    previous: Option<&str>,
    entry: Option<(&str, &PipelineSpec)>,
) -> Result<(), FileError> {
    let before = project.text(MANIFEST)?.to_owned();
    let mut doc = before.parse::<toml_edit::DocumentMut>().map_err(error)?;
    if let Some((name, spec)) = entry {
        let declared = project.manifest().map(|m| m.data).unwrap_or_default();
        let signature = crate::processor(&spec.processor, spec.version);
        for (input, source) in &spec.inputs {
            let Some(reference) = &source.data else {
                continue;
            };
            let (package, id) = crate::data::split_reference(reference).map_err(error)?;
            let expected = signature
                .and_then(|s| s.inputs.iter().find(|(n, _)| n == input))
                .map(|(_, t)| *t);
            match (package, declared.get(id), expected) {
                (Some(_), _, _) => {}
                (None, None, _) => {
                    return Err(error(format!(
                        "pipelines.{name}.inputs.{input}: undeclared data `{id}`"
                    )));
                }
                (None, Some(data), Some(crate::PortType::Data { format, version }))
                    if (data.format, data.format_version) != (format, version) =>
                {
                    return Err(error(format!(
                        "pipelines.{name}.inputs.{input}: `{id}` is {} v{}, expected {} v{version}",
                        data.format.name(),
                        data.format_version,
                        format.name()
                    )));
                }
                _ => {}
            }
        }
    }
    if let Some(table) = entry_table(&mut doc, "pipelines", previous, entry.map(|(n, _)| n))? {
        let (_, spec) = entry.expect("a table is only returned for an entry");
        set_kept(table, "processor", spec.processor.as_str().into());
        set_kept(table, "version", i64::from(spec.version).into());
        let mut inputs = toml_edit::InlineTable::new();
        for (input, source) in &spec.inputs {
            let mut port = toml_edit::InlineTable::new();
            for (key, value) in [
                ("data", &source.data),
                ("pipeline", &source.pipeline),
                ("output", &source.output),
            ] {
                if let Some(value) = value {
                    port.insert(key, value.as_str().into());
                }
            }
            inputs.insert(input, toml_edit::Value::InlineTable(port));
        }
        let mut params = toml_edit::InlineTable::new();
        for (param, value) in &spec.params {
            params.insert(param, f64::from(*value).into());
        }
        for (key, value) in [("inputs", inputs), ("params", params)] {
            if value.is_empty() {
                table.remove(key);
            } else {
                set_kept(table, key, toml_edit::Value::InlineTable(value));
            }
        }
    }
    let text = doc.to_string();
    let old = pipeline_errors(&before).unwrap_or_default();
    let added: Vec<String> = pipeline_errors(&text)?
        .difference(&old)
        .map(|(field, message)| format!("{field}: {message}"))
        .collect();
    if !added.is_empty() {
        return Err(error(added.join("; ")));
    }
    let mut next = project.clone();
    next.set(MANIFEST, text.into_bytes())?;
    *project = next;
    Ok(())
}

fn param_value_to_edit(value: &ParamValue, whole: bool) -> Result<toml_edit::Value, FileError> {
    Ok(match value {
        ParamValue::Bool(b) => (*b).into(),
        ParamValue::Number(n) => {
            if !n.is_finite() {
                return Err(error("param number must be finite"));
            }
            if whole
                && n.fract() == 0.0
                && *n >= i64::MIN as f64
                && *n <= i64::MAX as f64
            {
                (*n as i64).into()
            } else {
                (*n).into()
            }
        }
        ParamValue::Text(s) => s.as_str().into(),
    })
}

fn f64_to_edit(n: f64) -> Result<toml_edit::Value, FileError> {
    if !n.is_finite() {
        return Err(error("numeric value must be finite"));
    }
    if n.fract() == 0.0 && n >= -9_007_199_254_740_992.0 && n <= 9_007_199_254_740_992.0 {
        Ok((n as i64).into())
    } else {
        Ok(n.into())
    }
}

fn localized_inline_table(map: &crate::Localized) -> toml_edit::InlineTable {
    let mut t = toml_edit::InlineTable::new();
    for (k, v) in map {
        t.insert(k, v.as_str().into());
    }
    t
}

fn validate_param_spec(id: &str, spec: &crate::ParamSpec) -> Result<bool, FileError> {
    if !nanatype_model::valid_param_id(id) {
        return Err(error(
            "param id must be 1–32 characters of a-z, 0-9 or `_`",
        ));
    }
    match spec.kind {
        crate::ParamType::Number => {
            let (Some(min), Some(max)) = (spec.min, spec.max) else {
                return Err(error("a number param needs `min` and `max`"));
            };
            if !min.is_finite() || !max.is_finite() || min >= max {
                return Err(error("`min` must be finite and below `max`"));
            }
            if let Some(step) = spec.step
                && (!step.is_finite() || step <= 0.0 || step > max - min)
            {
                return Err(error("`step` must be above 0 and at most max − min"));
            }
        }
        crate::ParamType::Enum => {
            if spec.options.is_empty() || spec.options.len() > 16 {
                return Err(error("enum param requires 1–16 options"));
            }
            for (i, option) in spec.options.iter().enumerate() {
                if !nanatype_model::valid_param_id(&option.id) {
                    return Err(error(
                        "option id must be 1–32 characters of a-z, 0-9 or `_`",
                    ));
                }
                if spec.options[..i].iter().any(|o| o.id == option.id) {
                    return Err(error(format!("duplicate option `{}`", option.id)));
                }
            }
        }
        crate::ParamType::Text => {
            if let Some(n) = spec.max_len
                && !(1..=crate::params::MAX_TEXT_GRAPHEMES).contains(&n)
            {
                return Err(error(format!(
                    "max_len must be 1–{}",
                    crate::params::MAX_TEXT_GRAPHEMES
                )));
            }
        }
        crate::ParamType::Color | crate::ParamType::Bool => {}
    }
    let default = spec
        .default
        .as_ref()
        .ok_or_else(|| error("param default is required"))?;
    let resolved = spec.coerce(default).map_err(error)?;
    if let crate::Resolved::Number(d) = resolved
        && let (Some(step), Some(min)) = (spec.step, spec.min)
    {
        let k = (f64::from(d) - min) / step;
        if (k - k.round()).abs() > 1e-4 {
            return Err(error("default is not on the `step` grid"));
        }
    }
    let whole = spec.kind == crate::ParamType::Number
        && [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
            .iter()
            .flatten()
            .all(|v| v.fract() == 0.0);
    Ok(whole)
}

/// Declare or update `[params.<id>]` in `skin.toml`, preserving existing
/// comments and surrounding keys.
pub fn apply_param(
    project: &mut PackageProject,
    id: &str,
    spec: &crate::ParamSpec,
) -> Result<(), FileError> {
    let whole = validate_param_spec(id, spec)?;
    let mut doc = manifest_doc_of_skin(project)?;
    let existing_count = doc
        .get("params")
        .and_then(Item::as_table_like)
        .map(|t| t.len())
        .unwrap_or(0);
    let already_exists = doc
        .get("params")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.contains_key(id));
    if !already_exists && existing_count >= crate::MAX_PARAMS {
        return Err(error(format!("at most {} params", crate::MAX_PARAMS)));
    }

    let table = upsert_entry_table(&mut doc, "params", id)?;
    let kind_str = match spec.kind {
        crate::ParamType::Number => "number",
        crate::ParamType::Color => "color",
        crate::ParamType::Bool => "bool",
        crate::ParamType::Enum => "enum",
        crate::ParamType::Text => "text",
    };
    set_kept(table, "type", kind_str.into());
    if let Some(default) = &spec.default {
        set_kept(table, "default", param_value_to_edit(default, whole)?);
    }
    for (key, map) in [("name", &spec.name), ("description", &spec.description)] {
        if map.is_empty() {
            table.remove(key);
        } else {
            set_kept(table, key, Value::InlineTable(localized_inline_table(map)));
        }
    }
    match &spec.group {
        Some(g) if !g.is_empty() => set_kept(table, "group", g.as_str().into()),
        _ => {
            table.remove("group");
        }
    }
    match spec.order {
        Some(o) => set_kept(table, "order", i64::from(o).into()),
        None => {
            table.remove("order");
        }
    }
    for (key, val) in [("min", spec.min), ("max", spec.max), ("step", spec.step)] {
        match val {
            Some(v) => set_kept(table, key, f64_to_edit(v)?),
            None => {
                table.remove(key);
            }
        }
    }
    match &spec.unit {
        Some(u) if !u.is_empty() => set_kept(table, "unit", u.as_str().into()),
        _ => {
            table.remove("unit");
        }
    }
    match spec.alpha {
        Some(a) => set_kept(table, "alpha", a.into()),
        None => {
            table.remove("alpha");
        }
    }
    if spec.options.is_empty() {
        table.remove("options");
    } else {
        let mut opts = toml_edit::Array::new();
        for option in &spec.options {
            let mut item = toml_edit::InlineTable::new();
            item.insert("id", option.id.as_str().into());
            if !option.name.is_empty() {
                item.insert("name", Value::InlineTable(localized_inline_table(&option.name)));
            }
            opts.push(Value::InlineTable(item));
        }
        set_kept(table, "options", Value::Array(opts));
    }
    match spec.max_len {
        Some(n) => set_kept(table, "max_len", i64::from(n).into()),
        None => {
            table.remove("max_len");
        }
    }
    match spec.allow_empty {
        Some(b) => set_kept(table, "allow_empty", b.into()),
        None => {
            table.remove("allow_empty");
        }
    }

    let mut next = project.clone();
    next.set(MANIFEST, doc.to_string().into_bytes())?;
    *project = next;
    Ok(())
}

/// Declare or update `[presets.<id>]` in `skin.toml` with localized `name_map`
/// and parameter `values`, preserving existing comments and any existing `order`.
pub fn apply_preset(
    project: &mut PackageProject,
    id: &str,
    name_map: &crate::Localized,
    values: &BTreeMap<String, ParamValue>,
) -> Result<(), FileError> {
    if !nanatype_model::valid_param_id(id) {
        return Err(error(
            "preset id must be 1–32 characters of a-z, 0-9 or `_`",
        ));
    }
    let skin_text = project.text(MANIFEST)?;
    let local_table = parse_document(skin_text)?;
    let local_params: BTreeMap<String, crate::ParamSpec> = local_table
        .get("params")
        .cloned()
        .and_then(|v| v.try_into().ok())
        .unwrap_or_default();

    let mut values_inline = toml_edit::InlineTable::new();
    for (key, value) in values {
        if !nanatype_model::valid_param_id(key) {
            return Err(error(format!("invalid param id `{key}` in preset")));
        }
        if let ParamValue::Number(n) = value
            && !n.is_finite()
        {
            return Err(error(format!("preset value `{key}` must be finite")));
        }
        let whole = if let Some(spec) = local_params.get(key) {
            spec.coerce(value)
                .map_err(|e| error(format!("presets.{id}.values.{key}: {e}")))?;
            spec.kind == crate::ParamType::Number
                && [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
                    .iter()
                    .flatten()
                    .all(|v| v.fract() == 0.0)
        } else {
            false
        };
        values_inline.insert(key, param_value_to_edit(value, whole)?);
    }

    let mut doc = manifest_doc_of_skin(project)?;
    let existing_count = doc
        .get("presets")
        .and_then(Item::as_table_like)
        .map(|t| t.len())
        .unwrap_or(0);
    let already_exists = doc
        .get("presets")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.contains_key(id));
    if !already_exists && existing_count >= 32 {
        return Err(error("at most 32 presets"));
    }

    let table = upsert_entry_table(&mut doc, "presets", id)?;
    if name_map.is_empty() {
        table.remove("name");
    } else {
        set_kept(
            table,
            "name",
            Value::InlineTable(localized_inline_table(name_map)),
        );
    }
    set_kept(table, "values", Value::InlineTable(values_inline));

    let mut next = project.clone();
    next.set(MANIFEST, doc.to_string().into_bytes())?;
    *project = next;
    Ok(())
}

fn param_default_property(
    id: &str,
    local: &toml::Table,
    inherited: Option<&toml::Table>,
) -> Option<PropertyValue> {
    let spec_val = local
        .get("params")
        .and_then(PropertyValue::as_table)
        .and_then(|t| t.get(id))
        .or_else(|| {
            inherited
                .and_then(|t| t.get("params"))
                .and_then(PropertyValue::as_table)
                .and_then(|t| t.get(id))
        })?;
    let spec: crate::ParamSpec = spec_val.clone().try_into().ok()?;
    let default = spec.default.as_ref()?;
    let resolved = spec.coerce(default).ok()?;
    let whole = spec.kind == crate::ParamType::Number
        && [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
            .iter()
            .flatten()
            .all(|v| v.fract() == 0.0);
    Some(match resolved {
        crate::Resolved::Number(v) if whole => PropertyValue::Integer(v.round() as i64),
        crate::Resolved::Number(v) => PropertyValue::Float(f64::from(v)),
        crate::Resolved::Bool(b) => PropertyValue::Boolean(b),
        crate::Resolved::Color(c) => PropertyValue::String(c.to_hex()),
        crate::Resolved::Enum { id, .. } | crate::Resolved::Text(id) => PropertyValue::String(id),
    })
}

fn resolve_param_placeholders(
    value: &PropertyValue,
    local: &toml::Table,
    inherited: Option<&toml::Table>,
) -> Result<(PropertyValue, bool), FileError> {
    match value {
        PropertyValue::Table(t)
            if t.len() == 1 && t.get("param").and_then(PropertyValue::as_str).is_some() =>
        {
            let id = t["param"].as_str().unwrap();
            let resolved = param_default_property(id, local, inherited)
                .ok_or_else(|| error(format!("param `{id}` has no valid declared default")))?;
            Ok((resolved, true))
        }
        PropertyValue::Array(items) => {
            let mut changed = false;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let (next, c) = resolve_param_placeholders(item, local, inherited)?;
                changed |= c;
                out.push(next);
            }
            Ok((PropertyValue::Array(out), changed))
        }
        PropertyValue::Table(map) => {
            let mut changed = false;
            let mut out = toml::Table::new();
            for (k, v) in map {
                let (next, c) = resolve_param_placeholders(v, local, inherited)?;
                changed |= c;
                out.insert(k.clone(), next);
            }
            Ok((PropertyValue::Table(out), changed))
        }
        other => Ok((other.clone(), false)),
    }
}

/// Replace any `{ param = "<id>" }` binding at `path` in `file` with the
/// parameter's resolved literal default value, preserving comments and never
/// leaving a `{ param = ... }` placeholder behind.
pub fn unbind_declaration(
    project: &mut PackageProject,
    file: &str,
    path: &[String],
    inherited: Option<&toml::Table>,
) -> Result<(), FileError> {
    if path.is_empty() || path.len() > 32 {
        return Err(error("select a declaration field"));
    }
    let text = project.text(file)?;
    let local = parse_document(text)?;
    let local_val = value_at(&local, path);
    let inherited_val = inherited.and_then(|t| value_at(t, path));
    let Some(current) = local_val.or(inherited_val) else {
        return Ok(());
    };
    if !bound_at(&local, path) && !inherited.is_some_and(|t| bound_at(t, path)) {
        return Ok(());
    }
    match resolve_param_placeholders(current, &local, inherited) {
        Ok((resolved, true)) => set_declaration(
            project,
            file,
            path,
            Some(&literal(&resolved)),
            inherited,
            true,
        ),
        Ok((_, false)) => Ok(()),
        Err(err) => {
            if let Some(fallback) = inherited_val
                && !inherited.is_some_and(|t| bound_at(t, path))
            {
                let mut found = BTreeMap::new();
                bindings(fallback, &mut found);
                if found.is_empty() {
                    return set_declaration(project, file, path, None, inherited, true);
                }
            }
            Err(err)
        }
    }
}
