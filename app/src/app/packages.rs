use super::App;
use crate::msg::{Msg, PackageMsg};
use std::sync::Arc;

impl App {
    /// Switch package `id` on or off. Off takes its skin and sound pack out
    /// of the pickers (a choice that named one falls back) and stops its
    /// script, whose consent goes with it. On brings them back; a script
    /// still has to be reviewed before it runs. The built-in package stays on.
    fn set_package_enabled(&mut self, id: String, on: bool) {
        let Some((manifest, origin)) = self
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
        let functional = manifest
            .capabilities
            .contains(&nanatype_theme::PackageCapability::Script);
        if on {
            if functional {
                self.package_msg(PackageMsg::RequestActivation(id));
                return;
            }
            self.edit(|s| s.disabled_packages.retain(|p| p != &id));
            self.refresh_skin_rows();
            return;
        }
        self.integrations.plugin_activation.cancel_for(&id, self.ui);
        self.integrations.plugins.stop(&id, self.ui);
        self.edit(|s| {
            s.enabled_plugins.retain(|p| p != &id);
            s.plugin_approvals.remove(&id);
            if !s.disabled_packages.contains(&id) {
                s.disabled_packages.push(id.clone());
            }
            if s.skin.id == id {
                s.skin.id = nanatype_theme::DEFAULT_SKIN.into();
            }
            if s.overlays.lyrics.skin.as_deref() == Some(id.as_str()) {
                s.overlays.lyrics.skin = None;
            }
            for custom in &mut s.overlays.custom {
                if custom.overlay.skin.as_deref() == Some(id.as_str()) {
                    custom.overlay.skin = None;
                }
            }
            if s.sound.pack.as_ref() == Some(&id) {
                s.sound.pack = None;
            }
        });
        self.refresh_skin_rows();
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
                    self.package_msg(PackageMsg::ReviewReady {
                        ticket,
                        result: Ok(reviewed),
                    });
                }
            }
            PackageMsg::ReviewReady { ticket, result } => {
                match self
                    .integrations
                    .plugin_activation
                    .complete(ticket, result, self.ui)
                {
                    Ok(Some(current)) => {
                        let approval = nanatype_settings::PluginApproval {
                            digest: current.digest.clone(),
                            trusted_source: true,
                            policy: nanatype_settings::PLUGIN_CONSENT_POLICY,
                        };
                        self.integrations.plugins.stop(&current.id, self.ui);
                        let plugin_id = current.id.clone();
                        let dispatch = self.ctx.clone();
                        let start_err = self
                            .integrations
                            .plugins
                            .start(
                                &current,
                                Some(&approval),
                                move |generation, response| {
                                    dispatch.dispatch(Msg::Package(PackageMsg::PluginResult {
                                        id: plugin_id.clone(),
                                        generation,
                                        response: Arc::new(response),
                                    }));
                                },
                                self.ui,
                            )
                            .err();
                        self.edit(|s| {
                            s.disabled_packages.retain(|p| p != &current.id);
                            if !s.enabled_plugins.contains(&current.id) {
                                s.enabled_plugins.push(current.id.clone());
                            }
                            s.plugin_approvals.insert(current.id.clone(), approval);
                        });
                        self.refresh_skin_rows();
                        if let Some(error) = start_err {
                            self.notice(error, true);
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
                self.scene_tick();
            }
            PackageMsg::Listed { ticket, rows } => {
                self.integrations.plugins.listed(ticket, rows, self.ui);
                self.refresh_package_diagnostics();
            }
            PackageMsg::Installed(result) => self.package_installed(result),
            PackageMsg::Exported(result) => match result {
                Ok(()) => self.notice(self.ui.now_t("common-exported"), false),
                Err(e) => {
                    let text = self.ui.tr("skins-export-failed", &[("message", e.into())]);
                    self.notice(text, true);
                }
            },
            PackageMsg::SetEnabled(id, on) => self.set_package_enabled(id, on),
            PackageMsg::Refresh => {
                self.integrations.plugin_activation.cancel(self.ui);
                self.ui.plugins.import_diagnostic.set(None);
                self.appearance.registry.rescan();
                self.refresh_skin_rows();
                self.integrations.plugins.stop_all(self.ui);
                self.sync_plugins();
            }
            PackageMsg::Remove(id) => match self.appearance.registry.remove(&id) {
                Ok(()) => {
                    self.integrations.plugin_activation.cancel(self.ui);
                    self.edit(|s| {
                        s.enabled_plugins.retain(|p| p != &id);
                        s.disabled_packages.retain(|p| p != &id);
                        s.plugin_approvals.remove(&id);
                        if s.skin.id == id {
                            s.skin.id = nanatype_theme::DEFAULT_SKIN.into();
                        }
                        if s.overlays.lyrics.skin.as_deref() == Some(id.as_str()) {
                            s.overlays.lyrics.skin = None;
                        }
                        for custom in &mut s.overlays.custom {
                            if custom.overlay.skin.as_deref() == Some(id.as_str()) {
                                custom.overlay.skin = None;
                            }
                        }
                        if s.sound.pack.as_ref() == Some(&id) {
                            s.sound.pack = None;
                        }
                    });
                    self.refresh_skin_rows();
                    self.integrations
                        .plugins
                        .refresh(&self.appearance.registry, &self.ctx);
                }
                Err(error) => self.notice(error.to_string(), true),
            },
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
                .receive(&id, generation, &response, self.ui),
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
