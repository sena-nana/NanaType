//! Standard Vue 3 Single-File Component (SFC) splitter with source-mapped diagnostics.

use nanatype_pkg::{DiagnosticTarget, SkinDiagnostic};

/// Byte-offset-to-1-based `(line, column)` lookup table for one source file.
#[derive(Debug, Clone)]
pub struct SourceMap {
    file: String,
    line_starts: Vec<usize>,
}

impl SourceMap {
    pub fn new(file: impl Into<String>, source: &str) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Self {
            file: file.into(),
            line_starts,
        }
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    /// 1-based `(line, column)` for `byte_offset` in `source`.
    pub fn line_col(&self, source: &str, byte_offset: usize) -> (usize, usize) {
        let clamped = byte_offset.min(source.len());
        let line_idx = match self.line_starts.binary_search(&clamped) {
            Ok(idx) => idx,
            Err(idx) => idx.saturating_sub(1),
        };
        let line_start = self.line_starts[line_idx];
        let col = source[line_start..clamped].chars().count() + 1;
        (line_idx + 1, col)
    }

    pub fn target(&self, source: &str, byte_offset: usize) -> DiagnosticTarget {
        let (line, column) = self.line_col(source, byte_offset);
        DiagnosticTarget::Source {
            file: self.file.clone(),
            line,
            column,
        }
    }

    pub fn error(
        &self,
        source: &str,
        byte_offset: usize,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> SkinDiagnostic {
        SkinDiagnostic::error(field, message).with_target(self.target(source, byte_offset))
    }

    pub fn warning(
        &self,
        source: &str,
        byte_offset: usize,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> SkinDiagnostic {
        SkinDiagnostic::warning(field, message).with_target(self.target(source, byte_offset))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfcAttr {
    pub name: String,
    pub value: Option<String>,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfcBlock {
    pub tag: String,
    pub attrs: Vec<SfcAttr>,
    pub content: String,
    /// Byte offset of `content` inside the original SFC source.
    pub content_offset: usize,
    /// Byte offset of the opening `<tag ...>` inside the original SFC source.
    pub tag_offset: usize,
}

impl SfcBlock {
    pub fn has_attr(&self, name: &str) -> bool {
        self.attrs.iter().any(|a| a.name == name)
    }

    pub fn attr(&self, name: &str) -> Option<&SfcAttr> {
        self.attrs.iter().find(|a| a.name == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfcDocument {
    pub template: SfcBlock,
    pub script: Option<SfcBlock>,
    pub style: Option<SfcBlock>,
}

/// Byte span and attributes of the first top-level `<script ...>` block in an SFC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptBlockSpan {
    pub tag_start: usize,
    pub open_end: usize,
    pub content_end: usize,
    pub attrs: Vec<SfcAttr>,
}

/// Locate the top-level `<script ...>` block without rejecting `lang="ts"`.
pub(crate) fn find_script_block(source: &str) -> Result<Option<ScriptBlockSpan>, String> {
    let bytes = source.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        if source[pos..].starts_with("<!--") {
            let rel = source[pos + 4..]
                .find("-->")
                .ok_or_else(|| "unclosed HTML comment".to_owned())?;
            pos = pos + 4 + rel + 3;
            continue;
        }
        if bytes[pos] != b'<' {
            return Err("unexpected text outside top-level SFC blocks".to_owned());
        }
        let tag_start = pos;
        let (tag, attrs, open_end, self_closing) =
            parse_open_tag(source, pos).ok_or_else(|| "malformed top-level SFC tag".to_owned())?;
        if self_closing {
            pos = open_end;
            continue;
        }
        match tag.as_str() {
            "template" => {
                let (_, next_pos) = find_matching_template_close(source, open_end)
                    .ok_or_else(|| "unclosed `<template>` block".to_owned())?;
                pos = next_pos;
            }
            "script" => {
                let (content_end, _) = find_raw_block_close(source, open_end, "script", true)
                    .ok_or_else(|| "unclosed `<script>` block".to_owned())?;
                return Ok(Some(ScriptBlockSpan {
                    tag_start,
                    open_end,
                    content_end,
                    attrs,
                }));
            }
            "style" => {
                let (_, next_pos) = find_raw_block_close(source, open_end, "style", false)
                    .ok_or_else(|| "unclosed `<style>` block".to_owned())?;
                pos = next_pos;
            }
            _ => {
                pos = open_end;
            }
        }
    }
    Ok(None)
}

/// Split a Vue 3 SFC into `<template>`, `<script setup>`, and `<style scoped>`.
///
/// Rejects untranspiled TypeScript (`lang="ts"` / `lang="tsx"` / `lang="typescript"`),
/// non-`setup` scripts, non-`scoped` styles, duplicate blocks, and unclosed tags.
pub fn parse_sfc(
    file: &str,
    source: &str,
) -> Result<(SfcDocument, SourceMap), Vec<SkinDiagnostic>> {
    let map = SourceMap::new(file, source);
    let mut diags = Vec::new();

    let mut template: Option<SfcBlock> = None;
    let mut script: Option<SfcBlock> = None;
    let mut style: Option<SfcBlock> = None;

    let mut pos = 0usize;
    let bytes = source.as_bytes();

    while pos < bytes.len() {
        // Skip whitespace
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        // Skip HTML comments
        if source[pos..].starts_with("<!--") {
            match source[pos + 4..].find("-->") {
                Some(rel) => {
                    pos = pos + 4 + rel + 3;
                    continue;
                }
                None => {
                    diags.push(map.error(source, pos, "sfc", "unclosed HTML comment"));
                    break;
                }
            }
        }
        if bytes[pos] != b'<' {
            diags.push(map.error(
                source,
                pos,
                "sfc",
                "unexpected text outside top-level SFC `<template>`, `<script>`, or `<style>` blocks",
            ));
            break;
        }

        let tag_offset = pos;
        let Some((tag, attrs, open_end, self_closing)) = parse_open_tag(source, pos) else {
            diags.push(map.error(source, pos, "sfc", "malformed top-level SFC tag"));
            break;
        };

        if self_closing {
            diags.push(map.error(
                source,
                tag_offset,
                tag.as_str(),
                format!("top-level SFC block `<{tag}>` cannot be self-closing"),
            ));
            pos = open_end;
            continue;
        }

        let (content_end, next_pos) = match tag.as_str() {
            "template" => match find_matching_template_close(source, open_end) {
                Some(pair) => pair,
                None => {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "template",
                        "unclosed `<template>` block",
                    ));
                    break;
                }
            },
            "script" => match find_raw_block_close(source, open_end, "script", true) {
                Some(pair) => pair,
                None => {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "script",
                        "unclosed `<script>` block",
                    ));
                    break;
                }
            },
            "style" => match find_raw_block_close(source, open_end, "style", false) {
                Some(pair) => pair,
                None => {
                    diags.push(map.error(source, tag_offset, "style", "unclosed `<style>` block"));
                    break;
                }
            },
            other => {
                diags.push(map.error(
                    source,
                    tag_offset,
                    "sfc",
                    format!(
                        "unsupported top-level SFC block `<{other}>`; only `<template>`, `<script setup>`, and `<style scoped>` are allowed"
                    ),
                ));
                pos = open_end;
                continue;
            }
        };

        let block = SfcBlock {
            tag: tag.clone(),
            attrs,
            content: source[open_end..content_end].to_owned(),
            content_offset: open_end,
            tag_offset,
        };

        match tag.as_str() {
            "template" => {
                if template.is_some() {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "template",
                        "duplicate `<template>` block; at most one `<template>` is allowed",
                    ));
                } else {
                    template = Some(block);
                }
            }
            "script" => {
                if let Some(lang_attr) = block.attr("lang")
                    && let Some(lang) = lang_attr.value.as_deref()
                {
                    let lower = lang.trim().to_ascii_lowercase();
                    if matches!(lower.as_str(), "ts" | "tsx" | "typescript") {
                        diags.push(map.error(
                            source,
                            lang_attr.offset,
                            "script.lang",
                            "untranspiled TypeScript (`lang=\"ts\"`) is not supported at runtime; strip TypeScript types before exporting .ntpkg",
                        ));
                    } else if !matches!(lower.as_str(), "js" | "javascript") {
                        diags.push(map.error(
                            source,
                            lang_attr.offset,
                            "script.lang",
                            format!("unsupported script language `{lang}`; expected JavaScript"),
                        ));
                    }
                }
                if !block.has_attr("setup") {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "script",
                        "only `<script setup>` is supported in NanaType SFCs",
                    ));
                }
                if script.is_some() {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "script",
                        "duplicate `<script>` block; at most one `<script setup>` is allowed",
                    ));
                } else {
                    script = Some(block);
                }
            }
            "style" => {
                if !block.has_attr("scoped") {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "style",
                        "`<style>` must include the `scoped` attribute (`<style scoped>`)",
                    ));
                }
                if let Some(lang_attr) = block.attr("lang")
                    && let Some(lang) = lang_attr.value.as_deref()
                    && !lang.trim().eq_ignore_ascii_case("css")
                {
                    diags.push(map.error(
                        source,
                        lang_attr.offset,
                        "style.lang",
                        format!("unsupported style preprocessor `{lang}`; only plain scoped CSS is supported"),
                    ));
                }
                if style.is_some() {
                    diags.push(map.error(
                        source,
                        tag_offset,
                        "style",
                        "duplicate `<style>` block; at most one `<style scoped>` is allowed",
                    ));
                } else {
                    style = Some(block);
                }
            }
            _ => unreachable!(),
        }

        pos = next_pos;
    }

    if template.is_none() && !diags.iter().any(|d| d.field == "template") {
        diags.push(map.error(source, 0, "template", "missing required `<template>` block"));
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    Ok((
        SfcDocument {
            template: template.expect("checked above"),
            script,
            style,
        },
        map,
    ))
}

/// Parsed opening tag: `(tag, attrs, next_byte, self_closing)` with
/// `(name, value, attr_offset, value_offset)` tuples shifted by `base`.
pub(crate) type ScannedOpenTag = (
    String,
    Vec<(String, Option<String>, usize, usize)>,
    usize,
    bool,
);

pub(crate) fn scan_open_tag(source: &str, start: usize, base: usize) -> Option<ScannedOpenTag> {
    let bytes = source.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }
    let mut i = start + 1;
    if i >= bytes.len() || bytes[i] == b'/' || bytes[i] == b'!' {
        return None;
    }
    let name_start = i;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
    {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let tag = source[name_start..i].to_owned();
    let mut attrs = Vec::new();

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'>' {
            return Some((tag, attrs, i + 1, false));
        }
        if source[i..].starts_with("/>") {
            return Some((tag, attrs, i + 2, true));
        }
        let attr_offset = base + i;
        let attr_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && !source[i..].starts_with("/>")
        {
            i += 1;
        }
        if i == attr_start {
            return None;
        }
        let name = source[attr_start..i].to_owned();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let (value, value_offset) = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                let val_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return None;
                }
                let val = source[val_start..i].to_owned();
                i += 1;
                (Some(val), base + val_start)
            } else {
                let val_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                (Some(source[val_start..i].to_owned()), base + val_start)
            }
        } else {
            (None, attr_offset)
        };
        attrs.push((name, value, attr_offset, value_offset));
    }
}

fn parse_open_tag(source: &str, start: usize) -> Option<(String, Vec<SfcAttr>, usize, bool)> {
    let (tag, raw_attrs, next, self_closing) = scan_open_tag(source, start, 0)?;
    let attrs = raw_attrs
        .into_iter()
        .map(|(name, value, offset, _)| SfcAttr {
            name,
            value,
            offset,
        })
        .collect();
    Some((tag, attrs, next, self_closing))
}

/// Find the matching `</template>` taking nested `<template ...>` tags into account.
fn find_matching_template_close(source: &str, open_end: usize) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut depth = 1usize;
    let mut i = open_end;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            let rel = source[i + 4..].find("-->")?;
            i = i + 4 + rel + 3;
            continue;
        }
        if source[i..].starts_with("</template") {
            let after_name = i + "</template".len();
            if after_name < bytes.len()
                && (bytes[after_name].is_ascii_whitespace() || bytes[after_name] == b'>')
            {
                let mut end = after_name;
                while end < bytes.len() && bytes[end].is_ascii_whitespace() {
                    end += 1;
                }
                if end < bytes.len() && bytes[end] == b'>' {
                    depth -= 1;
                    if depth == 0 {
                        return Some((i, end + 1));
                    }
                    i = end + 1;
                    continue;
                }
            }
        } else if source[i..].starts_with("<template") {
            let after_name = i + "<template".len();
            if after_name < bytes.len()
                && (bytes[after_name].is_ascii_whitespace()
                    || bytes[after_name] == b'>'
                    || source[after_name..].starts_with("/>"))
                && let Some((_, _, tag_end, self_closing)) = parse_open_tag(source, i)
            {
                if !self_closing {
                    depth += 1;
                }
                i = tag_end;
                continue;
            }
        }
        // Skip any other tag cleanly so quoted `>` or `<template` inside attributes isn't misread
        if let Some((_, _, tag_end, _)) = parse_open_tag(source, i) {
            i = tag_end;
        } else {
            i += 1;
        }
    }
    None
}

/// Find closing `</script>` or `</style>`, skipping comments, strings, JS template
/// literals (`${...}`), and JS regex literals (`/pattern/`).
fn find_raw_block_close(
    source: &str,
    open_end: usize,
    tag_name: &str,
    js_strings: bool,
) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let close_prefix = format!("</{tag_name}");
    let mut i = open_end;
    let mut can_start_regex = true;
    // Stack of open `${...}` brace depths inside template literals.
    let mut template_braces: Vec<usize> = Vec::new();

    while i < bytes.len() {
        if js_strings && bytes[i..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            if let Some(rel) = source[i + 2..].find("*/") {
                i = i + 2 + rel + 2;
                continue;
            }
            return None;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            can_start_regex = false;
            continue;
        }
        if js_strings && bytes[i] == b'`' {
            i = scan_template_literal_segment(source, i + 1, &mut template_braces)?;
            if template_braces.is_empty() {
                can_start_regex = false;
            } else {
                // Inside `${...}`, expression expects a primary token (regex allowed).
                can_start_regex = true;
            }
            continue;
        }
        if js_strings
            && bytes[i] == b'/'
            && can_start_regex
            && !bytes[i..].starts_with(b"//")
            && !bytes[i..].starts_with(b"/*")
        {
            i = scan_regex_literal(source, i + 1);
            can_start_regex = false;
            continue;
        }
        if bytes[i] == b'<' && source[i..].starts_with(&close_prefix) {
            let after_name = i + close_prefix.len();
            if after_name < bytes.len()
                && (bytes[after_name].is_ascii_whitespace() || bytes[after_name] == b'>')
            {
                let mut end = after_name;
                while end < bytes.len() && bytes[end].is_ascii_whitespace() {
                    end += 1;
                }
                if end < bytes.len() && bytes[end] == b'>' {
                    return Some((i, end + 1));
                }
            }
        }
        if js_strings {
            if let Some(top_depth) = template_braces.last_mut() {
                if bytes[i] == b'{' {
                    *top_depth += 1;
                } else if bytes[i] == b'}' {
                    if *top_depth == 0 {
                        template_braces.pop();
                        i = scan_template_literal_segment(source, i + 1, &mut template_braces)?;
                        can_start_regex = !template_braces.is_empty();
                        continue;
                    }
                    *top_depth -= 1;
                }
            }
            if !bytes[i].is_ascii_whitespace() {
                can_start_regex = match bytes[i] {
                    b'=' | b'(' | b'[' | b'{' | b',' | b';' | b':' | b'?' | b'!' | b'&' | b'|'
                    | b'^' | b'~' | b'+' | b'-' | b'*' | b'%' | b'<' | b'>' | b'/' => true,
                    b'}' => true,
                    _ if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$' => {
                        let start = i;
                        while i < bytes.len()
                            && (bytes[i].is_ascii_alphanumeric()
                                || bytes[i] == b'_'
                                || bytes[i] == b'$')
                        {
                            i += 1;
                        }
                        let ident = &source[start..i];
                        can_start_regex = matches!(
                            ident,
                            "return"
                                | "typeof"
                                | "void"
                                | "delete"
                                | "await"
                                | "yield"
                                | "throw"
                                | "case"
                                | "in"
                                | "of"
                                | "instanceof"
                                | "new"
                                | "else"
                                | "do"
                        );
                        continue;
                    }
                    _ => false,
                };
            }
        }
        i += 1;
    }
    None
}

fn scan_template_literal_segment(
    source: &str,
    mut i: usize,
    template_braces: &mut Vec<usize>,
) -> Option<usize> {
    let bytes = source.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            return Some(i + 1);
        }
        if bytes[i..].starts_with(b"${") {
            template_braces.push(0);
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

fn scan_regex_literal(source: &str, mut i: usize) -> usize {
    let bytes = source.as_bytes();
    let mut in_class = false;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            // Unterminated regex literal — stop here rather than swallowing `</script>`.
            return i;
        }
        if bytes[i] == b'[' {
            in_class = true;
        } else if bytes[i] == b']' {
            in_class = false;
        } else if bytes[i] == b'/' && !in_class {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            return i;
        }
        i += 1;
    }
    i
}
