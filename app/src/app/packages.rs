use super::App;
use crate::msg::{Msg, PackageMsg};
use std::sync::Arc;

impl App {
    /// Switch package `id`'s non-script resources on or off (`disabled_packages`).
    /// Off hides its skin, templates, resources, and sound pack (falling back any
    /// active choice) and stops its script, clearing script consent. On restores
    /// non-script capabilities without automatically granting script consent.
    fn set_package_enabled(&mut self, id: String, on: bool) {
        let Some((_, origin)) = self
            .appearance
            .registry
            .packages()
            .into_iter()
            .find(|(m, _)| m.meta.id == id)
        else {
            return;
        };
        if origin == nanatype_theme::SkinOrigin::Builtin {
            return;
        }
        if on {
            let mut next = self.settings.clone();
            next.disabled_packages.retain(|p| p != &id);
            self.commit_settings(next);
            self.refresh_skin_rows();
            return;
        }
        self.integrations.plugin_activation.cancel_for(&id, self.ui);
        self.integrations.plugins.stop(&id, self.ui);
        self.integrations.plugins.refresh_watch(&self.ctx);
        let mut next = self.settings.clone();
        next.enabled_plugins.retain(|p| p != &id);
        next.plugin_approvals.remove(&id);
        if !next.disabled_packages.contains(&id) {
            next.disabled_packages.push(id.clone());
        }
        if next.skin.id == id {
            next.skin.id = nanatype_theme::DEFAULT_SKIN.into();
        }
        if next.overlays.lyrics.skin.as_deref() == Some(id.as_str()) {
            next.overlays.lyrics.skin = None;
        }
        for custom in &mut next.overlays.custom {
            if custom.overlay.skin.as_deref() == Some(id.as_str()) {
                custom.overlay.skin = None;
            }
        }
        if next.sound.pack.as_ref() == Some(&id) {
            next.sound.pack = None;
        }
        self.commit_settings(next);
        self.refresh_skin_rows();
    }

    /// Stop/disable or request activation for only a package's runtime script,
    /// leaving skin, template, resource, and sound capabilities intact.
    fn set_script_enabled(&mut self, id: String, on: bool) {
        if on {
            let has_script = self
                .appearance
                .registry
                .packages()
                .into_iter()
                .any(|(m, _)| {
                    m.meta.id == id
                        && m.capabilities
                            .contains(&nanatype_theme::PackageCapability::Script)
                });
            if has_script {
                self.package_msg(PackageMsg::RequestActivation(id));
            }
            return;
        }
        self.integrations.plugin_activation.cancel_for(&id, self.ui);
        self.integrations.plugins.stop(&id, self.ui);
        self.integrations.plugins.refresh_watch(&self.ctx);
        let mut next = self.settings.clone();
        next.enabled_plugins.retain(|p| p != &id);
        next.plugin_approvals.remove(&id);
        self.commit_settings(next);
    }

    fn script_limit_reached(&self, id: &str) -> bool {
        !self.settings.enabled_plugins.contains(&id.to_owned())
            && self.settings.enabled_plugins.len() >= nanatype_settings::MAX_ENABLED_PLUGINS
    }

    /// Plugin consent, package removal and plugin traffic.
    pub(super) fn package_msg(&mut self, msg: PackageMsg) {
        match msg {
            PackageMsg::RequestActivation(id) => {
                let ticket = self
                    .integrations
                    .plugin_activation
                    .request(id.clone(), self.ui);
                self.review_plugin(ticket, id);
            }
            PackageMsg::CancelActivation => self.integrations.plugin_activation.cancel(self.ui),
            PackageMsg::ConfirmActivation => {
                if let Some((ticket, reviewed)) =
                    self.integrations.plugin_activation.confirm(self.ui)
                {
                    if self.script_limit_reached(&reviewed.id) {
                        let msg = self.ui.tr(
                            "packages-script-limit",
                            &[(
                                "max",
                                nanatype_settings::MAX_ENABLED_PLUGINS.to_string().into(),
                            )],
                        );
                        let _ = self.integrations.plugin_activation.complete(
                            ticket,
                            Err(msg.clone()),
                            self.ui,
                        );
                        self.notice(msg, true);
                        return;
                    }
                    let registry = self.appearance.registry.clone();
                    if let Err(error) =
                        crate::bg::try_background("plugin-confirm", &self.ctx, move || {
                            let result = crate::plugins::verify_digest(&registry, &reviewed.id)
                                .map(|digest| {
                                    if digest == reviewed.digest {
                                        reviewed
                                    } else {
                                        Arc::new(crate::plugins::ActivationReview {
                                            digest,
                                            ..(*reviewed).clone()
                                        })
                                    }
                                });
                            Msg::Package(PackageMsg::ReviewReady { ticket, result })
                        })
                    {
                        self.package_msg(PackageMsg::ReviewReady {
                            ticket,
                            result: Err(error.to_string()),
                        });
                    }
                }
            }
            PackageMsg::ReviewReady { ticket, result } => {
                match self
                    .integrations
                    .plugin_activation
                    .complete(ticket, result, self.ui)
                {
                    Ok(Some(current)) => {
                        if self.script_limit_reached(&current.id) {
                            let msg = self.ui.tr(
                                "packages-script-limit",
                                &[(
                                    "max",
                                    nanatype_settings::MAX_ENABLED_PLUGINS.to_string().into(),
                                )],
                            );
                            self.notice(msg, true);
                            return;
                        }
                        let approval = nanatype_settings::PluginApproval {
                            digest: current.digest.clone(),
                            trusted_source: true,
                            policy: nanatype_settings::PLUGIN_CONSENT_POLICY,
                        };
                        self.integrations.plugins.stop(&current.id, self.ui);
                        let plugin_id = current.id.clone();
                        let dispatch = self.ctx.clone();
                        if let Err(error) = self.integrations.plugins.start(
                            &current,
                            Some(&approval),
                            move |generation, response| {
                                dispatch.dispatch(Msg::Package(PackageMsg::PluginResult {
                                    id: plugin_id.clone(),
                                    generation,
                                    response: Box::new(response),
                                }));
                            },
                            self.ui,
                        ) {
                            self.integrations.plugins.refresh_watch(&self.ctx);
                            self.notice(error, true);
                            return;
                        }
                        self.integrations.plugins.refresh_watch(&self.ctx);
                        let was_disabled = self.settings.disabled_packages.contains(&current.id);
                        let mut next = self.settings.clone();
                        next.disabled_packages.retain(|p| p != &current.id);
                        if !next.enabled_plugins.contains(&current.id) {
                            next.enabled_plugins.push(current.id.clone());
                        }
                        next.plugin_approvals.insert(current.id.clone(), approval);
                        self.commit_settings(next);
                        if was_disabled {
                            self.refresh_skin_rows();
                        } else {
                            self.refresh_package_diagnostics();
                        }
                    }
                    Ok(None) => {}
                    Err(error) => self.notice(error, true),
                }
            }
            PackageMsg::PluginsReviewed { ticket, reviews } => {
                self.integrations.plugins.start_reviewed(
                    ticket,
                    reviews,
                    &self.settings.enabled_plugins,
                    &self.settings.plugin_approvals,
                    self.ctx.clone(),
                    self.ui,
                );
            }
            PackageMsg::Listed { ticket, rows } => {
                self.integrations.plugins.listed(ticket, rows, self.ui);
                self.refresh_package_diagnostics();
            }
            PackageMsg::Installed(result) => {
                let ok = result.is_ok();
                self.package_installed(result);
                if ok {
                    self.integrations
                        .plugins
                        .refresh(&self.appearance.registry, &self.ctx);
                }
            }
            PackageMsg::Exported(result) => match result {
                Ok(()) => self.notice(self.ui.now_t("common-exported"), false),
                Err(e) => {
                    let text = self.ui.tr("skins-export-failed", &[("message", e.into())]);
                    self.notice(text, true);
                }
            },
            PackageMsg::SetEnabled(id, on) => self.set_package_enabled(id, on),
            PackageMsg::SetScriptEnabled(id, on) => self.set_script_enabled(id, on),
            PackageMsg::Refresh => {
                self.integrations.plugin_activation.cancel(self.ui);
                self.ui.plugins.import_diagnostic.set(None);
                self.appearance.registry.rescan();
                self.refresh_skin_rows();
                self.integrations.plugins.stop_all(self.ui);
                self.integrations
                    .plugins
                    .refresh(&self.appearance.registry, &self.ctx);
                self.sync_plugins();
            }
            PackageMsg::Remove(id) => {
                // Stop the plugin, drop/refresh notify watchers, and cancel any pending
                // activation BEFORE removing the directory so Windows directory locks
                // are released cleanly.
                self.integrations.plugin_activation.cancel_for(&id, self.ui);
                self.integrations.plugins.stop(&id, self.ui);
                self.integrations.plugins.refresh_watch(&self.ctx);
                let had_skin_watch = self.appearance.skin_watch.take().is_some();
                match self.appearance.registry.remove(&id) {
                    Ok(()) => {
                        self.ui.plugin_stage().prune_package(&id);
                        let mut next = self.settings.clone();
                        next.enabled_plugins.retain(|p| p != &id);
                        next.disabled_packages.retain(|p| p != &id);
                        next.plugin_approvals.remove(&id);
                        if next.skin.id == id {
                            next.skin.id = nanatype_theme::DEFAULT_SKIN.into();
                        }
                        if next.overlays.lyrics.skin.as_deref() == Some(id.as_str()) {
                            next.overlays.lyrics.skin = None;
                        }
                        for custom in &mut next.overlays.custom {
                            if custom.overlay.skin.as_deref() == Some(id.as_str()) {
                                custom.overlay.skin = None;
                            }
                        }
                        if next.sound.pack.as_ref() == Some(&id) {
                            next.sound.pack = None;
                        }
                        self.commit_settings(next);
                        self.refresh_skin_rows();
                        if had_skin_watch {
                            self.refresh_watches();
                        }
                        self.integrations
                            .plugins
                            .refresh(&self.appearance.registry, &self.ctx);
                    }
                    Err(error) => {
                        if had_skin_watch {
                            self.refresh_watches();
                        }
                        self.sync_plugins();
                        self.notice(error.to_string(), true);
                    }
                }
            }
            PackageMsg::PluginPackagesChanged => {
                let registry = self.appearance.registry.clone();
                let ids = self.integrations.plugins.running();
                crate::bg::background("plugin-review", &self.ctx, move || {
                    Msg::Package(PackageMsg::PluginPackagesReviewed(
                        crate::plugins::review_digests(&registry, &ids),
                    ))
                });
            }
            PackageMsg::PluginPackagesReviewed(reviewed) => {
                self.integrations.plugins.revalidate(&reviewed, self.ui)
            }
            PackageMsg::PluginResult {
                id,
                generation,
                response,
            } => self
                .integrations
                .plugins
                .receive_owned(&id, generation, *response, self.ui),
            PackageMsg::PluginCommand { id, command } => {
                let allowed = self.ui.plugin_commands.with_untracked(|cmds| {
                    cmds.get(&id)
                        .is_some_and(|list| list.iter().any(|c| c.id == command))
                });
                if allowed {
                    let _ = self.integrations.plugins.event(
                        &id,
                        &nanatype_plugins::HostEvent::Command {
                            id: command,
                            payload: None,
                        },
                    );
                }
            }
        }
    }

    fn review_plugin(&mut self, ticket: u64, id: String) {
        let registry = self.appearance.registry.clone();
        if let Err(error) = crate::bg::try_background("plugin-review", &self.ctx, move || {
            Msg::Package(PackageMsg::ReviewReady {
                ticket,
                result: crate::plugins::review(&registry, &id).map(Arc::new),
            })
        }) {
            self.package_msg(PackageMsg::ReviewReady {
                ticket,
                result: Err(error.to_string()),
            });
        }
    }
}
