//! Declarative scene template and type-safe data binding IR.
//!
//! Templates describe scene composition (`dialogue`, `history`, `lyrics`,
//! `now_playing`, or third-party templates) as a pure declarative tree of
//! layout primitives, bound to typed host/plugin/parameter paths and styled by
//! the active skin's [`DesignSystem`].

pub const MAX_TEMPLATE_SFC_BYTES: u64 = 512 * 1024;

pub const TEMPLATE_DIALOGUE: &str = "nanatype.dialogue";
/// The dialogue drawn as a single-line subtitle bar (`<DisplayTrack single-line>`).
pub const TEMPLATE_SUBTITLE_LINE: &str = "nanatype.subtitle_line";
pub const TEMPLATE_HISTORY: &str = "nanatype.history";
/// The viewer danmaku log overlay.
pub const TEMPLATE_DANMAKU: &str = "nanatype.danmaku";
pub const TEMPLATE_LYRICS: &str = "nanatype.lyrics";
pub const TEMPLATE_NOW_PLAYING: &str = "nanatype.now_playing";
pub const TEMPLATE_SUPERCHAT_BOARD: &str = "nanatype.superchat_board";
pub const TEMPLATE_GIFT_ALERT: &str = "nanatype.gift_alert";
pub const TEMPLATE_GOAL_BAR: &str = "nanatype.goal_bar";
pub const TEMPLATE_VOTE: &str = "nanatype.vote";
pub const TEMPLATE_SONG_QUEUE: &str = "nanatype.song_queue";
pub const TEMPLATE_COUNTER: &str = "nanatype.counter";
pub const TEMPLATE_COUNTDOWN: &str = "nanatype.countdown";
pub const TEMPLATE_CLOCK: &str = "nanatype.clock";
pub const TEMPLATE_TODO: &str = "nanatype.todo";
pub const TEMPLATE_CAPTIONS: &str = "nanatype.captions";
pub const TEMPLATE_SUPPORTERS: &str = "nanatype.supporters";
pub const TEMPLATE_TICKER: &str = "nanatype.ticker";

pub const MAX_TEMPLATES_PER_PACKAGE: usize = 16;
pub const MAX_TEMPLATE_NODES: usize = 128;
pub const MAX_TEMPLATE_DEPTH: usize = 16;
pub const MAX_CONDITION_DEPTH: usize = 8;
pub const MAX_INTERPOLATION_PARTS: usize = 16;

mod ir;
mod parts;
#[cfg(test)]
mod tests;
mod validate;

pub use crate::bindings::{BindingPath, TextTemplate, ValueFormatter};
pub use ir::*;
pub use parts::*;
pub use validate::*;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::design_system::DesignSystem;
use nanatype_pkg::{
    PACKAGE_MANIFEST, PackageCapability, PackageManifest, Severity, SkinDiagnostic, SkinFiles,
};

fn load_vue_templates_into_with_prefix(
    files: &dyn SkinFiles,
    pkg_id: Option<&str>,
    dest: &mut BTreeMap<String, TemplateSpec>,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let mut vue_paths: Vec<String> = files
        .list()
        .into_iter()
        .filter(|p| p.starts_with("templates/") && p.ends_with(".vue"))
        .collect();
    if vue_paths.is_empty() {
        return;
    }
    vue_paths.sort();

    let script_policy = files
        .cached_package_manifest()
        .cloned()
        .or_else(|| PackageManifest::read(files).ok())
        .map_or(crate::vue_sfc::ScriptPolicy::DeclarativeOnly, |m| {
            if m.capabilities.contains(&PackageCapability::Script) {
                crate::vue_sfc::ScriptPolicy::AllowRuntime
            } else {
                crate::vue_sfc::ScriptPolicy::DeclarativeOnly
            }
        });

    for path in vue_paths {
        let Some(stem) = path
            .strip_prefix("templates/")
            .and_then(|s| s.strip_suffix(".vue"))
        else {
            continue;
        };
        let id = match pkg_id {
            Some(pkg) => format!("{pkg}/{stem}"),
            None => stem.to_owned(),
        };
        if dest.contains_key(&id) {
            diags.push(SkinDiagnostic::error(
                path.clone(),
                format!("duplicate template id `{id}` (already defined in manifest)"),
            ));
            continue;
        }
        let bytes = match files.read(&path) {
            Ok(b) => b,
            Err(e) => {
                diags.push(SkinDiagnostic::error(path, e.to_string()));
                continue;
            }
        };
        if bytes.len() as u64 > MAX_TEMPLATE_SFC_BYTES {
            diags.push(SkinDiagnostic::error(path, "template SFC exceeds 512 KiB"));
            continue;
        }
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(_) => {
                diags.push(SkinDiagnostic::error(path, "template SFC is not UTF-8"));
                continue;
            }
        };
        match crate::vue_sfc::compile_sfc_with_policy(&path, &text, script_policy) {
            Ok(mut compiled) => {
                diags.extend(compiled.diagnostics);
                let destination_id = if pkg_id.is_some() {
                    compiled.spec.id = compiled.spec.overrides.clone().unwrap_or(id);
                    compiled.spec.id.clone()
                } else {
                    compiled.spec.id = id.clone();
                    id
                };
                if dest.contains_key(&destination_id) {
                    diags.push(SkinDiagnostic::error(
                        path,
                        format!(
                            "duplicate template id `{}` (already defined in manifest)",
                            destination_id
                        ),
                    ));
                    continue;
                }
                dest.insert(destination_id, compiled.spec);
            }
            Err(mut errs) => diags.append(&mut errs),
        }
    }
}

/// Compile skin-local `templates/*.vue` overrides/templates into `dest` keyed by stem.
pub fn load_vue_templates_into(
    files: &dyn SkinFiles,
    dest: &mut BTreeMap<String, TemplateSpec>,
    diags: &mut Vec<SkinDiagnostic>,
) {
    load_vue_templates_into_with_prefix(files, None, dest, diags);
}

/// Compile `templates/*.vue` using an explicit owning package prefix.
pub fn load_vue_templates_into_for(
    files: &dyn SkinFiles,
    package_id: Option<&str>,
    dest: &mut BTreeMap<String, TemplateSpec>,
    diags: &mut Vec<SkinDiagnostic>,
) {
    load_vue_templates_into_with_prefix(files, package_id, dest, diags);
}

/// Load and validate a template bundle from `templates/*.vue`, automatically
/// reading `pkg_id` from `package.toml` when present so external templates are
/// namespaced as `<pkg_id>/<stem>`.
pub fn load_templates_bundle(files: &dyn SkinFiles) -> Result<TemplateBundle, Vec<SkinDiagnostic>> {
    let manifest_pkg_id = match files.cached_package_manifest() {
        Some(m) => Some(m.meta.id.clone()),
        None if files.exists(PACKAGE_MANIFEST) => match PackageManifest::read(files) {
            Ok(m) => Some(m.meta.id),
            Err(e) => return Err(vec![SkinDiagnostic::error(PACKAGE_MANIFEST, e.to_string())]),
        },
        None => None,
    };
    load_templates_bundle_for(files, manifest_pkg_id.as_deref())
}

/// Load and validate a template bundle from `templates/*.vue` with an optional
/// explicit owning package ID (`<pkg_id>/<stem>`).
pub fn load_templates_bundle_for(
    files: &dyn SkinFiles,
    pkg_id: Option<&str>,
) -> Result<TemplateBundle, Vec<SkinDiagnostic>> {
    let mut bundle = TemplateBundle {
        pkg_id: pkg_id.map(str::to_owned),
        templates: BTreeMap::new(),
    };

    let mut diags = Vec::new();
    load_vue_templates_into_with_prefix(files, pkg_id, &mut bundle.templates, &mut diags);

    if bundle.templates.is_empty() && diags.is_empty() {
        diags.push(SkinDiagnostic::error(
            "templates",
            "template package must define at least one templates/*.vue entry",
        ));
    }
    if bundle.templates.len() > MAX_TEMPLATES_PER_PACKAGE {
        diags.push(SkinDiagnostic::error(
            "templates",
            format!("at most {MAX_TEMPLATES_PER_PACKAGE} templates per package"),
        ));
    }
    let empty_skin_params = BTreeMap::new();
    let builtins = builtin_templates();
    for (id, spec) in &bundle.templates {
        validate_template(id, spec, &empty_skin_params, &mut diags);
        if let Some(over) = &spec.overrides
            && let Some(base) = (over != id)
                .then(|| bundle.templates.get(over))
                .flatten()
                .or_else(|| builtins.get(over.as_str()))
            && let Err(errs) = crate::skin_kit::validate_override_params(&base.params, &spec.params)
        {
            for err in errs {
                diags.push(SkinDiagnostic::error(
                    format!("templates.{id}.overrides"),
                    err,
                ));
            }
        }
    }
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(diags);
    }
    Ok(bundle)
}

/// Extract the `<pkg_id>` prefix from a package-namespaced `<pkg_id>/<stem>` template ID.
pub fn template_package_id(template_id: &str) -> Option<&str> {
    template_id.split_once('/').map(|(pkg, _)| pkg)
}

/// Result of resolving a template ID against a skin, optional external templates,
/// and built-in templates.
#[derive(Debug, Clone)]
pub struct ResolvedTemplate<'a> {
    pub id: String,
    pub spec: &'a TemplateSpec,
    pub design_system: &'a DesignSystem,
    pub from_skin_override: bool,
    pub owner_package: Option<String>,
}

/// Resolve `template_id` from pre-extracted skin context parts (`design_system`,
/// `skin_id`, optional skin override), optional external templates/owners, and built-ins.
pub fn resolve_template_parts<'a>(
    template_id: &str,
    design_system: &'a DesignSystem,
    skin_id: Option<&str>,
    skin_override: Option<&'a TemplateSpec>,
    extra_templates: Option<&'a BTreeMap<String, TemplateSpec>>,
    extra_owners: Option<&'a BTreeMap<String, String>>,
) -> Option<ResolvedTemplate<'a>> {
    if let Some(spec) = skin_override {
        return Some(ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system,
            from_skin_override: true,
            owner_package: skin_id.map(str::to_owned),
        });
    }
    if let Some(spec) = extra_templates.and_then(|map| map.get(template_id)) {
        return Some(ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system,
            from_skin_override: false,
            owner_package: extra_owners
                .and_then(|owners| owners.get(template_id).cloned())
                .or_else(|| template_package_id(template_id).map(str::to_owned)),
        });
    }
    builtin_templates()
        .get(template_id)
        .map(|spec| ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system,
            from_skin_override: false,
            owner_package: None,
        })
}

/// The built-in templates: id, file name and Vue source.
const BUILTIN_TEMPLATE_SOURCES: [(&str, &str, &str); 18] = [
    (
        TEMPLATE_DIALOGUE,
        "dialogue.vue",
        include_str!("../../templates/dialogue.vue"),
    ),
    (
        TEMPLATE_SUBTITLE_LINE,
        "subtitle_line.vue",
        include_str!("../../templates/subtitle_line.vue"),
    ),
    (
        TEMPLATE_HISTORY,
        "history.vue",
        include_str!("../../templates/history.vue"),
    ),
    (
        TEMPLATE_DANMAKU,
        "danmaku.vue",
        include_str!("../../templates/danmaku.vue"),
    ),
    (
        TEMPLATE_LYRICS,
        "lyrics.vue",
        include_str!("../../templates/lyrics.vue"),
    ),
    (
        TEMPLATE_NOW_PLAYING,
        "now_playing.vue",
        include_str!("../../templates/now_playing.vue"),
    ),
    (
        TEMPLATE_CAPTIONS,
        "captions.vue",
        include_str!("../../templates/captions.vue"),
    ),
    (
        TEMPLATE_CLOCK,
        "clock.vue",
        include_str!("../../templates/clock.vue"),
    ),
    (
        TEMPLATE_COUNTDOWN,
        "countdown.vue",
        include_str!("../../templates/countdown.vue"),
    ),
    (
        TEMPLATE_COUNTER,
        "counter.vue",
        include_str!("../../templates/counter.vue"),
    ),
    (
        TEMPLATE_GIFT_ALERT,
        "gift_alert.vue",
        include_str!("../../templates/gift_alert.vue"),
    ),
    (
        TEMPLATE_GOAL_BAR,
        "goal_bar.vue",
        include_str!("../../templates/goal_bar.vue"),
    ),
    (
        TEMPLATE_SONG_QUEUE,
        "song_queue.vue",
        include_str!("../../templates/song_queue.vue"),
    ),
    (
        TEMPLATE_SUPERCHAT_BOARD,
        "superchat_board.vue",
        include_str!("../../templates/superchat_board.vue"),
    ),
    (
        TEMPLATE_SUPPORTERS,
        "supporters.vue",
        include_str!("../../templates/supporters.vue"),
    ),
    (
        TEMPLATE_TICKER,
        "ticker.vue",
        include_str!("../../templates/ticker.vue"),
    ),
    (
        TEMPLATE_TODO,
        "todo.vue",
        include_str!("../../templates/todo.vue"),
    ),
    (
        TEMPLATE_VOTE,
        "vote.vue",
        include_str!("../../templates/vote.vue"),
    ),
];

/// The built-in templates (dialogue, history, danmaku, lyrics, now playing and
/// the stream/widget overlays), compiled from `templates/*.vue` on first use
/// by the same compiler that loads a package's templates.
pub fn builtin_templates() -> &'static BTreeMap<String, TemplateSpec> {
    static TEMPLATES: OnceLock<BTreeMap<String, TemplateSpec>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        BUILTIN_TEMPLATE_SOURCES
            .iter()
            .map(|(id, file, source)| {
                let mut compiled = crate::vue_sfc::compile_sfc(file, source)
                    .unwrap_or_else(|errors| panic!("built-in template {file}: {errors:?}"));
                compiled.spec.id = (*id).to_owned();
                ((*id).to_owned(), compiled.spec)
            })
            .collect()
    })
}
