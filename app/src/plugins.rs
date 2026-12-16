//! Package catalogue and in-process QuickJS-NG plugin lifetimes. Only local UI events return.
use crate::ui::EditShared;
use crate::{
    msg::{Msg, PackageMsg},
    ui::Ui,
};
use nana_ui::RuntimeProgramContext;
use nanatype_pkg::{PackageCapability, PackageManifest};
use nanatype_plugins::{
    HostEvent, PluginBindingValue, PluginScalar, PluginSpec, PluginUpdate, ScriptResponse,
};
use nanatype_skin::SkinRegistry;
use nanatype_template::{ScriptArtifact, ScriptPolicy, compile_sfc_with_policy};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// Global request identities, shared by syncs, listings and consent sessions;
/// replacing an owner never reuses one of its outstanding tickets.
static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

mod activation;
mod host;
pub use activation::Activation;
pub use host::{ScriptHost, ThemeDataAccess};

#[derive(Debug, Clone, PartialEq)]
pub struct PackageRow {
    pub manifest: PackageManifest,
    pub origin: nanatype_pkg::SkinOrigin,
    pub integrity: Result<Option<nanatype_pkg::SealStatus>, String>,
}

/// Package rows with their signature status. Hashes every package's files:
/// call it off the UI thread.
pub fn package_rows(registry: &SkinRegistry) -> Vec<PackageRow> {
    registry
        .packages()
        .into_iter()
        .map(|(manifest, origin)| {
            let integrity = registry
                .package_files(&manifest.meta.id)
                .and_then(|files| nanatype_pkg::verify_integrity(&*files))
                .map_err(|e| e.to_string());
            PackageRow {
                manifest,
                origin,
                integrity,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActivationReview {
    pub id: String,
    pub manifest: PackageManifest,
    pub digest: String,
    pub integrity: Option<nanatype_pkg::SealStatus>,
    pub origin: nanatype_pkg::SkinOrigin,
    /// Relative paths of `.vue` files carrying `<script setup>` runtime modules.
    pub script_files: Vec<String>,
    /// Declared reactive `state.*` keys extracted statically for consent disclosure.
    pub state_keys: Vec<String>,
    /// Declared command IDs extracted statically for consent disclosure.
    pub commands: Vec<String>,
    /// Compiled runtime JS module source shown for consent review.
    pub source: String,
    pub location: String,
    /// Folders of the package and its dependencies, watched while it runs.
    pub roots: Vec<std::path::PathBuf>,
    /// Exactly the declared data the script may query, from this snapshot.
    pub data: Arc<nanatype_pkg::DataAccess>,
    /// Optional per-package linear memory cap derived from `[script].memory_mb`.
    pub memory_limit_bytes: Option<usize>,
}

pub fn review(registry: &SkinRegistry, id: &str) -> Result<ActivationReview, String> {
    let files = registry
        .package_files_unverified(id)
        .map_err(|e| e.to_string())?;
    let (project, integrity) =
        nanatype_pkg::PackageProject::capture_with_status(&*files).map_err(|e| e.to_string())?;
    let dep_seals = project
        .verify_dependency_seals()
        .map_err(|e| e.to_string())?;
    let manifest = project.manifest().map_err(|e| e.to_string())?;
    if !manifest.capabilities.contains(&PackageCapability::Script) {
        return Err("package does not provide script".into());
    }

    let mut script_files = Vec::new();
    let mut state_keys = Vec::new();
    let mut state_owners: HashMap<String, String> = HashMap::new();
    let mut command_owners: HashMap<String, String> = HashMap::new();
    let mut commands = Vec::new();
    let mut modules = Vec::new();

    let cached_bundle = registry
        .template_packages()
        .iter()
        .find(|b| b.package_id == id);
    let cached_skin = registry.entry(id).and_then(|e| e.skin.as_ref());

    for (path, bytes) in &project.files {
        let Some(tmpl_id) = path
            .strip_prefix("templates/")
            .and_then(|s| s.strip_suffix(".vue"))
        else {
            continue;
        };
        let file_hash = *blake3::hash(bytes).as_bytes();
        let cached = cached_bundle
            .and_then(|b| {
                b.templates
                    .get(&format!("{id}/{tmpl_id}"))
                    .or_else(|| b.templates.get(tmpl_id))
                    .map(|s| s.as_ref())
            })
            .or_else(|| cached_skin.and_then(|s| s.templates.get(tmpl_id)))
            .filter(|spec| spec.sfc_hash == Some(file_hash));
        let script = if let Some(spec) = cached {
            spec.script.clone()
        } else {
            let text =
                std::str::from_utf8(bytes).map_err(|e| format!("{path}: invalid UTF-8: {e}"))?;
            compile_sfc_with_policy(path, text, ScriptPolicy::AllowRuntime)
                .map_err(|diags| {
                    diags
                        .into_iter()
                        .map(|d| d.message)
                        .collect::<Vec<_>>()
                        .join("; ")
                })?
                .script
        };
        if let ScriptArtifact::Module {
            source,
            declared_state_keys,
            declared_commands,
            ..
        } = script
        {
            script_files.push(path.clone());
            for key in declared_state_keys {
                if let Some(prev_path) = state_owners.insert(key.clone(), path.clone()) {
                    return Err(format!(
                        "state key `{key}` declared by multiple templates ({prev_path} and {path})"
                    ));
                }
                state_keys.push(key);
            }
            for cmd in declared_commands {
                if let Some(prev_path) = command_owners.insert(cmd.clone(), path.clone()) {
                    return Err(format!(
                        "command `{cmd}` declared by multiple templates ({prev_path} and {path})"
                    ));
                }
                commands.push(cmd);
            }
            modules.push(source);
        }
    }

    if modules.is_empty() {
        return Err("script package has no templates/*.vue with runtime <script setup>".into());
    }

    let source = if modules.len() == 1 {
        modules.into_iter().next().unwrap_or_default()
    } else {
        modules
            .into_iter()
            .map(|m| format!("(() => {{\n{m}\n}})();"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    if source.len() > nanatype_plugins::MAX_SCRIPT_BYTES {
        return Err("plugin source exceeds budget".into());
    }

    let memory_limit_bytes = manifest
        .script
        .as_ref()
        .and_then(|s| s.memory_mb)
        .map(|mb| (mb as usize).clamp(4, 16) * 1024 * 1024);

    let data = Arc::new(nanatype_pkg::DataAccess::for_plugin_with_seals(
        &project,
        &manifest,
        integrity.clone(),
        Some(&dep_seals),
    )?);
    let origin = registry
        .packages()
        .into_iter()
        .find(|(package, _)| package.meta.id == id)
        .map(|(_, origin)| origin)
        .ok_or("package is no longer installed")?;
    Ok(ActivationReview {
        origin,
        data,
        roots: files.watch_roots(),
        id: id.into(),
        digest: project.digest(),
        integrity,
        manifest,
        script_files,
        state_keys,
        commands,
        source,
        location: files
            .root()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "builtin".into()),
        memory_limit_bytes,
    })
}

pub fn approval_matches(
    review: &ActivationReview,
    approval: Option<&nanatype_settings::PluginApproval>,
) -> bool {
    approval.is_some_and(|a| a.matches(&review.digest))
}

/// Lightweight BLAKE3 digest verification for confirmation without recompiling SFCs.
pub fn verify_digest(registry: &SkinRegistry, id: &str) -> Result<String, String> {
    let files = registry
        .package_files_unverified(id)
        .map_err(|e| e.to_string())?;
    let project = nanatype_pkg::PackageProject::capture(&*files).map_err(|e| e.to_string())?;
    project
        .verify_dependency_seals()
        .map_err(|e| e.to_string())?;
    Ok(project.digest())
}

/// Fresh digests for running plugins, computed off the UI thread after their
/// package folders change.
pub fn review_digests(
    registry: &SkinRegistry,
    targets: &[(String, u64)],
) -> Vec<(String, u64, Result<String, String>)> {
    targets
        .iter()
        .map(|(id, generation)| (id.clone(), *generation, verify_digest(registry, id)))
        .collect()
}

/// Plugins whose content no longer matches what they were started with.
pub fn changed<'a>(
    running: impl IntoIterator<Item = (&'a str, u64, &'a str)>,
    reviewed: &[(String, u64, Result<String, String>)],
) -> Vec<String> {
    running
        .into_iter()
        .filter(|(id, generation, digest)| {
            reviewed
                .iter()
                .find(|(r, g, _)| r == id && g == generation)
                .is_some_and(|(_, _, current)| current.as_deref() != Ok(*digest))
        })
        .map(|(id, _, _)| id.to_owned())
        .collect()
}

struct Running {
    generation: u64,
    /// The reviewed content this instance was started from.
    digest: String,
    roots: Vec<std::path::PathBuf>,
    ready: bool,
}

/// Reviews finished off the UI thread, tagged with the sync that asked.
pub type Reviews = Vec<(String, Result<Arc<ActivationReview>, String>)>;

#[derive(Default)]
pub struct Manager {
    host: ScriptHost,
    running: HashMap<String, Running>,
    watch: Option<crate::services::watch::Watch>,
    watch_ctx: Option<RuntimeProgramContext<Msg>>,
    /// The newest sync; reviews from an older one are ignored.
    ticket: u64,
    /// The newest package listing request.
    listing: u64,
}

fn plugin_binding_to_scene(value: &PluginBindingValue) -> crate::ui::scene::BindingValue {
    use crate::ui::scene::BindingValue;
    match value {
        PluginBindingValue::Bool(b) => BindingValue::Bool(*b),
        PluginBindingValue::Number(n) => BindingValue::Number(*n),
        PluginBindingValue::String(s) => BindingValue::String(s.clone()),
        PluginBindingValue::List(items) => BindingValue::List(Arc::new(
            items
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|(k, v)| {
                            let bv = match v {
                                PluginScalar::Bool(b) => BindingValue::Bool(*b),
                                PluginScalar::Number(n) => BindingValue::Number(*n),
                                PluginScalar::String(s) => BindingValue::String(s.clone()),
                            };
                            (k.clone(), bv)
                        })
                        .collect()
                })
                .collect(),
        )),
    }
}

fn apply_plugin_update(id: &str, update: PluginUpdate, stage: crate::ui::PluginStage) {
    for (key, value) in update.state_diff {
        let bv = value.as_ref().map_or(
            crate::ui::scene::BindingValue::None,
            plugin_binding_to_scene,
        );
        stage.set_state(id, &key, bv);
    }
    for canvas in update.canvases {
        stage.set_canvas(id, canvas);
    }
    if let Some(commands) = update.commands {
        stage.commands.edit(|map| {
            if commands.is_empty() {
                map.remove(id);
            } else {
                map.insert(id.into(), commands);
            }
        });
    }
}

impl Manager {
    pub fn has_running(&self) -> bool {
        !self.running.is_empty()
    }

    pub fn running(&self) -> Vec<(String, u64)> {
        self.running
            .iter()
            .map(|(id, r)| (id.clone(), r.generation))
            .collect()
    }

    /// Stop plugins whose package or dependencies changed since they started;
    /// they need a fresh review and consent.
    pub fn revalidate(&mut self, reviewed: &[(String, u64, Result<String, String>)], ui: Ui) {
        let stale = changed(
            self.running
                .iter()
                .map(|(id, r)| (id.as_str(), r.generation, r.digest.as_str())),
            reviewed,
        );
        for id in stale {
            self.remove(&id, Some(ui.now_t("packages-consent-required")), ui);
        }
    }

    /// Watch the folders of every running plugin and its dependencies.
    pub fn refresh_watch(&mut self, ctx: &RuntimeProgramContext<Msg>) {
        self.watch_ctx = Some(ctx.clone());
        let mut roots: Vec<_> = self
            .running
            .values()
            .flat_map(|r| r.roots.iter().cloned())
            .collect();
        roots.sort();
        roots.dedup();
        if self.watch.as_ref().map(|w| w.paths()) == Some(roots.as_slice())
            || (roots.is_empty() && self.watch.is_none())
        {
            return;
        }
        self.watch = (!roots.is_empty()).then(|| {
            let ctx = ctx.clone();
            crate::services::watch::Watch::start(
                roots,
                move |m| ctx.dispatch(m),
                || Msg::Package(PackageMsg::PluginPackagesChanged),
            )
        });
    }

    pub fn stop(&mut self, id: &str, ui: Ui) {
        self.remove(id, None, ui);
    }

    /// Unload every running plugin and clear all UI outputs without blocking on thread `join()`.
    pub fn stop_all(&mut self, ui: Ui) {
        let ids: Vec<String> = self.running.keys().cloned().collect();
        for id in ids {
            self.remove(&id, None, ui);
        }
        self.watch = None;
        ui.plugins.errors.set(Default::default());
    }

    fn clear_ui_outputs(id: &str, stage: crate::ui::PluginStage) {
        stage.clear_state(id);
        stage.clear_canvases(id);
        stage.commands.edit(|cmds| {
            cmds.remove(id);
        });
    }

    fn remove(&mut self, id: &str, error: Option<String>, ui: Ui) {
        if self.running.remove(id).is_some() {
            self.host.unload_plugin(id);
        }
        Self::clear_ui_outputs(id, ui.plugin_stage());
        ui.plugins.errors.edit(|errors| match error {
            Some(message) => {
                errors.insert(id.into(), message);
            }
            None => {
                errors.remove(id);
            }
        });
    }

    /// List packages and verify their signatures in the background.
    pub fn refresh(&mut self, registry: &SkinRegistry, ctx: &RuntimeProgramContext<Msg>) {
        self.watch_ctx = Some(ctx.clone());
        self.listing = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        let (registry, ticket) = (registry.clone(), self.listing);
        crate::bg::background("package-list", ctx, move || {
            Msg::Package(PackageMsg::Listed {
                ticket,
                rows: package_rows(&registry),
            })
        });
    }

    pub fn listed(&self, ticket: u64, rows: Vec<PackageRow>, ui: Ui) {
        if ticket == self.listing {
            ui.plugins.packages.set(Arc::new(rows));
        }
    }

    /// Stop what is no longer approved now; review the rest in the background
    /// and start it from [`Self::start_reviewed`].
    pub fn sync(
        &mut self,
        registry: &SkinRegistry,
        enabled: &[String],
        approvals: &std::collections::BTreeMap<String, nanatype_settings::PluginApproval>,
        ctx: RuntimeProgramContext<Msg>,
        ui: Ui,
    ) {
        self.watch_ctx = Some(ctx.clone());
        if self.listing == 0 {
            self.refresh(registry, &ctx);
        }
        let stale: Vec<String> = self
            .running
            .iter()
            .filter(|(id, running)| {
                !enabled.contains(id)
                    || !approvals
                        .get(*id)
                        .is_some_and(|a| a.matches(&running.digest))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            self.remove(&id, None, ui);
        }
        self.refresh_watch(&ctx);
        self.ticket = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        let pending: Vec<String> = enabled
            .iter()
            .take(nanatype_settings::MAX_ENABLED_PLUGINS)
            .filter(|id| !self.running.contains_key(*id))
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        let (registry, ticket) = (registry.clone(), self.ticket);
        crate::bg::background("plugin-review", &ctx, move || {
            Msg::Package(PackageMsg::PluginsReviewed {
                ticket,
                reviews: pending
                    .into_iter()
                    .map(|id| {
                        let reviewed = review(&registry, &id).map(Arc::new);
                        (id, reviewed)
                    })
                    .collect(),
            })
        });
    }

    /// Start reviewed plugins whose approval still matches their content.
    pub fn start_reviewed(
        &mut self,
        ticket: u64,
        reviews: Reviews,
        enabled: &[String],
        approvals: &std::collections::BTreeMap<String, nanatype_settings::PluginApproval>,
        ctx: RuntimeProgramContext<Msg>,
        ui: Ui,
    ) {
        if ticket != self.ticket {
            return; // A newer sync is reviewing the current state.
        }
        for (id, reviewed) in reviews {
            if !enabled.contains(&id) || self.running.contains_key(&id) {
                continue;
            }
            let result = reviewed.and_then(|reviewed| {
                let plugin_id = id.clone();
                let dispatch = ctx.clone();
                self.start(
                    &reviewed,
                    approvals.get(&id),
                    move |generation, response| {
                        dispatch.dispatch(Msg::Package(PackageMsg::PluginResult {
                            id: plugin_id.clone(),
                            generation,
                            response: Box::new(response),
                        }));
                    },
                    ui,
                )
            });
            if let Err(message) = result {
                self.remove(&id, Some(message), ui);
            }
        }
        self.refresh_watch(&ctx);
    }

    /// Start one immutable snapshot inside the QuickJS-NG Wasm scheduler,
    /// enforcing approval before loading.
    pub fn start(
        &mut self,
        reviewed: &ActivationReview,
        approval: Option<&nanatype_settings::PluginApproval>,
        post: impl Fn(u64, ScriptResponse) + Send + Sync + 'static,
        ui: Ui,
    ) -> Result<(), String> {
        if !approval_matches(reviewed, approval) {
            return Err(ui.now_t("packages-consent-required"));
        }
        if !self.running.contains_key(&reviewed.id)
            && self.running.len() >= nanatype_settings::MAX_ENABLED_PLUGINS
        {
            return Err(ui.tr(
                "packages-script-limit",
                &[(
                    "max",
                    nanatype_settings::MAX_ENABLED_PLUGINS.to_string().into(),
                )],
            ));
        }
        let mut spec = PluginSpec::new(reviewed.id.clone(), reviewed.source.clone());
        spec.memory_limit_bytes = reviewed.memory_limit_bytes;
        spec.data = Some(Arc::new(ThemeDataAccess(reviewed.data.clone())));
        spec.allowed_commands = Some(reviewed.commands.clone());
        let generation = self.host.load_plugin(spec, post)?;
        self.running.insert(
            reviewed.id.clone(),
            Running {
                generation,
                digest: reviewed.digest.clone(),
                roots: reviewed.roots.clone(),
                ready: false,
            },
        );
        if let Some(ctx) = self.watch_ctx.clone() {
            self.refresh_watch(&ctx);
        }
        Ok(())
    }

    pub fn event(&mut self, id: &str, event: &HostEvent) -> Result<(), String> {
        if !self.running.contains_key(id) {
            return Err("plugin is not running".to_owned());
        }
        self.host
            .send_event(id, event)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Broadcast a typed [`HostEvent`] to all subscribed running plugins; plugins whose
    /// `EventMask` does not match are skipped before queueing.
    pub fn broadcast_event(&mut self, event: &HostEvent) {
        let _ = self.host.broadcast(event);
    }

    /// Broadcast a specialized chat event (`Danmaku`/`Superchat`/`Gift`) to plugins subscribed
    /// to it, falling back to `ChatMessage` only for plugins not subscribed to `primary`.
    pub fn broadcast_chat_event(&mut self, primary: &HostEvent, fallback: &HostEvent) {
        let _ = self.host.broadcast_with_fallback(primary, fallback);
    }

    pub fn receive_owned(&mut self, id: &str, generation: u64, response: ScriptResponse, ui: Ui) {
        let Some(entry) = self.running.get_mut(id) else {
            return;
        };
        if entry.generation != generation {
            return;
        }
        let was_ready = entry.ready;
        match response {
            ScriptResponse::Ready { .. } => {
                entry.ready = true;
            }
            ScriptResponse::Update {
                update,
                logs,
                dropped_logs,
            } => {
                entry.ready = true;
                if !logs.is_empty() || dropped_logs > 0 {
                    crate::diag::plugin_log(id, &logs, dropped_logs);
                }
                apply_plugin_update(id, update, ui.plugin_stage());
                if ui
                    .plugins
                    .errors
                    .with_untracked(|errors| errors.contains_key(id))
                {
                    ui.plugins.errors.edit(|errors| {
                        errors.remove(id);
                    });
                }
            }
            ScriptResponse::Error {
                message,
                circuit_open,
            } => {
                if circuit_open || !was_ready {
                    self.remove(id, Some(message), ui);
                } else {
                    ui.plugins.errors.edit(|errors| {
                        errors.insert(id.into(), message);
                    });
                }
            }
            ScriptResponse::CircuitBroken { reason, .. } => {
                self.remove(id, Some(reason), ui);
            }
        }
    }
}
