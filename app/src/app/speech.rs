//! Application-owned dictation policy. Both timer and OS callbacks cross this boundary.
use super::App;
use crate::archive::{self, Source};
use crate::msg::{Msg, SpeechMsg};
use nanatype_settings::SpeechModelPreset;
use nanatype_speech::{
    Backend, Event, Inventory, Service,
    catalog::{self, ModelStatus},
    controller::{Controller, Phase},
    download::{self, DownloadOptions, DownloadProgress, DownloadStage},
    style::SpeechStyleProfile,
};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    pub partial: String,
    pub remaining: u32,
    pub backend: Option<Backend>,
    pub error: Option<nanatype_speech::Error>,
    pub inventory: Inventory,
    pub downloading: Option<DownloadProgress>,
    pub preset_ready: [bool; 3],
    pub learned_count: usize,
    pub vocab_count: usize,
    pub web_bridge_url: Option<String>,
}

impl State {
    pub fn preset_is_ready(&self, preset: SpeechModelPreset) -> bool {
        match preset {
            SpeechModelPreset::SenseVoiceInt8 => self.preset_ready[0],
            SpeechModelPreset::WhisperBaseInt8 => self.preset_ready[1],
            SpeechModelPreset::Qwen3AsrInt8 => self.preset_ready[2],
        }
    }

    pub fn status(&self, ui: crate::ui::Ui) -> String {
        if let Some(error) = &self.error {
            let label = ui.now_t(error.key);
            return if error.detail.is_empty() {
                label
            } else {
                format!("{label}: {}", error.detail)
            };
        }
        if let Some(dl) = &self.downloading {
            return format_download_progress(ui, dl);
        }
        let status = match self.phase {
            Phase::Off => ui.now_t("speech-off"),
            Phase::Starting => ui.now_t("speech-starting"),
            Phase::Listening => ui.now_t("speech-listening"),
            Phase::Recognizing => ui.now_t("speech-recognizing"),
            Phase::Countdown => ui.tr("speech-countdown", &[("seconds", self.remaining.into())]),
            Phase::Paused => ui.now_t("speech-paused"),
            Phase::Error => ui.now_t("speech-system-error"),
        };
        if let Some(backend) = self.backend {
            format!(
                "{status} · {}",
                ui.now_t(match backend {
                    Backend::System => "speech-backend-system",
                    Backend::Local => "speech-backend-local",
                    Backend::Web => "speech-backend-web",
                })
            )
        } else {
            status
        }
    }
}

pub(crate) fn format_download_progress(ui: crate::ui::Ui, dl: &DownloadProgress) -> String {
    match dl.stage {
        DownloadStage::Probing => ui.now_t("speech-probing"),
        DownloadStage::Downloading => {
            let pct = dl.percent();
            let done_mb = dl.downloaded_bytes / (1024 * 1024);
            let total_mb = (dl.total_bytes / (1024 * 1024)).max(1);
            if dl.source_label.is_empty() {
                ui.tr(
                    "speech-downloading",
                    &[
                        ("percent", pct.into()),
                        ("done", done_mb.into()),
                        ("total", total_mb.into()),
                    ],
                )
            } else {
                let speed = format!("{:.1}", dl.bytes_per_sec as f64 / (1024.0 * 1024.0));
                ui.tr(
                    "speech-downloading-detail",
                    &[
                        ("percent", pct.into()),
                        ("done", done_mb.into()),
                        ("total", total_mb.into()),
                        ("speed", speed.into()),
                        ("source", dl.source_label.clone().into()),
                    ],
                )
            }
        }
        DownloadStage::Extracting => ui.now_t("speech-extracting"),
    }
}

pub struct Speech {
    pub controller: Controller,
    pub service: Service,
    pub(super) state: State,
    pub(crate) session_draft_version: u64,
    pub(crate) style: Arc<RwLock<SpeechStyleProfile>>,
    dictated_snapshot: String,
    download_cancel: Option<Arc<AtomicBool>>,
    download_job_id: u64,
    style_epoch: u64,
    started_with_existing_draft: bool,
    text_observe_unsaved: u32,
}

impl Speech {
    pub fn new(data_dir: &Path, post: impl Fn(Msg) + Send + Sync + 'static) -> Self {
        let loaded_style = SpeechStyleProfile::load(data_dir);
        let learned_count = loaded_style.learned_replacements.len();
        let vocab_count = loaded_style.vocab_count();
        let mut state = State {
            learned_count,
            vocab_count,
            ..State::default()
        };
        refresh_preset_flags(&mut state, data_dir);
        Self {
            controller: Controller::default(),
            service: Service::new(move |g, e| post(Msg::Speech(SpeechMsg::Event(g, e)))),
            state,
            session_draft_version: 0,
            style: Arc::new(RwLock::new(loaded_style)),
            dictated_snapshot: String::new(),
            download_cancel: None,
            download_job_id: 0,
            style_epoch: 0,
            started_with_existing_draft: false,
            text_observe_unsaved: 0,
        }
    }
}

fn save_style_bg(data_dir: PathBuf, profile: SpeechStyleProfile) {
    std::thread::Builder::new()
        .name("nanatype-speech-style-save".into())
        .spawn(move || {
            let _ = profile.save(&data_dir);
        })
        .ok();
}

fn refresh_preset_flags(state: &mut State, data_dir: &Path) {
    state.preset_ready = [
        matches!(
            catalog::preset_status(data_dir, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Ready(_)
        ),
        matches!(
            catalog::preset_status(data_dir, SpeechModelPreset::WhisperBaseInt8),
            ModelStatus::Ready(_)
        ),
        matches!(
            catalog::preset_status(data_dir, SpeechModelPreset::Qwen3AsrInt8),
            ModelStatus::Ready(_)
        ),
    ];
}

impl App {
    pub(crate) fn speech_start(&mut self) {
        refresh_preset_flags(&mut self.session.speech.state, &self.shell.paths.data);
        self.enforce_speech_style_limits();
        if self.settings.speech.style.enabled
            && self.settings.speech.style.learn_from_text
            && self.settings.speech.style.learn_from_history
        {
            self.mine_speech_style_from_history();
        }
    }

    pub(crate) fn enforce_speech_style_limits(&mut self) {
        let max_vocab = self.settings.speech.style.max_vocab_size;
        let (learned_count, vocab_count, snapshot) = {
            let mut style = self
                .session
                .speech
                .style
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let changed = style.enforce_limits(max_vocab);
            (
                style.learned_replacements.len(),
                style.vocab_count(),
                changed.then(|| style.clone()),
            )
        };
        self.session.speech.state.learned_count = learned_count;
        self.session.speech.state.vocab_count = vocab_count;
        if let Some(profile) = snapshot {
            save_style_bg(self.shell.paths.data.clone(), profile);
        }
        self.publish_speech();
    }

    fn mine_speech_style_from_history(&self) {
        let data_dir = self.shell.paths.data.clone();
        let history_dir = data_dir.join(archive::DIR);
        let max_vocab = self.settings.speech.style.max_vocab_size;
        let now_ms = crate::clock::now_ms();
        let phrases: Vec<String> = self
            .settings
            .assets
            .phrases
            .iter()
            .map(|p| p.markup.clone())
            .collect();
        let epoch = self.session.speech.style_epoch;
        let current = self
            .session
            .speech
            .style
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        crate::bg::background("nanatype-speech-style", &self.ctx, move || {
            let mut profile = current;
            let mut own_lines = Vec::new();
            let sessions = archive::list(&history_dir);
            for session in sessions.into_iter().take(10) {
                if let Ok(records) = archive::load(&history_dir, &session.name) {
                    for rec in records {
                        if rec.source == Source::Own && !rec.text.trim().is_empty() {
                            own_lines.push(rec.text);
                            if own_lines.len() >= 2000 {
                                break;
                            }
                        }
                    }
                }
                if own_lines.len() >= 2000 {
                    break;
                }
            }
            profile.mine_history_lines(&own_lines, &phrases, max_vocab, now_ms);
            Msg::Speech(SpeechMsg::StyleMined(epoch, profile))
        });
    }

    pub(crate) fn publish_speech(&mut self) {
        let c = &self.session.speech.controller;
        self.session.speech.state.phase = c.phase;
        self.session.speech.state.partial.clone_from(&c.partial);
        self.session.speech.state.remaining = c.remaining;
        if self
            .ui
            .media
            .speech
            .with_untracked(|s| **s != self.session.speech.state)
        {
            self.ui
                .media
                .speech
                .set(Arc::new(self.session.speech.state.clone()));
            self.sync_tray();
        }
    }

    fn start_speech(&mut self) {
        if self.draft.fence.is_composing() {
            self.session.speech.state.error =
                Some(nanatype_speech::Error::key("speech-finish-edit"));
            self.publish_speech();
            return;
        }
        let existing_draft = !self.session.core.draft().is_blank();
        let generation = self.session.speech.controller.start(existing_draft);
        self.session.speech.started_with_existing_draft = existing_draft;
        self.session.speech.session_draft_version = self.draft.version();
        self.session.speech.dictated_snapshot.clear();
        self.session.speech.state.error = None;
        self.session.speech.state.backend = None;
        if self.session.speech.download_cancel.is_none() {
            self.session.speech.state.downloading = None;
        }
        self.session.speech.state.web_bridge_url = None;
        let language = self
            .settings
            .speech
            .language
            .clone()
            .unwrap_or_else(|| self.ui.locale.get_untracked().tag().to_string());
        self.session.speech.service.start(
            self.settings.speech.clone(),
            self.settings.update.proxy.clone(),
            language,
            self.shell.paths.data.clone(),
            self.session.speech.style.clone(),
            generation,
        );
        self.schedule_speech_tick(generation);
        self.publish_speech();
    }

    fn schedule_speech_tick(&self, generation: u64) {
        self.session.scheduler.post_after(
            Duration::from_millis(250),
            Msg::Speech(SpeechMsg::Tick(
                generation,
                self.session.speech.controller.revision,
            )),
        );
    }

    /// Called synchronously by input routing as well as semantic edit messages.
    pub(crate) fn speech_user_edit(&mut self) {
        if self.session.speech.controller.active()
            && (self.session.speech.controller.running() || !self.session.speech.service.stopped())
        {
            self.session.speech.service.stop();
            self.session.speech.controller.pause();
            self.session.speech.state.error = None;
            if self.session.speech.download_cancel.is_none() {
                self.session.speech.state.downloading = None;
            }
            self.session.speech.state.web_bridge_url = None;
            self.publish_speech();
        }
    }

    pub(crate) fn speech_sent(&mut self, automatic: bool, sent_plain: Option<String>) {
        if let Some(sent) = sent_plain {
            let trimmed = sent.trim().to_owned();
            let max_vocab = self.settings.speech.style.max_vocab_size;
            let now_ms = crate::clock::now_ms();
            let learn_text =
                self.settings.speech.style.enabled && self.settings.speech.style.learn_from_text;
            let learn_edits = !automatic
                && !self.session.speech.started_with_existing_draft
                && self.settings.speech.style.enabled
                && self.settings.speech.style.learn_from_edits
                && !self.session.speech.dictated_snapshot.is_empty();
            let (learned_count, vocab_count, edit_changed, text_changed, snapshot) = {
                let mut style = self
                    .session
                    .speech
                    .style
                    .write()
                    .unwrap_or_else(|e| e.into_inner());
                let text_changed = if learn_text {
                    style.observe_sent_text(&trimmed, max_vocab, now_ms)
                } else {
                    style.push_recent_line(&trimmed);
                    false
                };
                let edit_changed = if learn_edits {
                    style.learn_from_edit(
                        &self.session.speech.dictated_snapshot,
                        &trimmed,
                        max_vocab,
                        now_ms,
                    )
                } else {
                    false
                };
                let mut snap = None;
                if edit_changed
                    || (text_changed
                        && self.session.speech.text_observe_unsaved.saturating_add(1) >= 5)
                {
                    snap = Some(style.clone());
                }
                (
                    style.learned_replacements.len(),
                    style.vocab_count(),
                    edit_changed,
                    text_changed,
                    snap,
                )
            };
            self.session.speech.state.learned_count = learned_count;
            self.session.speech.state.vocab_count = vocab_count;
            if edit_changed || snapshot.is_some() {
                self.session.speech.text_observe_unsaved = 0;
            } else if text_changed {
                self.session.speech.text_observe_unsaved =
                    self.session.speech.text_observe_unsaved.saturating_add(1);
            }
            if let Some(profile) = snapshot {
                save_style_bg(self.shell.paths.data.clone(), profile);
            }
        }
        self.session.speech.dictated_snapshot.clear();
        self.session.speech.started_with_existing_draft = false;

        if !self.session.speech.controller.active() {
            self.publish_speech();
            return;
        }
        // Auto-send already established that the preceding utterances were final.
        // Any audio arriving while Core submits belongs to the next draft.
        let pending = if automatic {
            0
        } else {
            self.session.speech.service.activity().pending
        };
        if !self.session.speech.service.stopped()
            && !self.draft.fence.is_composing()
            && self.session.speech.controller.continue_after_send(pending)
        {
            self.session.speech.session_draft_version = self.draft.version();
            self.schedule_speech_tick(self.session.speech.controller.generation);
            self.publish_speech();
        } else {
            self.start_speech();
        }
    }

    pub(crate) fn speech_inventory(&self) {
        crate::bg::background("nanatype-speech-devices", &self.ctx, || {
            Msg::Speech(SpeechMsg::Inventory(nanatype_speech::inventory()))
        });
    }

    fn download_options(&self) -> DownloadOptions {
        DownloadOptions {
            source: self.settings.speech.download_source,
            proxy_or_mirror: self.settings.speech.download_proxy.clone(),
            fallback_proxy: self.settings.update.proxy.clone(),
        }
    }

    pub(crate) fn import_speech_archive(&mut self, path: PathBuf) {
        if self.session.speech.state.downloading.is_some() {
            return;
        }
        let preset = self.settings.speech.preset;
        self.session.speech.download_job_id = self.session.speech.download_job_id.wrapping_add(1);
        let job_id = self.session.speech.download_job_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.session.speech.download_cancel = Some(cancel.clone());
        self.session.speech.state.error = None;
        self.session.speech.state.downloading = Some(DownloadProgress {
            preset,
            stage: DownloadStage::Extracting,
            downloaded_bytes: 0,
            total_bytes: catalog::preset_estimated_bytes(preset),
            bytes_per_sec: 0,
            source_label: String::new(),
        });
        let data_dir = self.shell.paths.data.clone();
        let ctx = self.ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("nanatype-speech-import".into())
            .spawn(move || {
                let res =
                    download::import_preset_archive(&path, &data_dir, preset, &cancel).map(|_| ());
                ctx.dispatch(Msg::Speech(SpeechMsg::ImportFinished(job_id, preset, res)));
            });
        if let Err(e) = spawn {
            self.session.speech.download_cancel = None;
            self.session.speech.state.downloading = None;
            self.notice(e.to_string(), true);
        }
        self.publish_speech();
    }

    fn start_preset_download(&mut self, preset: SpeechModelPreset) {
        if self.session.speech.state.downloading.is_some() {
            return;
        }
        self.session.speech.download_job_id = self.session.speech.download_job_id.wrapping_add(1);
        let job_id = self.session.speech.download_job_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.session.speech.download_cancel = Some(cancel.clone());
        self.session.speech.state.error = None;
        self.session.speech.state.downloading = Some(DownloadProgress {
            preset,
            stage: DownloadStage::Probing,
            downloaded_bytes: 0,
            total_bytes: catalog::preset_estimated_bytes(preset),
            bytes_per_sec: 0,
            source_label: String::new(),
        });
        let data_dir = self.shell.paths.data.clone();
        let opts = self.download_options();
        let ctx = self.ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("nanatype-speech-download".into())
            .spawn(move || {
                let res =
                    download::ensure_preset_downloaded(&data_dir, preset, &opts, &cancel, |prog| {
                        ctx.dispatch(Msg::Speech(SpeechMsg::DownloadProgress(job_id, prog)));
                    })
                    .map(|_| ());
                ctx.dispatch(Msg::Speech(SpeechMsg::DownloadFinished(
                    job_id, preset, res,
                )));
            });
        if let Err(e) = spawn {
            self.session.speech.download_cancel = None;
            self.session.speech.state.downloading = None;
            self.notice(e.to_string(), true);
            self.publish_speech();
        }
    }

    pub(super) fn speech_msg(&mut self, msg: SpeechMsg) {
        match msg {
            SpeechMsg::Toggle => {
                if self.session.speech.controller.active() {
                    self.session.speech.service.stop();
                    self.session.speech.controller.stop();
                    self.session.speech.state.error = None;
                    if self.session.speech.download_cancel.is_none() {
                        self.session.speech.state.downloading = None;
                    }
                    self.session.speech.state.web_bridge_url = None;
                } else if self.session.speech.download_cancel.is_some() {
                    self.notice(self.ui.now_t("speech-downloading-busy"), false);
                } else {
                    self.start_speech();
                }
            }
            SpeechMsg::Resume => {
                if self.session.speech.download_cancel.is_some() {
                    self.notice(self.ui.now_t("speech-downloading-busy"), false);
                } else {
                    self.start_speech();
                }
            }
            SpeechMsg::Edit => self.speech_user_edit(),
            SpeechMsg::Refresh => {
                refresh_preset_flags(&mut self.session.speech.state, &self.shell.paths.data);
                self.speech_inventory();
            }
            SpeechMsg::Inventory(inventory) => self.session.speech.state.inventory = inventory,
            SpeechMsg::DownloadPreset(preset) => self.start_preset_download(preset),
            SpeechMsg::DeletePreset(preset) => {
                if self.session.speech.download_cancel.is_some() {
                    self.notice(self.ui.now_t("speech-downloading-busy"), false);
                    return;
                }
                if self.session.speech.controller.active() {
                    self.session.speech.service.stop();
                    self.session.speech.controller.stop();
                }
                if let Err(e) = catalog::delete_preset(&self.shell.paths.data, preset) {
                    let text = if e.detail.is_empty() {
                        self.ui.now_t(e.key)
                    } else {
                        format!("{}: {}", self.ui.now_t(e.key), e.detail)
                    };
                    self.notice(text, true);
                }
                refresh_preset_flags(&mut self.session.speech.state, &self.shell.paths.data);
            }
            SpeechMsg::CancelDownload => {
                self.session.speech.download_job_id =
                    self.session.speech.download_job_id.wrapping_add(1);
                if let Some(cancel) = self.session.speech.download_cancel.take() {
                    cancel.store(true, Ordering::Release);
                }
                if self.session.speech.controller.active() {
                    self.session.speech.service.stop();
                    self.session.speech.controller.stop();
                }
                self.session.speech.state.downloading = None;
            }
            SpeechMsg::DownloadProgress(job_id, prog) => {
                if job_id != self.session.speech.download_job_id {
                    return;
                }
                self.session.speech.state.downloading = Some(prog);
            }
            SpeechMsg::DownloadFinished(job_id, _preset, result) => {
                if job_id != self.session.speech.download_job_id {
                    return;
                }
                self.session.speech.download_cancel = None;
                self.session.speech.state.downloading = None;
                refresh_preset_flags(&mut self.session.speech.state, &self.shell.paths.data);
                match result {
                    Ok(()) => self.notice(self.ui.now_t("speech-download-success"), false),
                    Err(err) if err.key != "speech-download-cancelled" => {
                        let msg = if err.detail.is_empty() {
                            self.ui.now_t(err.key)
                        } else {
                            format!("{}: {}", self.ui.now_t(err.key), err.detail)
                        };
                        self.notice(msg, true);
                    }
                    Err(_) => {}
                }
            }
            SpeechMsg::ImportFinished(job_id, _preset, result) => {
                if job_id != self.session.speech.download_job_id {
                    return;
                }
                self.session.speech.download_cancel = None;
                self.session.speech.state.downloading = None;
                refresh_preset_flags(&mut self.session.speech.state, &self.shell.paths.data);
                match result {
                    Ok(()) => self.notice(self.ui.now_t("speech-import-success"), false),
                    Err(err) if err.key != "speech-download-cancelled" => {
                        let msg = if err.detail.is_empty() {
                            self.ui.now_t(err.key)
                        } else {
                            format!("{}: {}", self.ui.now_t(err.key), err.detail)
                        };
                        self.notice(msg, true);
                    }
                    Err(_) => {}
                }
            }
            SpeechMsg::RefreshStyleFromHistory => self.mine_speech_style_from_history(),
            SpeechMsg::StyleMined(epoch, mined) => {
                if epoch != self.session.speech.style_epoch {
                    return;
                }
                let max_vocab = self.settings.speech.style.max_vocab_size;
                let (learned_count, vocab_count, snapshot) = {
                    let mut guard = self
                        .session
                        .speech
                        .style
                        .write()
                        .unwrap_or_else(|e| e.into_inner());
                    let before = guard.clone();
                    guard.merge_mined(&mined, max_vocab);
                    let changed = *guard != before;
                    (
                        guard.learned_replacements.len(),
                        guard.vocab_count(),
                        changed.then(|| guard.clone()),
                    )
                };
                self.session.speech.state.learned_count = learned_count;
                self.session.speech.state.vocab_count = vocab_count;
                if let Some(snapshot) = snapshot {
                    save_style_bg(self.shell.paths.data.clone(), snapshot);
                }
            }
            SpeechMsg::ClearLearnedStyle => {
                self.session.speech.style_epoch = self.session.speech.style_epoch.wrapping_add(1);
                let fresh = {
                    let mut guard = self
                        .session
                        .speech
                        .style
                        .write()
                        .unwrap_or_else(|e| e.into_inner());
                    *guard = SpeechStyleProfile::default();
                    guard.clone()
                };
                self.session.speech.state.learned_count = 0;
                self.session.speech.state.vocab_count = 0;
                self.session.speech.text_observe_unsaved = 0;
                save_style_bg(self.shell.paths.data.clone(), fresh);
            }
            SpeechMsg::OpenWebBridge => {
                if let Some(url) = &self.session.speech.state.web_bridge_url {
                    crate::services::open_url(url);
                }
            }
            SpeechMsg::Event(generation, event) => {
                if generation != self.session.speech.controller.generation
                    || !self.session.speech.controller.running()
                {
                    return;
                }
                // A draft mutation or active IME composition fences off dictation writes.
                if !self
                    .draft
                    .fence
                    .allows_dictation(self.session.speech.session_draft_version)
                {
                    self.speech_user_edit();
                    return;
                }
                match event {
                    Event::Downloading(prog) => {
                        if self.session.speech.download_cancel.is_none() {
                            self.session.speech.state.downloading = Some(prog);
                        }
                    }
                    Event::WebBridge(url) => {
                        crate::services::open_url(&url);
                        self.session.speech.state.web_bridge_url = Some(url);
                    }
                    Event::Ready(backend) => {
                        if self.session.speech.download_cancel.is_none() {
                            self.session.speech.state.downloading = None;
                        }
                        self.session.speech.state.backend = Some(backend);
                        self.session.speech.controller.phase = Phase::Listening;
                        refresh_preset_flags(
                            &mut self.session.speech.state,
                            &self.shell.paths.data,
                        );
                    }
                    Event::Pending(id) => self.session.speech.controller.pending(id),
                    Event::Partial(id, text) => {
                        if self.session.speech.controller.accepts_partial(id) {
                            self.session.speech.controller.partial = text;
                        }
                    }
                    Event::Final(id, text) => {
                        for text in self.session.speech.controller.final_text(id, text) {
                            append_snapshot(&mut self.session.speech.dictated_snapshot, &text);
                            let doc = append_plain(self.session.core.draft(), &text);
                            self.set_draft(doc, self.session.core.draft_meta());
                        }
                        self.session.speech.session_draft_version = self.draft.version();
                    }
                    Event::Stopped => {
                        if self.session.speech.download_cancel.is_none() {
                            self.session.speech.state.downloading = None;
                        }
                        self.session.speech.state.web_bridge_url = None;
                        self.session.speech.service.stop();
                        self.session.speech.controller.stop();
                    }
                    Event::Error(error) => {
                        if self.session.speech.download_cancel.is_none() {
                            self.session.speech.state.downloading = None;
                        }
                        self.session.speech.state.web_bridge_url = None;
                        self.session.speech.service.stop();
                        self.session.speech.controller.fail();
                        self.session.speech.state.error = Some(error);
                    }
                }
            }
            SpeechMsg::Tick(generation, revision) => {
                if generation != self.session.speech.controller.generation
                    || revision != self.session.speech.controller.revision
                    || !self.session.speech.controller.running()
                {
                    return;
                }
                if !self
                    .draft
                    .fence
                    .allows_dictation(self.session.speech.session_draft_version)
                {
                    self.speech_user_edit();
                    return;
                }
                // A worker failure invalidates auto-send before its error message reaches UI.
                if self.session.speech.service.stopped() {
                    return;
                }
                let send = self.session.speech.controller.tick(
                    self.settings.speech.mode,
                    self.settings.speech.silence_seconds,
                    Instant::now(),
                    self.session.speech.service.activity(),
                );
                if send {
                    // run() performs all existing synchronization/peer validation. A successful
                    // send advances the draft revision while keeping idle capture alive.
                    self.run_command(nanatype_core::Cmd::Send, true);
                    if self.session.speech.controller.generation == generation
                        && self.session.speech.controller.revision == revision
                    {
                        self.session.speech.service.stop();
                        self.session.speech.controller.pause();
                    }
                } else {
                    self.schedule_speech_tick(generation);
                }
            }
        }
        self.publish_speech();
    }
}

fn append_snapshot(snapshot: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let spacing = snapshot
        .chars()
        .last()
        .zip(text.chars().next())
        .is_some_and(|(a, b)| a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric());
    if spacing {
        snapshot.push(' ');
    }
    snapshot.push_str(text);
}

/// Append document nodes, never parse the recognizer's text as markup.
fn append_plain(draft: &nanatype_model::Document, text: &str) -> nanatype_model::Document {
    let mut doc = draft.clone();
    let text = text.trim();
    if text.is_empty() {
        return doc;
    }
    let previous = doc.plain_text();
    let spacing = previous
        .chars()
        .last()
        .zip(text.chars().next())
        .is_some_and(|(a, b)| a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric());
    let fragment =
        nanatype_model::Document::plain(&format!("{}{text}", if spacing { " " } else { "" }));
    let mut paragraphs = fragment.paragraphs.into_iter();
    if let Some(first) = paragraphs.next() {
        if let Some(last) = doc.paragraphs.last_mut() {
            last.inlines.extend(first.inlines);
        } else {
            doc.paragraphs.push(first);
        }
    }
    doc.paragraphs.extend(paragraphs);
    doc.normalize();
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dictated_markup_is_literal_and_existing_styles_survive() {
        let draft = nanatype_markup::parse("[b]hello[/b]").doc;
        let doc = append_plain(&draft, "[pause][img=secret]");
        assert_eq!(doc.plain_text(), "hello[pause][img=secret]");
        let source = nanatype_markup::serialize(&doc);
        assert!(source.contains("[b]hello[/b]"));
        assert_eq!(nanatype_markup::parse(&source).doc, doc);
    }
    #[test]
    fn multilingual_append_and_newlines_preserve_text() {
        assert_eq!(
            append_plain(&nanatype_model::Document::plain("hello"), "world").plain_text(),
            "hello world"
        );
        assert_eq!(
            append_plain(&nanatype_model::Document::plain("你好"), "世界\nこんにちは").plain_text(),
            "你好世界\nこんにちは"
        );
    }

    #[test]
    fn preset_ready_tracks_all_three_presets() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path();
        let wb_dir = catalog::preset_dir(data_dir, SpeechModelPreset::WhisperBaseInt8);
        std::fs::create_dir_all(&wb_dir).unwrap();
        std::fs::write(wb_dir.join("base-encoder.int8.onnx"), b"enc").unwrap();
        std::fs::write(wb_dir.join("base-decoder.int8.onnx"), b"dec").unwrap();
        std::fs::write(wb_dir.join("base-tokens.txt"), b"tok").unwrap();

        let speech = Speech::new(data_dir, |_| {});
        assert!(
            !speech
                .state
                .preset_is_ready(SpeechModelPreset::SenseVoiceInt8)
        );
        assert!(
            speech
                .state
                .preset_is_ready(SpeechModelPreset::WhisperBaseInt8)
        );
        assert!(
            !speech
                .state
                .preset_is_ready(SpeechModelPreset::Qwen3AsrInt8)
        );
    }
}
