//! Span-preserving URL qualification for standalone package export.
//!
//! This walks NanaUI's parsed component-value tree and never tokenizes or
//! re-parses CSS text itself.

use nana_ui_css::syntax::parser::parse_stylesheet;
use nana_ui_css::syntax::{ComponentValue, Rule, Stylesheet, Token, trim_ws};

/// Rewrite package-local `url(...)` values using a caller-provided qualifier.
///
/// Rewrites happen from the end of the source so earlier byte spans remain
/// valid. Absolute schemes and fragments are passed through unchanged.
pub fn qualify_css_urls(
    css: &str,
    qualify: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let sheet = parse_stylesheet(css);
    if sheet.diags.iter().any(|diag| {
        matches!(
            diag.severity,
            nana_ui_css::syntax::diag::DiagSeverity::Error
        )
    }) {
        return Err("cannot rewrite a stylesheet with parse errors".into());
    }
    let mut replacements = Vec::<(nana_ui_css::Span, String)>::new();
    visit_rules(&sheet, &qualify, &mut replacements);
    replacements.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    replacements.dedup_by_key(|(span, _)| *span);
    let mut out = css.to_owned();
    for (span, replacement) in replacements {
        if span.start > span.end
            || span.end > out.len()
            || !out.is_char_boundary(span.start)
            || !out.is_char_boundary(span.end)
        {
            return Err("stylesheet parser returned an invalid URL span".into());
        }
        out.replace_range(span.start..span.end, &replacement);
    }
    Ok(out)
}

/// Collect `url(...)` values inside raw `@font-face` blocks with their exact
/// byte spans in `css`.
pub(crate) fn font_face_urls(css: &str) -> Vec<(nana_ui_css::Span, String)> {
    let sheet = parse_stylesheet(css);
    let mut out = Vec::new();
    for rule in &sheet.rules {
        let Rule::At(rule) = rule else {
            continue;
        };
        if !rule.name.eq_ignore_ascii_case("font-face") {
            continue;
        }
        if let Some(block) = &rule.block {
            collect_url_values(block, &mut out);
        }
    }
    out
}

fn collect_url_values(values: &[ComponentValue], out: &mut Vec<(nana_ui_css::Span, String)>) {
    for value in values {
        match value {
            ComponentValue::Token(token) => {
                if let Token::Url(url) = &token.token {
                    out.push((token.span, url.clone()));
                }
            }
            ComponentValue::Function { name, args, span } if name.eq_ignore_ascii_case("url") => {
                if let [ComponentValue::Token(token)] = trim_ws(args)
                    && let Token::String(url) = &token.token
                {
                    out.push((*span, url.clone()));
                }
            }
            ComponentValue::Function { args, .. }
            | ComponentValue::SimpleBlock { values: args, .. } => {
                collect_url_values(args, out);
            }
        }
    }
}

fn visit_rules(
    sheet: &Stylesheet,
    qualify: &impl Fn(&str) -> Option<String>,
    out: &mut Vec<(nana_ui_css::Span, String)>,
) {
    for rule in &sheet.rules {
        match rule {
            Rule::Qualified(rule) => visit_values(&rule.block, qualify, out),
            Rule::At(rule) => {
                if let Some(block) = &rule.block {
                    visit_values(block, qualify, out);
                }
            }
        }
    }
}

fn visit_values(
    values: &[ComponentValue],
    qualify: &impl Fn(&str) -> Option<String>,
    out: &mut Vec<(nana_ui_css::Span, String)>,
) {
    for value in values {
        match value {
            ComponentValue::Token(token) => {
                if let Token::Url(url) = &token.token
                    && let Some(next) = qualify(url)
                {
                    out.push((token.span, format!("url({})", quote_css_string(&next))));
                }
            }
            ComponentValue::Function { name, args, span } if name.eq_ignore_ascii_case("url") => {
                if let [ComponentValue::Token(token)] = trim_ws(args)
                    && let Token::String(url) = &token.token
                    && let Some(next) = qualify(url)
                {
                    out.push((*span, format!("url({})", quote_css_string(&next))));
                }
            }
            ComponentValue::Function { name, args, .. }
                if name.eq_ignore_ascii_case("nine-slice")
                    || name.eq_ignore_ascii_case("image") =>
            {
                if let Some(ComponentValue::Token(token)) = trim_ws(args).first()
                    && let Token::String(path) = &token.token
                    && let Some(next) = qualify(path)
                {
                    out.push((token.span, quote_css_string(&next)));
                }
            }
            ComponentValue::Function { args, .. }
            | ComponentValue::SimpleBlock { values: args, .. } => {
                visit_values(args, qualify, out);
            }
        }
    }
}

fn quote_css_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\a "),
            '\r' => out.push_str("\\d "),
            '\u{000c}' => out.push_str("\\c "),
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualification_walks_nanaui_ast_and_preserves_surrounding_css() {
        let css = r#"
            @font-face {
              font-family: "Skin";
              src: local("Skin"), url("fonts/skin.ttf") format("truetype");
            }
            nana-card[part="surface"] {
              background: url(images/paper.png);
              border-image: url("images/frame.png") 8 fill / 1 / 0 stretch;
              -nt-frame: nine-slice("images/frame.png", 8px);
              cursor: url("https://example.invalid/cursor.png"), auto;
            }
        "#;
        let rewritten = qualify_css_urls(css, |url| {
            (!url.contains(':') && !url.starts_with('#')).then(|| format!("pkg:base/{url}"))
        })
        .unwrap();
        assert!(rewritten.contains(r#"url("pkg:base/fonts/skin.ttf")"#));
        assert!(rewritten.contains(r#"url("pkg:base/images/paper.png")"#));
        assert!(rewritten.contains(r#"url("pkg:base/images/frame.png")"#));
        assert!(rewritten.contains(r#"nine-slice("pkg:base/images/frame.png", 8px)"#));
        assert!(rewritten.contains(r#"url("https://example.invalid/cursor.png")"#));
        assert!(rewritten.contains(r#"local("Skin")"#));
        assert!(!rewritten.contains("cursor: url(\"pkg:base/https"));
    }
}
