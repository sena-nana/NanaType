//! Actual consent controls and content-bound execution approval.

mod common;

use nana_ui_devtools::agent::RuntimeAgentSession;
use nanatype::i18n::Locale;
use nanatype::{
    msg::{Msg, PackageMsg},
    plugins::{
        Activation, ActivationReview, Manager, approval_matches, changed, review, review_digests,
    },
    ui::{self, Ui},
};
use nanatype_settings::{PLUGIN_CONSENT_POLICY, PluginApproval, Settings};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

fn ui() -> Ui {
    Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::EnUs,
    )
}

fn ready(activation: &mut Activation, review: &Arc<ActivationReview>, ui: Ui) {
    let ticket = activation.request(review.id.clone(), ui);
    assert!(ui.plugins.activation_busy.get_untracked());
    assert!(!ui.plugins.source_trusted.get_untracked());
    assert!(
        activation
            .complete(ticket, Ok(review.clone()), ui)
            .unwrap()
            .is_none(),
        "reviewing alone never grants execution"
    );
    assert!(!ui.plugins.activation_busy.get_untracked());
}

#[test]
fn out_of_order_reviews_and_failures_never_replace_the_current_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let review = Arc::new(review(&registry, "example.script").unwrap());
    let ui = ui();
    let mut activation = Activation::default();
    let old = activation.request(review.id.clone(), ui);
    let current = activation.request(review.id.clone(), ui);
    activation.complete(old, Ok(review.clone()), ui).unwrap();
    assert!(ui.plugins.activation.get_untracked().is_none());
    assert!(ui.plugins.activation_busy.get_untracked());
    activation
        .complete(current, Ok(review.clone()), ui)
        .unwrap();
    ui.plugins.source_trusted.set(true);
    activation
        .complete(old, Err("stale error".into()), ui)
        .unwrap();
    assert!(ui.plugins.source_trusted.get_untracked());
    assert!(ui.plugins.activation_error.get_untracked().is_none());
    assert_eq!(ui.plugins.activation.get_untracked(), Some(review.clone()));
    // New requests clear the previous review and its checkbox immediately.
    let ticket = activation.request(review.id.clone(), ui);
    assert!(ui.plugins.activation.get_untracked().is_none());
    assert!(!ui.plugins.source_trusted.get_untracked());
    activation.cancel(ui);
    activation.complete(ticket, Ok(review), ui).unwrap();
    assert!(ui.plugins.activation.get_untracked().is_none());
}

#[test]
fn confirmation_needs_trust_and_is_single_use_even_for_identical_content() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let review = Arc::new(review(&registry, "example.script").unwrap());
    let ui = ui();
    let mut activation = Activation::default();
    ready(&mut activation, &review, ui);
    assert!(activation.confirm(ui).is_none());
    ui.plugins.source_trusted.set(true);
    let (old, _) = activation.confirm(ui).unwrap();
    assert!(
        activation.confirm(ui).is_none(),
        "a double click cannot create a second confirmation"
    );
    activation.cancel(ui);
    ready(&mut activation, &review, ui);
    ui.plugins.source_trusted.set(true);
    let (current, _) = activation.confirm(ui).unwrap();
    assert_ne!(old, current);
    assert!(
        activation
            .complete(old, Ok(review.clone()), ui)
            .unwrap()
            .is_none()
    );
    assert!(
        activation
            .complete(old, Err("late failure".into()), ui)
            .unwrap()
            .is_none()
    );
    assert!(ui.plugins.activation_busy.get_untracked());
    assert!(ui.plugins.source_trusted.get_untracked());
    assert_eq!(
        activation
            .complete(current, Ok(review.clone()), ui)
            .unwrap(),
        Some(review.clone())
    );
    assert!(
        activation
            .complete(current, Ok(review), ui)
            .unwrap()
            .is_none()
    );
    assert!(!ui.plugins.activation_busy.get_untracked());
    assert!(!ui.plugins.source_trusted.get_untracked());
}

#[test]
fn cancel_disable_and_catalogue_changes_discard_pending_confirmations() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let review = Arc::new(review(&registry, "example.script").unwrap());
    let ui = ui();
    let mut activation = Activation::default();
    for disable in [false, true] {
        ready(&mut activation, &review, ui);
        ui.plugins.source_trusted.set(true);
        let (ticket, _) = activation.confirm(ui).unwrap();
        if disable {
            activation.cancel_for(&review.id, ui);
        } else {
            activation.cancel(ui);
        }
        assert!(
            activation
                .complete(ticket, Ok(review.clone()), ui)
                .unwrap()
                .is_none()
        );
        assert!(ui.plugins.activation.get_untracked().is_none());
        assert!(!ui.plugins.activation_busy.get_untracked());
    }
    // Disabling a different plugin does not revoke this dialog's trust.
    ready(&mut activation, &review, ui);
    ui.plugins.source_trusted.set(true);
    activation.cancel_for("another.plugin", ui);
    assert!(activation.confirm(ui).is_some());
}

#[test]
fn changed_content_invalid_signatures_and_worker_creation_errors_reset_trust() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let ui = ui();
    let mut activation = Activation::default();
    for (path, body) in [
        (
            "example.script/templates/widget.vue",
            "<script setup>\nconst state = reactive({ bpm: 140 });\n</script>\n<template><NanaPanel id=\"p\" /></template>",
        ),
        ("example.assets/note.txt", "-- changed content"),
    ] {
        let before = Arc::new(review(&registry, "example.script").unwrap());
        ready(&mut activation, &before, ui);
        ui.plugins.source_trusted.set(true);
        let (ticket, _) = activation.confirm(ui).unwrap();
        std::fs::write(dir.path().join(path), body).unwrap();
        let current = Arc::new(review(&registry, "example.script").unwrap());
        assert!(activation.complete(ticket, Ok(current), ui).is_err());
        assert!(ui.plugins.activation.get_untracked().is_none());
        assert!(!ui.plugins.source_trusted.get_untracked());
        assert!(!ui.plugins.activation_busy.get_untracked());
        assert!(activation.confirm(ui).is_none());
    }
    let files = registry.package_files("example.script").unwrap();
    let mut project = nanatype_theme::PackageProject::capture(&*files).unwrap();
    project
        .seal(
            &nanatype_theme::SealIdentity::generate().unwrap(),
            &["templates/widget.vue".into()].into(),
        )
        .unwrap();
    let script = dir.path().join("example.script");
    std::fs::write(
        script.join(nanatype_theme::INTEGRITY_FILE),
        &project.files[nanatype_theme::INTEGRITY_FILE],
    )
    .unwrap();
    let before = Arc::new(review(&registry, "example.script").unwrap());
    ready(&mut activation, &before, ui);
    ui.plugins.source_trusted.set(true);
    let (ticket, _) = activation.confirm(ui).unwrap();
    std::fs::write(script.join("templates/widget.vue"), "tampered").unwrap();
    let failed = review(&registry, "example.script").map(Arc::new);
    assert!(failed.is_err());
    assert!(activation.complete(ticket, failed, ui).is_err());
    assert!(!ui.plugins.source_trusted.get_untracked());
    // The host routes a failed background spawn to the same completion path.
    let ticket = activation.request("example.script".into(), ui);
    assert!(
        activation
            .complete(ticket, Err("thread creation failed".into()), ui)
            .is_err()
    );
    assert!(!ui.plugins.activation_busy.get_untracked());
    ready(&mut activation, &before, ui);
    ui.plugins.source_trusted.set(true);
    let (ticket, _) = activation.confirm(ui).unwrap();
    assert!(
        activation
            .complete(ticket, Err("thread creation failed".into()), ui)
            .is_err()
    );
    assert!(!ui.plugins.activation_busy.get_untracked());
    assert!(!ui.plugins.source_trusted.get_untracked());
}
fn fixture(root: &std::path::Path) -> nanatype_theme::SkinRegistry {
    std::fs::create_dir_all(root.join("example.script/templates")).unwrap();
    std::fs::create_dir_all(root.join("example.assets")).unwrap();
    std::fs::write(
        root.join("example.assets/package.toml"),
        "format=1\nschema=5\nid='example.assets'\nversion='1.0.0'\ncapabilities=['resources']\n\
         [data.words]\npath='words.json'\nformat='json'\nformat_version=1\nsource='Example word list'\nlicense='CC0-1.0'\n\
         [data.private]\npath='private.txt'\nformat='text'\nformat_version=1\nsource='Example'\nlicense='CC0-1.0'\n",
    )
    .unwrap();
    std::fs::write(root.join("example.assets/note.txt"), "data").unwrap();
    std::fs::write(root.join("example.assets/words.json"), r#"["hello"]"#).unwrap();
    std::fs::write(root.join("example.assets/private.txt"), "not granted").unwrap();
    std::fs::write(
        root.join("example.script/package.toml"),
        "format=1\nschema=5\nid='example.script'\nversion='1.0.0'\ncapabilities=['template','script']\n\
         author='Example author'\ncreated_at='2026-10-19'\nlicensed_to='Example Studio'\nlicense='MIT'\n\
         [dependencies]\n'example.assets'='1.0.0'\n\
         [script]\nreads=['pkg:example.assets/words']\n",
    )
    .unwrap();
    std::fs::write(
        root.join("example.script/templates/widget.vue"),
        "<script setup>\nconst state = reactive({ bpm: 120 });\ndefineCommand(\"reset\", () => { state.bpm = 120; }, \"Reset\");\n</script>\n<template><NanaPanel id=\"p\"><Text role=\"body\">{{ state.bpm }}</Text></NanaPanel></template>\n",
    )
    .unwrap();
    nanatype_theme::SkinRegistry::new(Some(root.into()), "1.0.0")
}
#[test]
fn approval_requires_explicit_trust_and_exact_script_and_dependency_content() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let first = review(&registry, "example.script").unwrap();
    assert!(!approval_matches(&first, None));
    let mut approval = PluginApproval {
        digest: first.digest.clone(),
        trusted_source: false,
        policy: PLUGIN_CONSENT_POLICY,
    };
    assert!(!approval_matches(&first, Some(&approval)));
    approval.trusted_source = true;
    assert!(approval_matches(&first, Some(&approval)));
    approval.policy = PLUGIN_CONSENT_POLICY - 1;
    assert!(!approval_matches(&first, Some(&approval)));
    approval.policy = PLUGIN_CONSENT_POLICY;
    std::fs::write(
        dir.path().join("example.assets/note.txt"),
        "updated resource",
    )
    .unwrap();
    let after = review(&registry, "example.script").unwrap();
    assert!(!approval_matches(&after, Some(&approval)));
    std::fs::write(
        dir.path().join("example.script/templates/widget.vue"),
        "<script setup>\nwhile (true) {}\n</script>\n<template><NanaPanel id=\"p\" /></template>\n",
    )
    .unwrap();
    let after = review(&registry, "example.script").unwrap();
    assert!(
        after.source.contains("while (true)"),
        "reviewing a script must never execute it"
    );
    assert!(!approval_matches(&after, Some(&approval)));
}
#[test]
fn declared_reads_are_disclosed_and_older_policy_approvals_need_review() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let reviewed = review(&registry, "example.script").unwrap();
    let reads: Vec<_> = reviewed.data.disclosures().collect();
    assert_eq!(reads.len(), 1, "only the declared read is disclosed");
    assert_eq!(
        (
            reads[0].reference.as_str(),
            reads[0].source.as_str(),
            reads[0].license.as_str()
        ),
        ("pkg:example.assets/words", "Example word list", "CC0-1.0")
    );
    let query_bytes = br#"{"kind":"whole"}"#;
    let raw = reviewed
        .data
        .answer_query("pkg:example.assets/words", query_bytes)
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&raw).unwrap(),
        serde_json::json!(["hello"])
    );
    assert!(
        reviewed
            .data
            .answer_query("pkg:example.assets/private", query_bytes)
            .is_err(),
        "undeclared reads get errors"
    );
    let stage_one = PluginApproval {
        digest: reviewed.digest.clone(),
        trusted_source: true,
        policy: 1,
    };
    assert!(
        !approval_matches(&reviewed, Some(&stage_one)),
        "consent given before data reads existed does not cover them"
    );
    std::fs::write(
        dir.path().join("example.script/package.toml"),
        std::fs::read_to_string(dir.path().join("example.script/package.toml"))
            .unwrap()
            .replace(
                "reads=['pkg:example.assets/words']",
                "reads=['pkg:example.assets/words','pkg:example.assets/private']",
            ),
    )
    .unwrap();
    let widened = review(&registry, "example.script").unwrap();
    assert_ne!(
        widened.digest, reviewed.digest,
        "widening reads needs new consent"
    );
    assert_eq!(widened.data.disclosures().count(), 2);
}
/// Each lifecycle change must invalidate consent given for other content.
#[test]
fn rollback_signature_removal_and_revocation_all_require_new_consent() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let script = dir.path().join("example.script");
    let approve = |digest: &str| PluginApproval {
        digest: digest.into(),
        trusted_source: true,
        policy: PLUGIN_CONSENT_POLICY,
    };
    let v1 = review(&registry, "example.script").unwrap();
    let v1_manifest = std::fs::read_to_string(script.join("package.toml")).unwrap();
    // Update to 1.1.0 and approve it.
    std::fs::write(
        script.join("package.toml"),
        v1_manifest.replace("version='1.0.0'", "version='1.1.0'"),
    )
    .unwrap();
    let v2 = review(&registry, "example.script").unwrap();
    let approval = approve(&v2.digest);
    assert!(approval_matches(&v2, Some(&approval)));
    // Rolling back to 1.0.0 is different content: the 1.1.0 consent does not cover it.
    std::fs::write(script.join("package.toml"), &v1_manifest).unwrap();
    let rolled_back = review(&registry, "example.script").unwrap();
    assert_eq!(rolled_back.digest, v1.digest);
    assert!(!approval_matches(&rolled_back, Some(&approval)));
    // Sign the package and approve the signed content.
    let files = registry.package_files("example.script").unwrap();
    let mut project = nanatype_theme::PackageProject::capture(&*files).unwrap();
    let identity = nanatype_theme::SealIdentity::generate().unwrap();
    let protected = ["package.toml", "templates/widget.vue"]
        .map(String::from)
        .into();
    project.seal(&identity, &protected).unwrap();
    std::fs::write(
        script.join(nanatype_theme::INTEGRITY_FILE),
        &project.files[nanatype_theme::INTEGRITY_FILE],
    )
    .unwrap();
    let signed = review(&registry, "example.script").unwrap();
    assert!(signed.integrity.is_some(), "the seal verifies");
    let approval = approve(&signed.digest);
    assert!(approval_matches(&signed, Some(&approval)));
    // Removing the signature changes the reviewed content.
    std::fs::remove_file(script.join(nanatype_theme::INTEGRITY_FILE)).unwrap();
    let unsigned = review(&registry, "example.script").unwrap();
    assert!(unsigned.integrity.is_none());
    assert!(!approval_matches(&unsigned, Some(&approval)));
    // Revoking trust (or disabling, which drops the record) removes consent.
    let revoked = PluginApproval {
        trusted_source: false,
        ..approve(&unsigned.digest)
    };
    assert!(!approval_matches(&unsigned, Some(&revoked)));
    let mut settings = Settings {
        enabled_plugins: vec!["example.script".into()],
        ..Default::default()
    };
    settings
        .plugin_approvals
        .insert("example.script".into(), revoked);
    settings.sanitize();
    assert!(settings.plugin_approvals.is_empty());
}
#[test]
fn running_plugins_are_stopped_when_their_package_or_dependency_changes_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let ids = vec!["example.script".to_owned()];
    let targets = vec![(ids[0].clone(), 1)];
    let started = review(&registry, "example.script").unwrap().digest;
    let running = [("example.script", 1, started.as_str())];
    assert!(
        changed(running, &review_digests(&registry, &targets)).is_empty(),
        "unchanged content keeps running"
    );
    std::fs::write(dir.path().join("example.assets/note.txt"), "edited").unwrap();
    assert_eq!(
        changed(running, &review_digests(&registry, &targets)),
        ids,
        "a dependency edit invalidates the running instance"
    );
    std::fs::remove_file(dir.path().join("example.script/templates/widget.vue")).unwrap();
    let reviewed = review_digests(&registry, &targets);
    assert!(reviewed[0].2.is_err());
    assert_eq!(
        changed(running, &reviewed),
        ids,
        "unreviewable content stops"
    );
    assert!(
        changed([("example.other", 1, "digest")], &reviewed).is_empty(),
        "plugins without a fresh review are left to the next sync"
    );
}

#[test]
fn script_runtimes_require_approval_stop_on_changes_and_ignore_late_responses() {
    let recv_update = |rx: &mpsc::Receiver<(u64, nanatype_plugins::ScriptResponse)>| loop {
        let (generation, resp) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        match resp {
            nanatype_plugins::ScriptResponse::Ready { .. } => continue,
            nanatype_plugins::ScriptResponse::Update { .. } => return (generation, resp),
            other => panic!("unexpected response: {other:?}"),
        }
    };
    for change in [
        "disable",
        "example.script/templates/widget.vue",
        "example.assets/note.txt",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let registry = fixture(dir.path());
        let reviewed = review(&registry, "example.script").unwrap();
        let ui = ui();
        let mut manager = Manager::default();
        let mut settings = Settings {
            enabled_plugins: vec![reviewed.id.clone()],
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let start = |manager: &mut Manager, approval: Option<&PluginApproval>| {
            let tx = tx.clone();
            manager.start(
                &reviewed,
                approval,
                move |generation, response| {
                    let _ = tx.send((generation, response));
                },
                ui,
            )
        };
        assert!(
            start(&mut manager, None).is_err(),
            "legacy enabled IDs cannot start a script runtime"
        );
        assert!(!manager.has_running());
        for (trusted_source, policy, digest) in [
            (false, PLUGIN_CONSENT_POLICY, reviewed.digest.clone()),
            (true, PLUGIN_CONSENT_POLICY - 1, reviewed.digest.clone()),
            (true, PLUGIN_CONSENT_POLICY, "0".repeat(64)),
        ] {
            assert!(
                start(
                    &mut manager,
                    Some(&PluginApproval {
                        trusted_source,
                        policy,
                        digest
                    })
                )
                .is_err()
            );
            assert!(!manager.has_running());
            assert!(rx.try_recv().is_err());
        }
        let approval = PluginApproval {
            trusted_source: true,
            policy: PLUGIN_CONSENT_POLICY,
            digest: reviewed.digest.clone(),
        };
        settings
            .plugin_approvals
            .insert(reviewed.id.clone(), approval.clone());
        let called = Instant::now();
        start(&mut manager, Some(&approval)).unwrap();
        assert!(
            called.elapsed() < Duration::from_millis(500),
            "script load must not block the UI"
        );
        let (generation, response) = recv_update(&rx);
        manager.receive_owned(&reviewed.id, generation, response.clone(), ui);
        assert_eq!(
            ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
            nanatype::ui::scene::BindingValue::Number(120.0)
        );
        if change == "disable" {
            manager.stop(&reviewed.id, ui);
            settings.enabled_plugins.clear();
            settings.plugin_approvals.remove(&reviewed.id);
            assert!(settings.plugin_approvals.is_empty());
        } else {
            let new_content = if change.ends_with(".vue") {
                "<script setup>\nconst state = reactive({ bpm: 132 });\n</script>\n<template><NanaPanel id=\"p\"><Text role=\"body\">{{ state.bpm }}</Text></NanaPanel></template>\n"
            } else {
                "updated note content"
            };
            std::fs::write(dir.path().join(change), new_content).unwrap();
            manager.revalidate(&review_digests(&registry, &manager.running()), ui);
            let current = review(&registry, &reviewed.id).unwrap();
            assert!(!approval_matches(
                &current,
                settings.plugin_approvals.get(&reviewed.id)
            ));
        }
        assert!(!manager.has_running());
        manager.receive_owned(&reviewed.id, generation, response.clone(), ui);
        assert_eq!(
            ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
            nanatype::ui::scene::BindingValue::None
        );
        // A fresh approval starts current bytes with a new generation.
        let current = review(&registry, &reviewed.id).unwrap();
        let approval = PluginApproval {
            digest: current.digest.clone(),
            ..approval
        };
        let (tx, new_rx) = mpsc::channel();
        manager
            .start(
                &current,
                Some(&approval),
                move |generation, response| {
                    let _ = tx.send((generation, response));
                },
                ui,
            )
            .unwrap();
        let (new_generation, new_response) = recv_update(&new_rx);
        assert_ne!(new_generation, generation);
        manager.receive_owned(&reviewed.id, generation, response, ui);
        assert_eq!(
            ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
            nanatype::ui::scene::BindingValue::None
        );
        manager.receive_owned(&reviewed.id, new_generation, new_response, ui);
        assert!(matches!(
            ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
            nanatype::ui::scene::BindingValue::Number(_)
        ));
        manager.revalidate(
            &[(
                reviewed.id.clone(),
                generation,
                Err("late old package check".into()),
            )],
            ui,
        );
        assert_eq!(
            manager.running(),
            vec![(reviewed.id.clone(), new_generation)],
            "an old check must not stop a replacement instance"
        );
        manager.stop(&reviewed.id, ui);
        assert!(!manager.has_running());
    }
}
fn messages(session: &mut RuntimeAgentSession) -> Vec<Msg> {
    common::take_msgs(session)
}
fn capture(
    session: &mut RuntimeAgentSession,
    dir: &std::path::Path,
    locale: Locale,
    width: u32,
    state: &str,
) {
    session.flush().unwrap();
    for node in session
        .accessibility_dump()
        .iter()
        .filter(|n| n.role == "button")
    {
        assert!(
            node.bounds.x >= 0. && node.bounds.x + node.bounds.width <= width as f32 + 0.5,
            "{state} at {width}px: {:?}",
            node.label
        );
    }
    session
        .screenshot_png(dir.join(format!("{}-{width}-{state}.png", locale.tag())))
        .unwrap();
}

#[test]
fn consent_panel_discloses_risks_and_needs_a_real_trusted_source_selection() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let mut reviewed = review(&registry, "example.script").unwrap();
    reviewed.location = format!(
        "C:/Users/Example/AppData/Roaming/NanaType/{}/example.script",
        "long-package-directory/".repeat(8)
    );
    let review = Arc::new(reviewed);
    let captures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target/package-consent");
    std::fs::create_dir_all(&captures).unwrap();
    for locale in Locale::ALL {
        for width in [900, 440, 300] {
            let ui = Ui::new(
                Arc::new(Settings::default()),
                Arc::new(Default::default()),
                locale,
            );
            let mut activation = Activation::default();
            let first = activation.request(review.id.clone(), ui);
            let mut session = common::session()
                .themed(false)
                .mount(width, 1800, move || ui::plugins::activation(ui));
            session.flush().unwrap();
            assert!(session.accessibility_dump().iter().any(
                |n| n.label.as_deref() == Some(ui.now_t("packages-consent-reviewing").as_str())
            ));
            capture(&mut session, &captures, locale, width, "loading");
            let cancel = session
                .accessibility_dump()
                .into_iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.ends_with("plugin-consent-cancel"))
                })
                .unwrap();
            assert!(!cancel.disabled);
            assert!(session.click_node(cancel.id).unwrap());
            assert!(
                messages(&mut session)
                    .iter()
                    .any(|m| matches!(m, Msg::Package(PackageMsg::CancelActivation)))
            );
            activation.cancel(ui);
            activation.complete(first, Ok(review.clone()), ui).unwrap();
            capture(&mut session, &captures, locale, width, "cancelled");
            assert!(ui.plugins.activation.get_untracked().is_none());
            ready(&mut activation, &review, ui);
            session.flush().unwrap();
            capture(&mut session, &captures, locale, width, "unchecked");
            let nodes = session.accessibility_dump();
            for node in nodes.iter().filter(|n| n.role == "button") {
                assert!(
                    node.bounds.x >= 0. && node.bounds.x + node.bounds.width <= width as f32 + 0.5,
                    "button must remain visible at {width}px: {:?}",
                    node.label
                );
            }
            assert!(nodes.iter().any(|n|n.label.as_deref()==Some(ui.now_t("packages-consent-risk").as_str())));
            assert!(
                nodes.iter().any(|n| n.label.as_deref().is_some_and(|l| {
                    l.contains("words")
                        && l.contains("example.assets")
                        && l.contains("Example word list")
                        && l.contains("json v1")
                        && l.contains("CC0-1.0")
                        && l.contains(&ui.now_t("package-data-unprotected"))
                })),
                "declared reads include owner, format, source, license and protection"
            );
            assert!(nodes.iter().any(|n| n.label.as_deref().is_some_and(|l| {
                l.contains("Example author")
                    && l.contains("Example Studio")
                    && l.contains("2026-10-19")
            })));
            let confirm = nodes
                .iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.ends_with("plugin-consent-confirm"))
                })
                .unwrap();
            assert!(confirm.disabled);
            let confirm_id = confirm.id;
            let _ = session.click_node(confirm_id).unwrap();
            assert!(messages(&mut session).is_empty());
            let checkbox = nodes
                .iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.ends_with("plugin-source-trusted"))
                })
                .unwrap();
            assert!(session.click_node(checkbox.id).unwrap());
            session.flush().unwrap();
            assert!(ui.plugins.source_trusted.get_untracked());
            assert!(
                !session
                    .accessibility_dump()
                    .iter()
                    .find(|n| n.id == confirm_id)
                    .unwrap()
                    .disabled
            );
            session
                .screenshot_png(captures.join(format!("{}-{width}.png", locale.tag())))
                .unwrap();
            assert!(session.click_node(confirm_id).unwrap());
            assert!(
                messages(&mut session)
                    .iter()
                    .any(|m| matches!(m, Msg::Package(PackageMsg::ConfirmActivation)))
            );
            let (confirmation, _) = activation.confirm(ui).unwrap();
            capture(&mut session, &captures, locale, width, "confirming");
            let nodes = session.accessibility_dump();
            for key in ["plugin-source-trusted", "plugin-consent-confirm"] {
                assert!(
                    nodes
                        .iter()
                        .find(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key)))
                        .unwrap()
                        .disabled
                );
            }
            assert!(activation.confirm(ui).is_none());
            let cancel = nodes
                .iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.ends_with("plugin-consent-cancel"))
                })
                .unwrap();
            assert!(!cancel.disabled);
            assert!(session.click_node(cancel.id).unwrap());
            assert!(
                messages(&mut session)
                    .iter()
                    .any(|m| matches!(m, Msg::Package(PackageMsg::CancelActivation)))
            );
            activation.cancel(ui);
            assert!(
                activation
                    .complete(confirmation, Ok(review.clone()), ui)
                    .unwrap()
                    .is_none()
            );
            ready(&mut activation, &review, ui);
            ui.plugins.source_trusted.set(true);
            let (ticket, _) = activation.confirm(ui).unwrap();
            assert!(
                activation
                    .complete(ticket, Err(ui.now_t("packages-changed-during-review")), ui)
                    .is_err()
            );
            capture(&mut session, &captures, locale, width, "error");
            assert!(!ui.plugins.source_trusted.get_untracked());
            assert!(!session.accessibility_dump().iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("plugin-consent-confirm"))
            }));
        }
    }
}

#[test]
fn complete_source_can_be_reviewed_without_granting_execution_consent() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let source = format!(
        "{}\nconst state = reactive({{ done: \"FULL_SOURCE_END\" }});",
        "// inspectable source\n".repeat(900)
    );
    std::fs::write(
        dir.path().join("example.script/templates/widget.vue"),
        format!("<script setup>\n{source}\n</script>\n<template><NanaPanel id=\"p\" /></template>"),
    )
    .unwrap();
    let review = Arc::new(review(&registry, "example.script").unwrap());
    let expected_source = review.source.clone();
    let ui = Ui::new(
        Arc::new(Settings::default()),
        Arc::new(Default::default()),
        Locale::EnUs,
    );
    ui.plugins.activation.set(Some(review));
    let mut session = common::session()
        .themed(false)
        .mount(900, 1800, move || ui::plugins::activation(ui));
    session.flush().unwrap();
    let nodes = session.accessibility_dump();
    assert!(!nodes.iter().any(|n| {
        n.value
            .as_deref()
            .is_some_and(|v| v.contains("FULL_SOURCE_END"))
    }));
    let button = nodes
        .iter()
        .find(|n| {
            n.role == "button"
                && n.label.as_deref() == Some(ui.now_t("packages-review-source").as_str())
        })
        .unwrap();
    assert!(session.click_node(button.id).unwrap());
    session.flush().unwrap();
    assert!(
        session
            .accessibility_dump()
            .iter()
            .any(|n| n.value.as_deref().is_some_and(|v| v == expected_source))
    );
    assert!(
        !session.accessibility_dump().iter().any(|n| {
            n.role == "button"
                && n.label.as_deref() == Some(ui.now_t("packages-review-source").as_str())
        }),
        "'View complete script source' button should hide once expanded"
    );
    assert!(!ui.plugins.source_trusted.get_untracked());
    assert!(messages(&mut session).is_empty());
}

#[test]
fn package_metadata_and_signature_states_are_visible_in_every_locale_and_width() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let script = dir.path().join("example.script");
    let manifest = std::fs::read_to_string(script.join("package.toml")).unwrap();
    let manifest = manifest
        .lines()
        .filter(|line| {
            !["author=", "created_at=", "licensed_to=", "license="]
                .iter()
                .any(|key| line.starts_with(key))
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(script.join("package.toml"), manifest).unwrap();
    let files = registry.package_files("example.script").unwrap();
    let mut project = nanatype_theme::PackageProject::capture(&*files).unwrap();
    let key = nanatype_theme::SealIdentity::generate().unwrap();
    let seal = project
        .seal(&key, &["templates/widget.vue".into()].into())
        .unwrap();
    let fingerprint = seal
        .fingerprint
        .as_bytes()
        .chunks(8)
        .map(|bytes| std::str::from_utf8(bytes).unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    let captures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target/package-consent");
    std::fs::create_dir_all(&captures).unwrap();
    for locale in Locale::ALL {
        for width in [900, 440, 300] {
            let imported = nanatype_theme::SkinOrigin::Directory(script.clone());
            for (name, origin, integrity, label) in [
                (
                    "builtin",
                    nanatype_theme::SkinOrigin::Builtin,
                    Ok(None),
                    "package-source-builtin",
                ),
                (
                    "unsigned",
                    imported.clone(),
                    Ok(None),
                    "package-source-third-party",
                ),
                (
                    "signed",
                    imported.clone(),
                    Ok(Some(seal.clone())),
                    "package-source-third-party",
                ),
                (
                    "invalid",
                    imported.clone(),
                    Err("protected file was modified: templates/widget.vue".to_owned()),
                    "package-integrity-failed",
                ),
            ] {
                let ui = Ui::new(
                    Arc::new(Settings::default()),
                    Arc::new(Default::default()),
                    locale,
                );
                let row = nanatype::plugins::PackageRow {
                    manifest: project.manifest().unwrap(),
                    origin: origin.clone(),
                    integrity,
                };
                ui.plugins.packages.set(Arc::new(vec![row]));
                let mut session = common::session()
                    .themed(false)
                    .mount(width, 1800, move || ui::plugins::settings(ui));
                // The row is folded until its details are asked for.
                capture(
                    &mut session,
                    &captures,
                    locale,
                    width,
                    &format!("{name}-folded"),
                );
                let details = session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.ends_with("package-details:example.script"))
                    })
                    .unwrap();
                let _ = session.click_node(details.id).unwrap();
                capture(&mut session, &captures, locale, width, name);
                let labels: Vec<_> = session
                    .accessibility_dump()
                    .into_iter()
                    .filter_map(|n| n.label)
                    .collect();
                assert!(labels.iter().any(|l| l.contains(&ui.now_t(label))));
                assert!(
                    labels
                        .iter()
                        .filter(|l| l.contains(&ui.now_t("package-unspecified")))
                        .count()
                        >= 2
                );
                let warned = labels
                    .iter()
                    .any(|l| l.contains(&ui.now_t("package-third-party-warning")));
                assert_eq!(warned, matches!(name, "unsigned" | "signed"), "{name}");
                if name == "signed" {
                    // The list names the source; the seal's hash stays in the review.
                    assert!(!labels.iter().any(|l| l.contains(&fingerprint)));
                    assert!(
                        labels
                            .iter()
                            .any(|l| l.contains(&ui.now_t("package-source-third-party")))
                    );
                }
                if name == "invalid" {
                    assert!(
                        labels.iter().any(
                            |l| l.contains("protected file was modified: templates/widget.vue")
                        )
                    );
                }
                ui.plugins.activation_busy.set(true);
                session.flush().unwrap();
                let button = session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.ends_with("package-review:example.script"))
                    })
                    .unwrap();
                assert!(
                    button.disabled,
                    "review cannot be submitted twice while busy"
                );
                let _ = session.click_node(button.id).unwrap();
                assert!(messages(&mut session).is_empty());
            }
        }
    }
}

#[test]
fn consent_dialog_discloses_declared_scene_components_and_bindings() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let review = Arc::new(review(&registry, "example.script").unwrap());
    let ui = ui();
    let mut activation = Activation::default();
    ready(&mut activation, &review, ui);

    let mut session = common::session()
        .themed(false)
        .mount(900, 1800, move || ui::plugins::activation(ui));
    session.flush().unwrap();
    let labels: Vec<_> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        labels.iter().any(|l| l.contains("reset")
            && l.contains("bpm")
            && l.contains(&ui.now_t("packages-consent-commands"))
            && l.contains(&ui.now_t("packages-consent-bindings"))),
        "consent dialog should disclose declared commands and state keys: {labels:?}"
    );
    assert!(
        !session.accessibility_dump().iter().any(|n| {
            n.role == "button"
                && n.label.as_deref() == Some(ui.now_t("packages-review-source").as_str())
        }),
        "short source must not show the 'View complete script source' button"
    );
}

#[test]
fn manager_stop_all_clears_outputs_and_unloads_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let reviewed = review(&registry, "example.script").unwrap();
    let approval = PluginApproval {
        trusted_source: true,
        policy: PLUGIN_CONSENT_POLICY,
        digest: reviewed.digest.clone(),
    };
    let ui = ui();
    let mut manager = Manager::default();
    let (tx, rx) = mpsc::channel();
    manager
        .start(
            &reviewed,
            Some(&approval),
            move |generation, response| {
                let _ = tx.send((generation, response));
            },
            ui,
        )
        .unwrap();
    let (generation, resp) = loop {
        let (g, r) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        if matches!(r, nanatype_plugins::ScriptResponse::Update { .. }) {
            break (g, r);
        }
    };
    manager.receive_owned(&reviewed.id, generation, resp, ui);
    assert_eq!(
        ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
        nanatype::ui::scene::BindingValue::Number(120.0)
    );
    assert!(
        ui.plugin_commands
            .with_untracked(|c| c.contains_key(&reviewed.id))
    );

    let stopped_at = Instant::now();
    manager.stop_all(ui);
    assert!(stopped_at.elapsed() < Duration::from_millis(200));
    assert!(!manager.has_running());
    assert_eq!(
        ui.plugin_state_signal(&reviewed.id, "bpm").get_untracked(),
        nanatype::ui::scene::BindingValue::None
    );
    assert!(ui.plugin_commands.with_untracked(|c| c.is_empty()));
}

#[test]
fn hybrid_package_separates_resources_from_script_consent_and_rejects_state_collisions() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let reviewed = review(&registry, "example.script").unwrap();
    assert_eq!(
        nanatype::plugins::verify_digest(&registry, "example.script").unwrap(),
        reviewed.digest
    );
    std::fs::write(dir.path().join("example.assets/note.txt"), "edited").unwrap();
    assert_ne!(
        nanatype::plugins::verify_digest(&registry, "example.script").unwrap(),
        reviewed.digest
    );

    // Hybrid package UI shows both "Package resources enabled" and "Script consent required"
    // with separate controls for resources (`SetEnabled`) and script consent (`RequestActivation`).
    let ui = ui();
    let row = nanatype::plugins::PackageRow {
        manifest: reviewed.manifest.clone(),
        origin: reviewed.origin.clone(),
        integrity: Ok(None),
    };
    ui.plugins.packages.set(Arc::new(vec![row]));
    let mut session = common::session()
        .themed(false)
        .mount(900, 1800, move || ui::plugins::settings(ui));
    session.flush().unwrap();
    let labels: Vec<_> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        labels
            .iter()
            .any(|l| l == &ui.now_t("packages-resources-enabled"))
    );
    assert!(
        labels
            .iter()
            .any(|l| l == &ui.now_t("packages-script-pending"))
    );

    let res_switch = session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("package-resources:example.script"))
        })
        .unwrap();
    assert!(session.click_node(res_switch.id).unwrap());
    assert!(messages(&mut session).iter().any(|m| matches!(
        m,
        Msg::Package(PackageMsg::SetEnabled(id, false)) if id == "example.script"
    )));

    let review_btn = session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("package-review:example.script"))
        })
        .unwrap();
    assert!(session.click_node(review_btn.id).unwrap());
    assert!(messages(&mut session).iter().any(|m| matches!(
        m,
        Msg::Package(PackageMsg::RequestActivation(id)) if id == "example.script"
    )));

    // Cross-SFC declared_state_keys collision within a package fails review().
    std::fs::write(
        dir.path().join("example.script/templates/extra.vue"),
        "<script setup>\nconst state = reactive({ bpm: 90 });\n</script>\n<template><NanaPanel id=\"p2\" /></template>\n",
    )
    .unwrap();
    let err = review(&registry, "example.script").unwrap_err();
    assert!(
        err.contains("bpm"),
        "expected state collision error, got: {err}"
    );
}

#[test]
fn confirm_activation_rejects_when_files_change_between_review_and_confirm() {
    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let initial = Arc::new(review(&registry, "example.script").unwrap());
    let ui = ui();
    let mut activation = Activation::default();

    ready(&mut activation, &initial, ui);
    ui.plugins.source_trusted.set(true);
    let (ticket, confirming) = activation.confirm(ui).unwrap();
    assert_eq!(confirming.digest, initial.digest);
    assert!(ui.plugins.activation_busy.get_untracked());

    // Mutate package content on disk after review but before confirmation completes.
    std::fs::write(
        dir.path().join("example.script/templates/widget.vue"),
        "<script setup>\nconst state = reactive({ bpm: 180 });\n</script>\n<template><NanaPanel id=\"p\" /></template>\n",
    )
    .unwrap();
    let digest = nanatype::plugins::verify_digest(&registry, &confirming.id).unwrap();
    assert_ne!(digest, confirming.digest);

    let err = activation
        .complete(
            ticket,
            Ok(Arc::new(ActivationReview {
                digest,
                ..(*confirming).clone()
            })),
            ui,
        )
        .unwrap_err();
    assert_eq!(err, ui.now_t("packages-changed-during-review"));
    assert_eq!(ui.plugins.activation_error.get_untracked(), Some(err));
    assert!(!ui.plugins.source_trusted.get_untracked());
    assert!(!ui.plugins.activation_busy.get_untracked());
    assert!(ui.plugins.activation.get_untracked().is_none());
}

#[test]
fn script_toggle_command_grouping_force_universal_owner_and_plugin_cap() {
    use std::collections::BTreeMap;

    let dir = tempfile::tempdir().unwrap();
    let registry = fixture(dir.path());
    let reviewed = review(&registry, "example.script").unwrap();

    // 1. Active mixed package exposes dedicated per-script stop switch (`SetScriptEnabled`)
    //    separately from `SetEnabled` (`package-resources:...`).
    let mut settings = Settings::default();
    settings.enabled_plugins.push("example.script".into());
    let ui = Ui::new(
        Arc::new(settings),
        Arc::new(Default::default()),
        Locale::EnUs,
    );
    let row = nanatype::plugins::PackageRow {
        manifest: reviewed.manifest.clone(),
        origin: reviewed.origin.clone(),
        integrity: Ok(reviewed.integrity.clone()),
    };
    ui.plugins.packages.set(Arc::new(vec![row]));
    ui.plugin_stage().commands.set(Arc::new(BTreeMap::from([(
        "example.script".to_owned(),
        vec![nanatype_plugins::PluginCommand {
            id: "reset".into(),
            label: BTreeMap::from([
                ("en-US".into(), "Reset BPM".into()),
                ("zh-CN".into(), "重置节拍".into()),
            ]),
        }],
    )])));

    let mut session = common::session()
        .themed(false)
        .mount(900, 1800, move || ui::plugins::settings(ui));
    session.flush().unwrap();

    let script_switch = session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("package-script:example.script"))
        })
        .expect("active script package should show package-script switch");
    assert!(session.click_node(script_switch.id).unwrap());
    assert!(messages(&mut session).iter().any(|m| matches!(
        m,
        Msg::Package(PackageMsg::SetScriptEnabled(id, false)) if id == "example.script"
    )));

    // 2. Commands are grouped by owning plugin and reactively localize when locale changes.
    let labels_en: Vec<_> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(labels_en.iter().any(|l| l == "Reset BPM"), "{labels_en:?}");
    ui.locale.set(Locale::ZhCn);
    session.flush().unwrap();
    let labels_zh: Vec<_> = session
        .accessibility_dump()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(labels_zh.iter().any(|l| l == "重置节拍"), "{labels_zh:?}");

    // 3. Cross-template command ID collision within a package fails review().
    std::fs::write(
        dir.path().join("example.script/templates/extra_cmd.vue"),
        "<script setup>\nconst state = reactive({ extra: 1 });\ndefineCommand('reset', () => { state.extra = 2; }, 'Reset extra');\n</script>\n<template><NanaPanel id=\"p2\" /></template>\n",
    )
    .unwrap();
    let cmd_err = review(&registry, "example.script").unwrap_err();
    assert!(
        cmd_err.contains("reset"),
        "expected command collision error, got: {cmd_err}"
    );

    // 4. Manager::start enforces MAX_ENABLED_PLUGINS limit cleanly.
    let approval = PluginApproval {
        trusted_source: true,
        policy: PLUGIN_CONSENT_POLICY,
        digest: reviewed.digest.clone(),
    };
    let mut cap_mgr = Manager::default();
    for i in 0..nanatype_settings::MAX_ENABLED_PLUGINS {
        let mut clone = reviewed.clone();
        clone.id = format!("cap.plugin.{i}");
        cap_mgr
            .start(&clone, Some(&approval), |_, _| {}, ui)
            .expect("plugins up to MAX_ENABLED_PLUGINS must start");
    }
    let mut overflow = reviewed;
    overflow.id = "cap.plugin.overflow".into();
    assert!(
        cap_mgr
            .start(&overflow, Some(&approval), |_, _| {}, ui)
            .is_err(),
        "exceeding MAX_ENABLED_PLUGINS must be rejected"
    );
    cap_mgr.stop_all(ui);
}
