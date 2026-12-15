//! The NanaUI host program: owns one document per window and routes window
//! events, input and messages to [`App`].

mod editor_bridge;
mod input_router;
mod overlay;
mod theme_env;
mod viewport_sync;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use nana_ui::runtime::view::{entity_ref, with_refs};
use nana_ui::runtime::{DocumentId, Entity, FrameworkError, RuntimeDocument, ToastStack};
use nana_ui::{
    CompiledTheme, DocumentAccessError, FrameDemand, GpuBackendPolicy, MaterialEffect, RoutedInput,
    RuntimeProgram, RuntimeProgramContext, RuntimeProgramUpdate,
};
use nana_ui_platform::host::WindowCommand;
use nana_ui_platform::{WindowEvent, WindowId};

use crate::app::App;
use crate::clock;
use crate::msg::{HostMsg, Msg, StickerMsg, WindowMsg};
use crate::ui::overflow;
use crate::ui::{dialogue, history, input, quick, settings, tray_hint};
use crate::windows::WindowKind;

use editor_bridge::EditorBridge;
use theme_env::ThemeEnv;
use viewport_sync::ViewportSync;

pub struct Host {
    app: App,
    perf: Option<crate::perf::Recorder>,
    docs: HashMap<WindowId, RuntimeDocument>,
    editor: EditorBridge,
    theme_env: ThemeEnv,
    viewport: ViewportSync,
    quick_field: Option<Entity<nana_ui::runtime::TextInput>>,
    history_search_open: bool,
    danmaku_search_open: bool,
    last_chat_target: Option<u64>,
    stickers: crate::stickers::playback::Playback,
    sticker_gate: StickerGate,
    last_keystroke: Option<(Instant, bool)>,
}

/// Tracks per-window visibility, minimization, and unsubmitted GPU uploads so
/// sticker animations do not enqueue `write_texture` work for windows that are
/// not currently presenting or producing an active background output.
#[derive(Default)]
struct StickerGate {
    hidden: HashSet<WindowId>,
    minimized: HashSet<WindowId>,
    submit_pending: HashSet<WindowId>,
}

impl StickerGate {
    fn can_advance(&self, id: WindowId, input_hidden: bool, while_hidden_output: bool) -> bool {
        if self.submit_pending.contains(&id) {
            return false;
        }
        let hidden = self.hidden.contains(&id) || input_hidden;
        let minimized = self.minimized.contains(&id);
        if hidden || minimized {
            while_hidden_output
        } else {
            true
        }
    }

    fn update_minimized(&mut self, id: WindowId, physical_size: (u32, u32)) {
        let minimized = physical_size.0 == 0 || physical_size.1 == 0;
        if minimized {
            self.minimized.insert(id);
        } else if self.minimized.remove(&id) {
            self.submit_pending.remove(&id);
        }
    }

    fn set_visibility(&mut self, id: WindowId, hidden: bool) {
        if hidden {
            self.hidden.insert(id);
        } else {
            self.hidden.remove(&id);
            self.submit_pending.remove(&id);
        }
    }

    fn mark_uploaded(&mut self, id: WindowId) {
        self.submit_pending.insert(id);
    }

    fn mark_presented(&mut self, id: WindowId) {
        self.submit_pending.remove(&id);
        self.hidden.remove(&id);
        self.minimized.remove(&id);
    }

    fn mark_output_frame(&mut self, id: WindowId) {
        self.submit_pending.remove(&id);
    }

    fn clear_window(&mut self, id: WindowId) {
        self.hidden.remove(&id);
        self.minimized.remove(&id);
        self.submit_pending.remove(&id);
    }

    fn clear_pending(&mut self) {
        self.submit_pending.clear();
    }
}

/// Application-clock work is separate from rendering-only work (GPU sweep,
/// compositor tracks and the text follower). Recompute at each callback.
#[derive(Default)]
struct FramePolicy {
    clock: Option<nana_ui::runtime::view::Signal<u64>>,
    tick_clock: bool,
    demand: FrameDemand,
}

impl FramePolicy {
    fn advance(&self, now: u64, changed: bool) {
        if (self.tick_clock || changed)
            && let Some(clock) = self.clock
        {
            clock.set_if_changed(now);
        }
    }
}

/// The skin frame rate setting, within the rates it offers.
fn skin_fps(ui: crate::ui::Ui) -> u32 {
    let [slow, fast] = nanatype_settings::SKIN_FRAME_RATES;
    let rate = ui.settings.with_untracked(|s| s.skin.frame_rate);
    if rate > slow { fast } else { slow }
}

fn max_frame_rate(kind: Option<WindowKind>) -> Option<NonZeroU32> {
    match kind {
        Some(WindowKind::History | WindowKind::Danmaku) => {
            Some(NonZeroU32::new(HISTORY_FPS).expect("non-zero"))
        }
        _ => None,
    }
}

const HISTORY_FPS: u32 = 60;

fn frame_policy(
    ui: crate::ui::Ui,
    kind: Option<WindowKind>,
    now: u64,
    follow: &overflow::Follow,
    pager: &overflow::Pager,
) -> FramePolicy {
    let skin_fps = skin_fps(ui);
    let (clock, tick_clock, render_only, next_at, fps) = match kind {
        Some(WindowKind::Display | WindowKind::Lyrics) => {
            let lyrics = kind == Some(WindowKind::Lyrics);
            let stage = if lyrics { ui.lyrics_display() } else { *ui };
            let scene = dialogue::frame_demand(stage, now);
            let follow_wants = follow.wants_frame() || (!lyrics && pager.wants_frame());
            let follow_next = follow.next_line_at();
            let next_at = match (scene.next_at, follow_next) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let marquee = crate::ui::scene::renderer::marquees_live()
                && !stage.reduced_motion.get_untracked();
            (
                stage.now,
                scene.tick_clock || marquee,
                scene.render_only || follow_wants,
                next_at,
                skin_fps,
            )
        }
        Some(WindowKind::History | WindowKind::Danmaku) => {
            if kind == Some(WindowKind::Danmaku)
                && !ui.settings.with_untracked(|s| s.history.chat.separate)
            {
                return FramePolicy::default();
            }
            let stage = if kind == Some(WindowKind::Danmaku) {
                ui.danmaku_log()
            } else {
                *ui
            };
            let scene = history::frame_demand(stage, now);
            (
                stage.history_now,
                scene.tick_clock,
                scene.render_only,
                scene.next_at,
                HISTORY_FPS,
            )
        }
        Some(WindowKind::Settings) => {
            let preview = crate::ui::preview::animating(*ui, now);
            (
                ui.settings_ui.pulse_ms,
                settings::links_pulsing(ui),
                preview,
                crate::ui::preview::playback_deadline(*ui, now),
                if preview { skin_fps } else { 30 },
            )
        }
        Some(WindowKind::Input) => {
            use crate::ui::shader_effects::Wake;
            let wake = crate::ui::shader_effects::input_wake(*ui);
            return FramePolicy {
                clock: None,
                tick_clock: false,
                demand: match wake {
                    Wake::Continuous => {
                        FrameDemand::Continuous(NonZeroU32::new(skin_fps).expect("non-zero"))
                    }
                    Wake::At(at) => FrameDemand::At(clock::instant(at)),
                    Wake::Idle => FrameDemand::OnDemand,
                },
            };
        }
        _ => return FramePolicy::default(),
    };
    FramePolicy {
        clock: Some(clock),
        tick_clock,
        demand: if tick_clock || render_only {
            FrameDemand::Continuous(NonZeroU32::new(fps).expect("non-zero"))
        } else {
            next_at.map_or(FrameDemand::OnDemand, |at| {
                FrameDemand::At(clock::instant(at))
            })
        },
    }
}

fn custom_frame_policy(ui: crate::ui::Ui, now: u64) -> FramePolicy {
    let fps = skin_fps(ui);
    let disp = dialogue::frame_demand(*ui, now);
    let lyr = dialogue::frame_demand(ui.lyrics_display(), now);
    let media_playing = ui.media_scene.with_untracked(|m| m.playing);
    // A marquee moves by the clock, so it needs one every frame.
    let marquee = crate::ui::scene::renderer::marquees_live() && !ui.reduced_motion.get_untracked();
    let tick_clock = disp.tick_clock || lyr.tick_clock || media_playing || marquee;
    let render_only = disp.render_only || lyr.render_only;
    let next_at = match (disp.next_at, lyr.next_at) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    FramePolicy {
        clock: Some(ui.now),
        tick_clock,
        demand: if tick_clock || render_only {
            FrameDemand::Continuous(NonZeroU32::new(fps).expect("non-zero"))
        } else {
            next_at.map_or(FrameDemand::OnDemand, |at| {
                FrameDemand::At(clock::instant(at))
            })
        },
    }
}

/// Read a window's native handle on a managed background worker and post it as `msg`.
fn post_native_handle(
    handle: nana_ui::WindowHandle,
    ctx: &RuntimeProgramContext<Msg>,
    msg: fn(isize) -> Msg,
) {
    crate::bg::background("native-handle", ctx, move || {
        let hwnd = handle
            .with_native_handle(|h| match h.as_raw() {
                #[cfg(windows)]
                raw_window_handle::RawWindowHandle::Win32(w) => w.hwnd.get(),
                #[cfg(target_os = "macos")]
                raw_window_handle::RawWindowHandle::AppKit(w) => w.ns_view.as_ptr() as isize,
                _ => 0,
            })
            .wait()
            .unwrap_or(0);
        msg(hwnd)
    });
}

impl Host {
    #[cfg(windows)]
    fn prepare_outputs(&mut self, context: &RuntimeProgramContext<Msg>) {
        self.app.note_gpu(context.gpu());
        let locale = self.app.ui.locale.get_untracked();
        let sizes = self.app.ui.status.runtime_output_sizes.get_untracked();
        self.app.shell.output.prepare(
            &self.app.settings,
            &sizes,
            context.gpu(),
            locale,
            self.app.ui.status.output,
        );
        if let Some(at) = self.app.shell.output.take_cleanup_schedule() {
            self.app.session.scheduler.output_cleanup(at);
        }
    }

    fn finish(&mut self) -> RuntimeProgramUpdate {
        for message in crate::ui::settle_effects() {
            self.app.notice(message, true);
        }
        self.app
            .ui
            .shader_epoch
            .set_if_changed(crate::ui::shader_effects::policy_epoch());
        self.editor.drive(&mut self.app, &mut self.docs);
        if let Some(doc) = self.docs.get_mut(&WindowKind::Input.id()) {
            crate::ui::danmaku::sync_chat_target(self.app.ui, doc, &mut self.last_chat_target);
            crate::ui::input::onboarding::sync_anchors(self.app.ui, doc);
        }
        self.focus_quick();
        if let Some(doc) = self.docs.get_mut(&WindowKind::History.id()) {
            history::focus_search(*self.app.ui, doc, &mut self.history_search_open);
        }
        if let Some(doc) = self.docs.get_mut(&WindowKind::Danmaku.id()) {
            history::focus_search(
                self.app.ui.danmaku_log(),
                doc,
                &mut self.danmaku_search_open,
            );
        }
        self.theme_env.sync_doc_env(&mut self.docs, &self.app);
        let input_visible = self.app.input_visible();
        self.theme_env
            .show_toasts(&mut self.docs, &mut self.app.shell.toasts, input_visible);
        let mut result = self.app.update_result();
        result.redraw = pending_redraw(&self.docs);
        result
    }

    /// Put the caret in the quick bar once it is summoned (and mounted).
    fn focus_quick(&mut self) {
        if !self.app.shell.quick.take_focus() {
            return;
        }
        let (Some(field), Some(doc)) =
            (self.quick_field, self.docs.get_mut(&WindowKind::Quick.id()))
        else {
            return;
        };
        let document = doc.document();
        let cx = doc.context_mut();
        let _ = cx.flush_reactive();
        let _ = cx.focus_node(document, field.stable_id());
    }

    fn sticker_can_advance(&self, id: WindowId) -> bool {
        let input_hidden =
            WindowKind::from_id(id) == Some(WindowKind::Input) && !self.app.input_visible();
        let while_hidden_output = self
            .window_output(id)
            .is_some_and(|config| config.while_hidden && !config.suspended);
        self.sticker_gate
            .can_advance(id, input_hidden, while_hidden_output)
    }

    fn mount_custom(&mut self, id: WindowId, custom_id: String) -> Result<(), String> {
        let doc_id = DocumentId::new(id.0 + 1).ok_or("document id")?;
        let mut doc = RuntimeDocument::new(doc_id);
        let ui = self.app.ui;
        self.theme_env
            .init_output_window_theme(id, &mut doc, &self.app);
        let context = doc.context_mut();
        crate::apply_locale(context, ui.locale.get_untracked());
        context
            .mount_view_root(doc_id, move || {
                crate::ui::scene::custom_overlay_window(ui, custom_id)
            })
            .map_err(|e| e.to_string())?;
        self.theme_env.invalidate_doc_env(id);
        self.docs.insert(id, doc);
        Ok(())
    }

    fn mount(&mut self, id: WindowId, kind: WindowKind) -> Result<(), String> {
        let doc_id = DocumentId::new(id.0 + 1).ok_or("document id")?;
        let mut doc = RuntimeDocument::new(doc_id);
        let ui = self.app.ui;
        self.theme_env
            .init_window_theme(id, kind, &mut doc, &self.app);
        let context = doc.context_mut();
        crate::apply_locale(context, ui.locale.get_untracked());
        let err = |e: FrameworkError| e.to_string();
        match kind {
            WindowKind::Display => {
                context
                    .mount_view_root(doc_id, move || crate::ui::scene::display_window(ui))
                    .map_err(err)?;
            }
            WindowKind::Lyrics => {
                context
                    .mount_view_root(doc_id, move || crate::ui::scene::lyrics_window(ui))
                    .map_err(err)?;
            }
            WindowKind::History => {
                context
                    .mount_view_root(doc_id, move || crate::ui::scene::history_window(ui))
                    .map_err(err)?;
            }
            WindowKind::Danmaku => {
                context
                    .mount_view_root(doc_id, move || crate::ui::scene::danmaku_window(ui))
                    .map_err(err)?;
            }
            WindowKind::Script => {
                context
                    .mount_view_root(doc_id, move || input::script_window(ui))
                    .map_err(err)?;
            }
            WindowKind::Settings => {
                let (_, stack) = context
                    .mount_view_root(doc_id, move || {
                        let stack = entity_ref::<ToastStack>();
                        let view =
                            crate::ui::feedback::with_toasts(settings::settings_window(ui), stack);
                        with_refs(view, stack)
                    })
                    .map_err(err)?;
                self.theme_env.register_toasts(id, stack);
            }
            WindowKind::Quick => {
                let (_, field) = context
                    .mount_view_root(doc_id, move || quick::quick_window(ui))
                    .map_err(err)?;
                let post = self.app.ctx.clone();
                context
                    .on_key(field, move |key: &nana_ui::KeyInput| {
                        if let Some(message) = input_router::quick_key(key)
                            .or_else(|| input_router::quick_send_key(key, ui))
                        {
                            post.dispatch(message);
                            true
                        } else {
                            false
                        }
                    })
                    .map_err(err)?;
                self.quick_field = Some(field);
            }
            WindowKind::TrayHint => {
                context
                    .mount_view_root(doc_id, move || tray_hint::tray_hint_window(ui))
                    .map_err(err)?;
            }
            WindowKind::Input => {
                let (_, (editor, stack)) = context
                    .mount_view_root(doc_id, move || input::input_window(ui))
                    .map_err(err)?;
                context
                    .on_key(
                        editor,
                        input_router::key_policy(
                            self.app.ctx.clone(),
                            ui,
                            self.app.hotkey_input.clone(),
                        ),
                    )
                    .map_err(err)?;
                self.editor.set_input_entities(editor);
                self.theme_env.register_toasts(id, stack);
            }
        }
        self.theme_env.invalidate_doc_env(id);
        self.docs.insert(id, doc);
        Ok(())
    }
}

impl RuntimeProgram for Host {
    type Message = Msg;
    type Error = String;

    fn initialize(context: &RuntimeProgramContext<Msg>) -> Result<(Self, Vec<Msg>), String> {
        // Windows keep presenting while a light plays, so its pipeline can
        // compile without holding the first frame that draws one.
        crate::ui::text_light::compile_off_thread();
        let app = App::new(context);
        let mut host = Self {
            app,
            perf: crate::perf::Recorder::from_env(),
            docs: HashMap::new(),
            editor: EditorBridge::default(),
            theme_env: ThemeEnv::default(),
            viewport: ViewportSync::default(),
            quick_field: None,
            history_search_open: false,
            danmaku_search_open: false,
            last_chat_target: None,
            stickers: Default::default(),
            sticker_gate: StickerGate::default(),
            last_keystroke: None,
        };
        host.stickers.ensure_window(
            WindowKind::Input.id(),
            context.gpu(),
            host.app.ui.reduced_motion.get_untracked(),
        );
        host.mount(WindowKind::Input.id(), WindowKind::Input)?;
        Ok((host, Vec::new()))
    }

    fn with_document<R>(
        &self,
        id: WindowId,
        f: impl FnOnce(&RuntimeDocument) -> R,
    ) -> Result<Option<R>, DocumentAccessError> {
        Ok(self.docs.get(&id).map(f))
    }

    fn with_document_mut<R>(
        &mut self,
        id: WindowId,
        f: impl FnOnce(&mut RuntimeDocument) -> R,
    ) -> Result<Option<R>, DocumentAccessError> {
        Ok(self.docs.get_mut(&id).map(f))
    }

    fn update(
        &mut self,
        message: Msg,
        context: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        if let Msg::Window(WindowMsg::SetInputPopup(panel)) = &message {
            if self.app.ui.input.popup.get_untracked() == *panel {
                return RuntimeProgramUpdate::default();
            }
            self.app.set_input_popup(*panel);
            return RuntimeProgramUpdate::redraw(WindowKind::Input.id());
        }
        if matches!(&message, Msg::Window(WindowMsg::SaveGeometry)) {
            self.app.shell.geometry_save_scheduled = false;
            self.app.save_geometry();
            return RuntimeProgramUpdate::default();
        }
        if matches!(&message, Msg::Window(WindowMsg::HideInput)) {
            self.editor.clear_menu(&mut self.docs);
        }
        match message {
            Msg::Host(HostMsg::EditorContext { x, y, keyboard }) => {
                self.editor
                    .open_menu(&mut self.docs, self.app.ui, x, y, keyboard)
            }
            Msg::Host(HostMsg::EditorAction { action }) => {
                self.editor
                    .handle_action(&mut self.app, &mut self.docs, action)
            }
            Msg::Host(HostMsg::ToastDismissed(kind, toast)) => {
                self.theme_env.dismiss_toast(&mut self.docs, kind, toast)
            }
            other => self.app.update(other),
        }
        #[cfg(windows)]
        self.prepare_outputs(context);
        self.stickers
            .sync_catalog(context.gpu(), self.app.ui.reduced_motion.get_untracked());
        if self.stickers.take_rebuild() {
            context.dispatch(Msg::Sticker(StickerMsg::AssetsChanged));
        }
        self.finish()
    }

    fn gpu_backend_policy() -> GpuBackendPolicy {
        GpuBackendPolicy::CompositionCapable
    }

    fn theme(&self) -> Arc<CompiledTheme> {
        self.app.appearance.theme.clone()
    }

    fn window_material_mode_for(&self, id: WindowId) -> MaterialEffect {
        if let Some(kind) = WindowKind::from_id(id) {
            return kind.material_for(&self.app.settings);
        }
        if let Some(custom_id) = self.app.shell.windows.custom_id_for_window(id) {
            let chroma = self
                .app
                .settings
                .overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .is_some_and(|c| {
                    matches!(
                        c.overlay.background,
                        nanatype_settings::CaptureBackground::Chroma { .. }
                    )
                });
            if crate::windows::debug_opaque() || chroma {
                MaterialEffect::Solid
            } else {
                MaterialEffect::Transparent
            }
        } else {
            MaterialEffect::Solid
        }
    }

    fn appearance_backdrop_opacity_for(&self, id: WindowId) -> f32 {
        match WindowKind::from_id(id) {
            Some(WindowKind::Input) if crate::windows::input_is_translucent(&self.app.settings) => {
                0.0
            }
            Some(
                WindowKind::Input
                | WindowKind::Settings
                | WindowKind::Script
                | WindowKind::Quick
                | WindowKind::TrayHint,
            ) => 1.0,
            _ => 0.0,
        }
    }

    fn initialize_window(
        &mut self,
        id: WindowId,
        context: &RuntimeProgramContext<Msg>,
    ) -> Result<(), String> {
        if self.docs.contains_key(&id) {
            return Ok(());
        }
        if let Some(kind) = WindowKind::from_id(id) {
            self.stickers.ensure_window(
                id,
                context.gpu(),
                self.app.ui.reduced_motion.get_untracked(),
            );
            return self.mount(id, kind);
        }
        let custom_id = self
            .app
            .shell
            .windows
            .custom_id_for_window(id)
            .map(str::to_owned)
            .ok_or_else(|| format!("unknown window {id:?}"))?;
        self.stickers.ensure_window(
            id,
            context.gpu(),
            self.app.ui.reduced_motion.get_untracked(),
        );
        self.mount_custom(id, custom_id)
    }

    fn discard_window(&mut self, id: WindowId) {
        self.sticker_gate.clear_window(id);
        self.stickers.discard(id);
        self.docs.remove(&id);
        self.theme_env.remove_window(id);
        crate::ui::collect_effect_garbage();
    }

    fn window_event(
        &mut self,
        event: WindowEvent,
        context: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        match event {
            WindowEvent::Ready { id, geometry } => {
                self.sticker_gate
                    .update_minimized(id, geometry.physical_size);
                if let Some(kind) = WindowKind::from_id(id) {
                    let handle = context.window();
                    self.app.shell.windows.ready(kind, handle.clone());
                    if kind == WindowKind::Settings {
                        self.app.tint_captions();
                    }
                    self.app.apply_zoom(kind);
                    if matches!(
                        kind,
                        WindowKind::Display
                            | WindowKind::Lyrics
                            | WindowKind::History
                            | WindowKind::Danmaku
                            | WindowKind::Quick
                            | WindowKind::TrayHint
                    ) {
                        self.app.shell.commands.push(
                            WindowCommand::SetNativeWindowControlsVisible {
                                id,
                                visible: false,
                                duration: std::time::Duration::ZERO,
                            },
                        );
                    }
                    self.app.shell.windows.record_geometry(kind, geometry);
                    if kind == WindowKind::Input {
                        nanatype_diag::event!(
                            crate::diag::INPUT_READY,
                            since_launch_ms = crate::clock::now_ms()
                        );
                        self.app.sync_input_edge_snap();
                        post_native_handle(handle, &self.app.ctx, Msg::InputHwnd);
                    } else if kind == WindowKind::Quick {
                        post_native_handle(handle, &self.app.ctx, Msg::QuickHwnd);
                    }
                } else if let Some(custom_id) = self
                    .app
                    .shell
                    .windows
                    .custom_id_for_window(id)
                    .map(str::to_owned)
                {
                    let handle = context.window();
                    self.app.shell.windows.custom_ready(&custom_id, handle);
                    self.app
                        .shell
                        .commands
                        .push(WindowCommand::SetNativeWindowControlsVisible {
                            id,
                            visible: false,
                            duration: std::time::Duration::ZERO,
                        });
                    self.app
                        .shell
                        .windows
                        .record_custom_geometry(&custom_id, geometry);
                    self.app.ui.custom_overlay_sizes.update(|sizes| {
                        let map = Arc::make_mut(sizes);
                        map.insert(
                            custom_id,
                            [geometry.logical_size.0, geometry.logical_size.1],
                        );
                    });
                }
            }
            WindowEvent::FocusChanged { id, focused } => {
                if !focused && id == WindowKind::Quick.id() && self.app.shell.quick.is_visible() {
                    self.app.hide_quick_preserving_draft();
                }
            }
            WindowEvent::Moved { id, geometry } => {
                if let Some(kind) = WindowKind::from_id(id) {
                    let size_changed =
                        viewport_sync::record_overlay_move_or_resize(&mut self.app, kind, geometry);
                    if kind == WindowKind::Input {
                        self.app.on_input_moved(geometry);
                    }
                    if !size_changed {
                        self.app.schedule_geometry_save();
                        return RuntimeProgramUpdate::default();
                    }
                } else if let Some(custom_id) = self
                    .app
                    .shell
                    .windows
                    .custom_id_for_window(id)
                    .map(str::to_owned)
                {
                    let (w, h) = geometry.logical_size;
                    let prev_size = self
                        .app
                        .shell
                        .windows
                        .custom_frame(&custom_id)
                        .map(|f| (f.w as f32, f.h as f32));
                    self.app
                        .shell
                        .windows
                        .record_custom_geometry(&custom_id, geometry);
                    self.app.ui.custom_overlay_sizes.update(|sizes| {
                        let map = Arc::make_mut(sizes);
                        map.insert(custom_id.clone(), [w, h]);
                    });
                    let size_changed = prev_size
                        .is_some_and(|(pw, ph)| (pw - w).abs() > 1.0 || (ph - h).abs() > 1.0);
                    if size_changed {
                        self.app.edit(|s| {
                            if let Some(cfg) =
                                s.overlays.custom.iter_mut().find(|c| c.id == custom_id)
                                && cfg.overlay.lock != nanatype_settings::Lock::Locked
                            {
                                cfg.overlay.size = Some([w, h]);
                            }
                        });
                    }
                    self.app.schedule_geometry_save();
                    return RuntimeProgramUpdate::default();
                } else {
                    return RuntimeProgramUpdate::default();
                }
            }
            WindowEvent::Resized { id, geometry } => {
                self.sticker_gate
                    .update_minimized(id, geometry.physical_size);
                if let Some(kind) = WindowKind::from_id(id) {
                    viewport_sync::record_overlay_move_or_resize(&mut self.app, kind, geometry);
                } else if let Some(custom_id) = self
                    .app
                    .shell
                    .windows
                    .custom_id_for_window(id)
                    .map(str::to_owned)
                {
                    let (w, h) = geometry.logical_size;
                    self.app
                        .shell
                        .windows
                        .record_custom_geometry(&custom_id, geometry);
                    self.app.ui.custom_overlay_sizes.update(|sizes| {
                        let map = Arc::make_mut(sizes);
                        map.insert(custom_id.clone(), [w, h]);
                    });
                    self.app.edit(|s| {
                        if let Some(cfg) = s.overlays.custom.iter_mut().find(|c| c.id == custom_id)
                            && cfg.overlay.lock != nanatype_settings::Lock::Locked
                        {
                            cfg.overlay.size = Some([w, h]);
                        }
                    });
                }
            }
            WindowEvent::VisibilityChanged { id, hidden } => {
                self.sticker_gate.set_visibility(id, hidden);
            }
            WindowEvent::CloseRequested { id } => {
                if let Some(custom_id) = self
                    .app
                    .shell
                    .windows
                    .custom_id_for_window(id)
                    .map(str::to_owned)
                {
                    self.app.edit(|s| {
                        if let Some(cfg) = s.overlays.custom.iter_mut().find(|c| c.id == custom_id)
                        {
                            cfg.overlay.visible = false;
                        }
                    });
                } else {
                    match WindowKind::from_id(id) {
                        Some(WindowKind::Settings) | None => {
                            self.app.shell.windows.close_settings();
                            return RuntimeProgramUpdate {
                                window_commands: vec![WindowCommand::Close(id)],
                                ..RuntimeProgramUpdate::default()
                            };
                        }
                        Some(WindowKind::TrayHint) => {
                            self.app.shell.windows.dismiss_tray_hint();
                            return RuntimeProgramUpdate {
                                window_commands: vec![WindowCommand::Close(id)],
                                ..RuntimeProgramUpdate::default()
                            };
                        }
                        Some(WindowKind::Quick) => {
                            self.app.update(Msg::QuickHide);
                        }
                        Some(WindowKind::Script) => {
                            self.app.ui.input.script_form.set(None);
                            self.app.shell.windows.close_script();
                        }
                        Some(WindowKind::Input) => {
                            self.app.request_input_close();
                        }
                        Some(kind) => {
                            self.app.edit(|s| {
                                if let Some(o) = kind.overlay_mut(s) {
                                    o.visible = false;
                                }
                            });
                        }
                    }
                }
            }
            WindowEvent::Closed { id } => {
                self.sticker_gate.clear_window(id);
                if id == WindowKind::Settings.id() {
                    self.app.ui.skin_drafts.set(HashMap::new());
                    if self.app.ui.settings_ui.recording.get_untracked().is_some() {
                        self.app.update(Msg::RecordHotkey(None));
                    }
                }
                if let Some(kind) = WindowKind::from_id(id) {
                    self.app.shell.windows.closed(kind);
                } else {
                    self.app.shell.windows.custom_closed(id);
                }
                if id == WindowKind::Input.id() {
                    self.app.shell.hotkeys.set_input_window(0);
                }
                if id == WindowKind::Quick.id() {
                    self.quick_field = None;
                    self.app.quick_closed();
                }
                let pending = take_closed_document_messages(&mut self.docs, id);
                if !self.app.shell.quitting {
                    for msg in pending {
                        context.dispatch(msg);
                    }
                }
                self.theme_env.remove_window(id);
            }
            WindowEvent::FileDialogCompleted { result, .. } => {
                self.app.file_chosen(result.id, result.paths);
            }
            WindowEvent::AppearanceChanged { appearance, .. } => {
                self.app.appearance.system_dark =
                    matches!(appearance, nana_ui_platform::SystemAppearance::Dark);
                if self.app.settings.accessibility.chrome == nanatype_settings::ChromeMode::System {
                    self.app.refresh_theme();
                }
            }
            WindowEvent::TextScaleChanged { scale, .. }
                if self.app.ui.settings_ui.system_text_scale.get_untracked() != Some(scale) =>
            {
                self.app.ui.settings_ui.system_text_scale.set(Some(scale));
                self.app.apply_zoom_all();
            }
            WindowEvent::HighContrastChanged { high_contrast, .. } => {
                self.theme_env.clear_doc_env();
                if self.app.appearance.system_high_contrast != high_contrast {
                    self.app.appearance.system_high_contrast = high_contrast;
                    self.app.refresh_theme();
                }
            }
            _ => {}
        }
        self.finish()
    }

    fn input_event(
        &mut self,
        id: WindowId,
        input: RoutedInput<'_>,
        _: &RuntimeProgramContext<Msg>,
    ) -> Result<RuntimeProgramUpdate, FrameworkError> {
        if let Some(kind) = WindowKind::from_id(id)
            && let Some(settings) = kind.overlay(&self.app.settings)
        {
            let doc = self.docs.get(&id);
            let passive = overlay::passive_scroll_hit(doc, kind, input.pointer_hit);
            if let Some(position) = overlay::menu_position(
                kind,
                settings.lock,
                &input.event.payload,
                input.disposition.handled && !passive,
            ) && let Some(handle) = self.app.shell.windows.handle(kind)
                && let Some(menu) = crate::services::overlay_menu::Snapshot::new(kind, self.app.ui)
            {
                crate::services::overlay_menu::show(menu, handle, position, self.app.ctx.clone());
                return Ok(RuntimeProgramUpdate::default());
            }
            if let Some(command) = overlay::command(
                kind,
                settings.lock,
                &input.event.payload,
                input.disposition.handled
                    && !passive
                    && !overlay::wants_wheel_zoom(kind, settings.lock, &input.event.payload),
                self.app.shell.windows.frame(kind),
            ) {
                if let WindowCommand::SetBounds { position, size, .. } = &command {
                    let (position, size) = (*position, *size);
                    self.app.shell.windows.moved(kind, Some(position), size);
                    self.app.set_overlay_size(kind, Some([size.0, size.1]));
                }
                self.app.shell.commands.push(command);
                return Ok(self.finish());
            }
        } else if let Some(custom_id) = self
            .app
            .shell
            .windows
            .custom_id_for_window(id)
            .map(str::to_owned)
            && let Some(lock) = self
                .app
                .settings
                .overlays
                .custom
                .iter()
                .find(|c| c.id == custom_id)
                .map(|c| c.overlay.lock)
            && let Some(command) = overlay::custom_command(
                id,
                lock,
                &input.event.payload,
                input.disposition.handled,
                self.app.shell.windows.custom_frame(&custom_id),
            )
        {
            if let WindowCommand::SetBounds { position, size, .. } = &command {
                let (position, size) = (*position, *size);
                self.app
                    .shell
                    .windows
                    .custom_moved(&custom_id, Some(position), size);
                self.app.edit(|s| {
                    if let Some(cfg) = s.overlays.custom.iter_mut().find(|c| c.id == custom_id) {
                        cfg.overlay.size = Some([size.0, size.1]);
                    }
                });
            }
            self.app.shell.commands.push(command);
            return Ok(self.finish());
        }
        if WindowKind::from_id(id) == Some(WindowKind::Input) {
            let draft_focused = self
                .docs
                .get(&id)
                .is_some_and(|doc| self.editor.draft_focused(doc));
            if input_router::fence_speech_composition(
                self.app.ui,
                &input.event.payload,
                draft_focused,
            ) {
                self.app.speech_user_edit();
            }
            input_router::keystroke_sound(
                &mut self.app,
                &input.event.payload,
                &mut self.last_keystroke,
            );
            if let Some(doc) = self.docs.get_mut(&id) {
                self.theme_env.sync_input_animation_clock(doc);
                input::sync_composing(self.app.ui, doc.context(), doc.document());
            }
        }
        if input_router::handle_window_key(
            &mut self.app,
            id,
            input.disposition.handled,
            &input.event.payload,
        ) == Some(true)
        {
            return Ok(self.finish());
        }
        Ok(RuntimeProgramUpdate::default())
    }

    fn scene_gpu_renderers(&self, _: WindowId) -> Option<nana_ui::SceneGpuRendererRegistry> {
        Some(crate::ui::sweep::renderers())
    }

    fn host_textures(&self, id: WindowId) -> Option<nana_ui::HostTextureRegistry> {
        self.stickers.registry(id)
    }

    fn window_output(&self, id: WindowId) -> Option<nana_ui::WindowOutputConfig> {
        let kind = WindowKind::from_id(id)?;
        self.app
            .ui
            .status
            .runtime_output_sizes
            .with_untracked(|sizes| {
                self.app
                    .shell
                    .output
                    .config(kind, &self.app.settings, sizes)
            })
    }

    fn window_frame_presented(
        &mut self,
        id: WindowId,
        context: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        self.sticker_gate.mark_presented(id);
        if WindowKind::from_id(id) == Some(WindowKind::Input)
            && let Some(doc) = self.docs.get_mut(&id)
        {
            self.theme_env.rebase_frame_zero_animations(id, doc);
        }
        crate::ui::collect_effect_garbage();
        if let Some(perf) = &mut self.perf {
            perf.frame(id, false, self.docs.get(&id), context.presentation_work());
        }
        if crate::ui::shader_effects::has_notices()
            || self.app.ui.shader_epoch.get_untracked() != crate::ui::shader_effects::policy_epoch()
        {
            return self.finish();
        }
        RuntimeProgramUpdate::default()
    }

    fn window_output_frame(
        &mut self,
        id: WindowId,
        frame: &nana_ui::WindowOutputFrame,
        context: &RuntimeProgramContext<Msg>,
    ) {
        self.sticker_gate.mark_output_frame(id);
        let Some(kind) = WindowKind::from_id(id) else {
            return;
        };
        let paused = self
            .app
            .shell
            .output
            .paused_output(kind, clock::now_ms())
            .cloned();
        let Some(out) = crate::output::resolve(kind, &self.app.settings)
            .output()
            .or(paused.as_ref())
        else {
            return;
        };
        if let Some(perf) = &mut self.perf {
            perf.frame(
                id,
                true,
                self.docs.get(&id),
                nana_ui::PresentationWork::default(),
            );
        }
        let sizes = self.app.ui.status.runtime_output_sizes.get_untracked();
        let runtime_size = sizes.get(kind);
        let locale = self.app.ui.locale.get_untracked();
        let outcome = self.app.shell.output.frame(
            kind,
            out,
            runtime_size,
            frame,
            context.gpu(),
            locale,
            self.app.ui.status.output,
        );
        if let Some((user_msg, detail)) = outcome.error {
            nanatype_diag::report!(crate::diag::SPOUT_FAILED, window = kind.diag_code(); "{detail}");
            if self.app.shell.last_spout_error.as_deref() != Some(user_msg) {
                self.app.shell.last_spout_error = Some(user_msg.to_owned());
                self.app.notice(user_msg.to_owned(), true);
            }
        } else {
            self.app.shell.last_spout_error = None;
        }
        #[cfg(windows)]
        if let Some((sent, ms)) = outcome.perf {
            if let Some(perf) = &mut self.perf {
                perf.spout(id, sent, ms);
            }
            if !sent {
                frame.request_resend();
            }
        }
        if let Some(at) = self.app.shell.output.take_cleanup_schedule() {
            self.app.session.scheduler.output_cleanup(at);
        }
        if paused.is_some()
            && self
                .app
                .shell
                .output
                .paused_output(kind, clock::now_ms())
                .is_none()
        {
            context.dispatch(Msg::OutputCleanup);
        }
    }

    fn window_output_status(
        &mut self,
        id: WindowId,
        status: nana_ui::WindowOutputStatus,
        _context: &RuntimeProgramContext<Msg>,
    ) {
        if let Some(kind) = WindowKind::from_id(id) {
            nanatype_diag::report!(crate::diag::WINDOW_OUTPUT, window = kind.diag_code(); "{status:?}");
            let locale = self.app.ui.locale.get_untracked();
            if crate::output::resolve(kind, &self.app.settings)
                .output()
                .is_some()
            {
                self.app.shell.output.status_changed(
                    kind,
                    &status,
                    locale,
                    Some(self.app.ui.status.output),
                );
            }
        }
    }

    fn frame_demand(&self, id: WindowId) -> FrameDemand {
        if WindowKind::from_id(id) == Some(WindowKind::Input) && self.editor.completion_unsettled {
            return FrameDemand::At(Instant::now());
        }
        // Keep drawing Settings until a pending jump to a setting has landed.
        if WindowKind::from_id(id) == Some(WindowKind::Settings)
            && self
                .app
                .ui
                .settings_ui
                .reveal
                .with_untracked(Option::is_some)
        {
            return FrameDemand::At(Instant::now());
        }
        let kind = WindowKind::from_id(id);
        let is_custom = kind.is_none() && self.app.shell.windows.custom_id_for_window(id).is_some();
        let follow = if kind == Some(WindowKind::Lyrics) {
            &self.viewport.lyrics_follow
        } else {
            &self.viewport.follow
        };
        let demand = if is_custom {
            custom_frame_policy(self.app.ui, clock::now_ms()).demand
        } else {
            frame_policy(
                self.app.ui,
                kind,
                clock::now_ms(),
                follow,
                &self.viewport.pager,
            )
            .demand
        };
        let demand = match demand {
            FrameDemand::Continuous(_) | FrameDemand::At(_)
                if WindowKind::from_id(id) == Some(WindowKind::Input)
                    && !self.app.input_visible() =>
            {
                FrameDemand::OnDemand
            }
            demand => demand,
        };
        let sticker = (self.stickers.has_active(id) && self.sticker_can_advance(id))
            .then(|| {
                self.stickers.next_at(
                    id,
                    clock::now_ms(),
                    self.app.ui.reduced_motion.get_untracked(),
                )
            })
            .flatten();
        match (demand, sticker) {
            (FrameDemand::Continuous(fps), _) => FrameDemand::Continuous(fps),
            (FrameDemand::At(at), Some(sticker)) => {
                FrameDemand::At(at.min(clock::instant(sticker)))
            }
            (_, Some(sticker)) => FrameDemand::At(clock::instant(sticker)),
            (demand, None) => demand,
        }
    }

    fn max_frame_rate(&self, id: WindowId) -> Option<NonZeroU32> {
        max_frame_rate(WindowKind::from_id(id))
    }

    fn sync_animation_clock(&mut self, epoch: Instant) {
        self.theme_env.sync_animation_clock(epoch);
    }

    fn prepare_window_frame(&mut self, id: WindowId, context: &RuntimeProgramContext<Msg>) {
        self.app
            .ui
            .shader_epoch
            .set_if_changed(crate::ui::shader_effects::policy_epoch());
        if let Some(doc) = self.docs.get_mut(&id) {
            self.theme_env.wake_animation_clock(doc);
            if WindowKind::from_id(id) == Some(WindowKind::Input) {
                self.theme_env.capture_pre_flush_tracks(id, doc);
            }
        }
        self.theme_env
            .hold_output_theme(id, &mut self.docs, &self.app);
        #[cfg(windows)]
        self.prepare_outputs(context);
        if let Some(perf) = &mut self.perf {
            perf.begin(id);
        }
        let now = clock::now_ms();
        clock::begin_frame(now);
        let reduced = self.app.ui.reduced_motion.get_untracked();
        if self.sticker_can_advance(id) {
            if self.stickers.prepare(id, context.gpu(), now, reduced) {
                self.sticker_gate.mark_uploaded(id);
            }
        } else {
            self.stickers.ensure_window(id, context.gpu(), reduced);
        }
        if self.stickers.take_rebuild() {
            context.dispatch(Msg::Sticker(StickerMsg::AssetsChanged));
        }
        match WindowKind::from_id(id) {
            Some(WindowKind::Input) => self.editor.anchor_completion(&self.app, &mut self.docs),
            Some(WindowKind::Display) => {
                self.viewport.follow_display(&mut self.app, &self.docs, now)
            }
            Some(WindowKind::Lyrics) => self.viewport.follow_lyrics(&mut self.app, &self.docs, now),
            Some(WindowKind::Settings) => {
                let ui = *self.app.ui;
                crate::ui::preview::tick_history_playback(ui, now);
                crate::ui::preview::tick_sample_playback(ui, now);
                // A jump to one setting waits for its page's layout: the
                // previous frame's, as completion anchoring does.
                if let Some(doc) = self.docs.get_mut(&id) {
                    crate::ui::settings::sync_reveal(self.app.ui, doc);
                }
            }
            _ => {}
        }
        let kind = WindowKind::from_id(id);
        let is_custom = kind.is_none() && self.app.shell.windows.custom_id_for_window(id).is_some();
        let follow = if kind == Some(WindowKind::Lyrics) {
            &self.viewport.lyrics_follow
        } else {
            &self.viewport.follow
        };
        let policy = if is_custom {
            custom_frame_policy(self.app.ui, now)
        } else {
            frame_policy(self.app.ui, kind, now, follow, &self.viewport.pager)
        };
        let changed = self.docs.get(&id).is_some_and(crate::needs_redraw);
        policy.advance(now, changed);
    }

    fn rebuild_gpu(&mut self, context: &RuntimeProgramContext<Msg>) {
        self.sticker_gate.clear_pending();
        self.stickers
            .sync_catalog(context.gpu(), self.app.ui.reduced_motion.get_untracked());
        if self.stickers.take_rebuild() {
            context.dispatch(Msg::Sticker(StickerMsg::AssetsChanged));
        }
    }
}

/// Remove `id`'s document and return any undrained program messages it still
/// holds so closing a window cannot silently drop user-triggered actions.
fn take_closed_document_messages(
    docs: &mut HashMap<WindowId, RuntimeDocument>,
    id: WindowId,
) -> Vec<Msg> {
    let Some(mut doc) = docs.remove(&id) else {
        return Vec::new();
    };
    doc.context_mut()
        .take_program_messages()
        .into_iter()
        .filter_map(|boxed| boxed.downcast::<Msg>().ok().map(|msg| *msg))
        .collect()
}

/// Read the same pending work the runtime will drain, including direct editor
/// commands and toasts.
fn pending_redraw(docs: &HashMap<WindowId, RuntimeDocument>) -> nana_ui::RuntimeRedraw {
    nana_ui::RuntimeRedraw::for_windows(
        docs.iter()
            .filter_map(|(id, doc)| crate::needs_redraw(doc).then_some(*id)),
    )
}

#[doc(hidden)]
pub mod test_support {
    pub use super::editor_bridge::{EditorClipboard, mount_editor_menu, sync_editor};
    pub use super::input_router::{
        fence_speech_composition, input_key, key_may_edit_draft, quick_key, quick_send_key,
    };
}

#[cfg(test)]
mod tests {
    use super::input_router::{input_key, input_shortcut};
    use super::*;
    use crate::msg::{ChatMsg, EditorMsg, Tool};
    use crate::ui::overflow::{Measure, PageKey};
    use nana_ui::runtime::view::{signal, widget};
    use nana_ui::runtime::{LayoutViewport, Text};
    use nana_ui_platform::KeyState;
    use nanatype_core::Cmd;
    use nanatype_settings::{Hotkey, InputKeys};

    fn test_keys(ctrl_enter: bool) -> InputKeys {
        let mut keys = InputKeys::default();
        if ctrl_enter {
            keys.send = Some(Hotkey::ctrl("Enter"));
        }
        keys
    }

    #[test]
    fn input_shortcuts_match_exact_chords_and_leave_selection_keys_alone() {
        use nana_ui_platform::{InputModifiers, KeyInput};
        let plain = InputModifiers::default();
        let ctrl = InputModifiers {
            control: true,
            ..plain
        };
        let shift = InputModifiers {
            shift: true,
            ..plain
        };
        let key =
            |name, modifiers| KeyInput::named("Unidentified", name, KeyState::Pressed, modifiers);
        let enter = test_keys(false);
        let ctrl_enter = test_keys(true);
        assert!(matches!(
            input_shortcut(&key("Enter", plain), &enter),
            Some(Msg::Core(Cmd::Send))
        ));
        assert!(input_shortcut(&key("Enter", shift), &enter).is_none());
        assert!(matches!(
            input_shortcut(&key("Enter", ctrl), &ctrl_enter),
            Some(Msg::Core(Cmd::Send))
        ));
        assert!(input_shortcut(&key("Enter", plain), &ctrl_enter).is_none());
        assert!(matches!(
            input_shortcut(&key("ArrowUp", ctrl), &enter),
            Some(Msg::Core(Cmd::Recall(-1)))
        ));
        assert!(matches!(
            input_shortcut(&key("B", ctrl), &enter),
            Some(Msg::Editor(EditorMsg::Tool(Tool::Bold)))
        ));
        let alt = InputModifiers { alt: true, ..plain };
        assert!(matches!(
            input_shortcut(&key("ArrowUp", alt), &enter),
            Some(Msg::Chat(ChatMsg::Select(-1)))
        ));
        assert!(matches!(
            input_shortcut(&key("ArrowDown", alt), &enter),
            Some(Msg::Chat(ChatMsg::Select(1)))
        ));
        assert!(matches!(
            input_shortcut(&key("r", alt), &ctrl_enter),
            Some(Msg::Chat(ChatMsg::MentionSelected { reply: true }))
        ));
        assert!(matches!(
            input_shortcut(&key("m", alt), &enter),
            Some(Msg::Chat(ChatMsg::MentionSelected { reply: false }))
        ));
        for keys in [&enter, &ctrl_enter] {
            for modifiers in [
                InputModifiers {
                    shift: true,
                    ..ctrl
                },
                InputModifiers { alt: true, ..ctrl },
                InputModifiers { meta: true, ..ctrl },
            ] {
                for name in ["ArrowUp", "ArrowDown", "Enter", "b", "i", "u"] {
                    assert!(
                        input_shortcut(&key(name, modifiers), keys).is_none(),
                        "{name} {modifiers:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_open_completion_list_comes_before_the_bindings() {
        use crate::msg::Complete;
        use nana_ui_platform::{InputModifiers, KeyInput};
        let key =
            |name, modifiers| KeyInput::named("Unidentified", name, KeyState::Pressed, modifiers);
        let plain = InputModifiers::default();
        let ctrl = InputModifiers {
            control: true,
            ..plain
        };
        let keys = test_keys(false);
        let complete = |k: &KeyInput| match input_key(k, true, true, &keys) {
            Some((Msg::Editor(EditorMsg::Complete(c)), consumed)) => Some((c, consumed)),
            _ => None,
        };
        assert_eq!(
            complete(&key("Enter", plain)),
            Some((Complete::Accept(None), true))
        );
        assert_eq!(
            complete(&key("Tab", plain)),
            Some((Complete::Accept(None), true))
        );
        assert_eq!(
            complete(&key("Escape", plain)),
            Some((Complete::Dismiss, true))
        );
        assert_eq!(
            complete(&key("ArrowDown", plain)),
            Some((Complete::Move(1), true))
        );
        assert!(matches!(
            input_key(&key("ArrowUp", ctrl), true, true, &keys),
            Some((Msg::Core(Cmd::Recall(-1)), true))
        ));
        assert!(matches!(
            input_key(&key("Enter", plain), false, false, &keys),
            Some((Msg::Core(Cmd::Send), true))
        ));
        assert!(input_key(&key("Tab", plain), false, false, &keys).is_none());
        assert!(input_key(&key("ArrowLeft", plain), true, true, &keys).is_none());
        // A bare `/word` list that was not chosen from leaves Enter sending;
        // Tab still fills in.
        assert!(matches!(
            input_key(&key("Enter", plain), true, false, &keys),
            Some((Msg::Core(Cmd::Send), true))
        ));
        assert!(matches!(
            input_key(&key("Tab", plain), true, false, &keys),
            Some((
                Msg::Editor(EditorMsg::Complete(Complete::Accept(None))),
                true
            ))
        ));
    }

    #[test]
    fn rebound_input_keys_replace_the_defaults() {
        use nana_ui_platform::{InputModifiers, KeyInput};
        let alt = InputModifiers {
            alt: true,
            ..Default::default()
        };
        let ctrl = InputModifiers {
            control: true,
            ..Default::default()
        };
        let keys = InputKeys {
            send: Some(Hotkey {
                alt: true,
                ..Hotkey::bare("KeyS")
            }),
            newline: Some(Hotkey::ctrl("Enter")),
            bold: None,
            ..InputKeys::default()
        };
        let send = KeyInput::named("KeyS", "ß", KeyState::Pressed, alt);
        assert!(matches!(
            input_shortcut(&send, &keys),
            Some(Msg::Core(Cmd::Send))
        ));
        let enter = |m| KeyInput::named("Enter", "Enter", KeyState::Pressed, m);
        assert!(input_shortcut(&enter(Default::default()), &keys).is_none());
        assert!(matches!(
            input_shortcut(&enter(ctrl), &keys),
            Some(Msg::Editor(EditorMsg::InsertNewline))
        ));
        let bold = KeyInput::named("KeyB", "b", KeyState::Pressed, ctrl);
        assert!(input_shortcut(&bold, &keys).is_none());
    }

    #[test]
    fn gpu_only_frames_leave_application_clocks_idle() {
        let mut skin = nanatype_theme::Skin::default();
        skin.dialogue.sweep.enabled = true;
        let ui = crate::ui::Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(skin),
            crate::i18n::Locale::ZhCn,
        );
        ui.display.update(|view| Arc::make_mut(view).empty = false);
        ui.now.set(123);
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        let now = 1_000_000_000;
        let policy = |kind| frame_policy(ui, Some(kind), now, &follow, &pager);
        let local = policy(WindowKind::Display);
        assert!(matches!(local.demand, FrameDemand::Continuous(_)));
        assert!(!local.tick_clock);
        local.advance(now, false);
        assert_eq!(ui.now.get_untracked(), 123);
        local.advance(now, true);
        assert_eq!(ui.now.get_untracked(), now);
        ui.reduced_motion.set(true);
        assert!(matches!(
            policy(WindowKind::Display).demand,
            FrameDemand::OnDemand
        ));
    }

    #[test]
    fn stepped_skin_programs_wake_the_display_once_per_step() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.pixel")
            .unwrap()
            .skin;
        let ui = crate::ui::Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            skin,
            crate::i18n::Locale::ZhCn,
        );
        ui.display.update(|view| Arc::make_mut(view).empty = false);
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        let now = 10_000;
        let policy = clock::capture_at(now, || {
            frame_policy(ui, Some(WindowKind::Display), now, &follow, &pager)
        });
        assert!(!policy.tick_clock);
        assert!(matches!(policy.demand, FrameDemand::At(at) if at == clock::instant(10_667)));
    }

    #[test]
    fn display_frame_policy_stays_live_for_a_final_compositor_reveal() {
        let now = 10_000;
        let ui = crate::ui::Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(nanatype_theme::Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        ui.display.update(|view| {
            let view = Arc::make_mut(view);
            view.empty = false;
            view.entrance = nanatype_model::Entrance {
                kind: nanatype_model::EntranceKind::Fade,
                ms: 200,
            };
            view.doc = Arc::new(nanatype_model::Document::plain("hi"));
            view.reveal = nanatype_core::Reveal {
                visible_from: 0,
                shown: 0,
                segment: Some(nanatype_core::SegmentReveal {
                    origin_ms: now,
                    start: 0,
                    reveal_ms: Arc::from([0, 100]),
                }),
                unit_times: None,
                hidden_from: 2,
            };
        });
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        let live = frame_policy(ui, Some(WindowKind::Display), now + 299, &follow, &pager);
        assert!(live.tick_clock);
        assert!(matches!(live.demand, FrameDemand::Continuous(_)));
        let settled = frame_policy(ui, Some(WindowKind::Display), now + 300, &follow, &pager);
        assert!(!settled.tick_clock);
        assert!(matches!(settled.demand, FrameDemand::OnDemand));
    }

    #[test]
    fn history_frame_policy_stays_live_for_a_compositor_reveal() {
        let now = 10_000;
        let ui = crate::ui::Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(nanatype_theme::Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let doc = nanatype_model::Document::plain("hi");
        ui.history
            .set(Arc::new(vec![Arc::new(nanatype_core::HistoryRow {
                key: 1,
                item: nanatype_model::HistoryItem {
                    source: nanatype_model::SourceId::local(),
                    kind: nanatype_model::SourceKind::Typewriter,
                    line: None,
                    author: "Nana".into(),
                    avatar: None,
                    doc,
                    at: 0,
                    uid: None,
                    reply: None,
                    event: None,
                },
                reveal: Some(nanatype_core::Reveal {
                    visible_from: 0,
                    shown: 0,
                    segment: Some(nanatype_core::SegmentReveal {
                        origin_ms: now,
                        start: 0,
                        reveal_ms: Arc::from([0, 100]),
                    }),
                    unit_times: None,
                    hidden_from: 2,
                }),
            })]));
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        let live = frame_policy(ui, Some(WindowKind::History), now, &follow, &pager);
        assert!(live.tick_clock);
        assert!(matches!(live.demand, FrameDemand::Continuous(_)));
        let settled = frame_policy(ui, Some(WindowKind::History), now + 1_000, &follow, &pager);
        assert!(!settled.tick_clock);
        assert!(matches!(settled.demand, FrameDemand::OnDemand));
    }

    #[test]
    fn completed_box_motion_sleeps_until_the_followers_next_line() {
        let ui = crate::ui::Ui::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(nanatype_theme::Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let now = 1_000_000_000;
        ui.display.update(|d| {
            let d = Arc::make_mut(d);
            d.empty = false;
            d.exit = Some(nanatype_core::DisplayExit::Fade {
                at_ms: now,
                ms: 100,
            });
        });
        let mut follow = overflow::Follow::default();
        let mut pager = overflow::Pager::default();
        let policy = frame_policy(ui, Some(WindowKind::Display), now, &follow, &pager);
        assert!(policy.tick_clock && matches!(policy.demand, FrameDemand::Continuous(_)));
        let now = now + 200;
        assert!(matches!(
            frame_policy(ui, Some(WindowKind::Display), now, &follow, &pager).demand,
            FrameDemand::OnDemand
        ));
        let key = PageKey {
            line: Some(nanatype_model::LineId(1)),
            visible_from: 0,
        };
        let glyphs = vec![
            overflow::Glyph {
                byte: 0,
                unit: Some(0),
                at: Some(0),
            },
            overflow::Glyph {
                byte: 1,
                unit: Some(1),
                at: Some(now + 100),
            },
        ];
        let measure = Measure {
            vertical: false,
            lines: vec![
                overflow::LineSpan {
                    bytes: 0..1,
                    top: 0.0,
                    bottom: 40.0,
                },
                overflow::LineSpan {
                    bytes: 1..2,
                    top: 40.0,
                    bottom: 80.0,
                },
            ],
            viewport: 40.0,
            glyphs: &glyphs,
            inline: None,
        };
        follow.frame(Some(key), Some(&measure), now, false);
        let policy = frame_policy(ui, Some(WindowKind::Display), now, &follow, &pager);
        assert!(!policy.tick_clock);
        assert!(matches!(policy.demand, FrameDemand::At(at) if at == clock::instant(now + 100)));
        pager.frame(Some(key), None);
        let policy = frame_policy(ui, Some(WindowKind::Display), now, &follow, &pager);
        assert!(matches!(policy.demand, FrameDemand::Continuous(_)) && !policy.tick_clock);
    }

    #[test]
    fn glyph_motion_keeps_to_each_windows_frame_rate() {
        let rate = |kind| max_frame_rate(kind).map(NonZeroU32::get);
        assert_eq!(rate(Some(WindowKind::Display)), None);
        assert_eq!(rate(Some(WindowKind::Input)), None);
        assert_eq!(rate(Some(WindowKind::History)), Some(HISTORY_FPS));
        assert_eq!(rate(Some(WindowKind::Danmaku)), Some(HISTORY_FPS));
        assert_eq!(rate(Some(WindowKind::Script)), None);
        assert_eq!(rate(Some(WindowKind::Settings)), None);
        assert_eq!(rate(Some(WindowKind::Quick)), None);
        assert_eq!(rate(None), None);
    }

    #[test]
    fn danmaku_frame_policy_is_ondemand_when_idle_or_separate_is_off() {
        let now = 10_000;
        let mut settings = nanatype_settings::Settings::default();
        settings.history.fade_after_s = None;
        let ui = crate::ui::Ui::new(
            Arc::new(settings.clone()),
            Arc::new(nanatype_theme::Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        assert!(matches!(
            frame_policy(ui, Some(WindowKind::Danmaku), now, &follow, &pager).demand,
            FrameDemand::OnDemand
        ));
        settings.history.chat.separate = true;
        settings.history.fade_after_s = Some(5);
        ui.settings.set(Arc::new(settings));
        let unix_now = crate::clock::unix_of(now);
        let doc = nanatype_model::Document::plain("danmaku");
        ui.danmaku
            .set(Arc::new(vec![Arc::new(nanatype_core::HistoryRow {
                key: 1,
                item: nanatype_model::HistoryItem {
                    source: nanatype_model::SourceId::local(),
                    kind: nanatype_model::SourceKind::Chat,
                    line: None,
                    author: "Viewer".into(),
                    avatar: None,
                    doc,
                    at: unix_now,
                    uid: None,
                    reply: None,
                    event: None,
                },
                reveal: None,
            })]));
        let scheduled = frame_policy(ui, Some(WindowKind::Danmaku), now, &follow, &pager);
        assert!(matches!(scheduled.demand, FrameDemand::At(_)));
        let fading = frame_policy(ui, Some(WindowKind::Danmaku), now + 5_100, &follow, &pager);
        assert!(fading.tick_clock);
        assert!(matches!(fading.demand, FrameDemand::Continuous(_)));
        ui.settings
            .update(|s| Arc::make_mut(s).history.chat.separate = false);
        let disabled = frame_policy(ui, Some(WindowKind::Danmaku), now + 5_100, &follow, &pager);
        assert!(!disabled.tick_clock);
        assert!(matches!(disabled.demand, FrameDemand::OnDemand));
    }

    #[test]
    fn the_skin_frame_rate_setting_keeps_to_the_rates_offered() {
        for (setting, fps) in [(30, 30), (60, 60), (144, 60), (0, 30)] {
            let mut settings = nanatype_settings::Settings::default();
            settings.skin.frame_rate = setting;
            let ui = crate::ui::Ui::new(
                Arc::new(settings),
                Arc::new(nanatype_theme::Skin::default()),
                crate::i18n::Locale::ZhCn,
            );
            assert_eq!(skin_fps(ui), fps, "{setting}");
        }
    }

    #[test]
    fn local_signal_changes_redraw_one_window_global_changes_redraw_both() {
        let local = signal(0);
        let global = signal(0);
        let mut docs = HashMap::new();
        let mut shaper = nana_ui::NanaTextShaper::default();
        for n in 1..=2 {
            let id = DocumentId::new(n).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || {
                    widget(Text::new("")).bind(move |t: &mut Text| {
                        t.value =
                            format!("{} {}", if n == 1 { local.get() } else { 0 }, global.get());
                    })
                })
                .unwrap();
            doc.flush(LayoutViewport::new(200.0, 100.0), &mut shaper)
                .unwrap();
            docs.insert(WindowId(n), doc);
        }
        assert_eq!(pending_redraw(&docs), nana_ui::RuntimeRedraw::None);
        local.set(1);
        assert_eq!(
            pending_redraw(&docs),
            nana_ui::RuntimeRedraw::Window(WindowId(1))
        );
        for doc in docs.values_mut() {
            doc.flush(LayoutViewport::new(200.0, 100.0), &mut shaper)
                .unwrap();
        }
        global.set(1);
        assert_eq!(
            pending_redraw(&docs),
            nana_ui::RuntimeRedraw::Windows(vec![WindowId(1), WindowId(2)])
        );
    }

    #[test]
    fn sticker_gate_blocks_hidden_minimized_and_unsubmitted_windows() {
        let mut gate = StickerGate::default();
        let display = WindowKind::Display.id();
        let input = WindowKind::Input.id();

        assert!(gate.can_advance(display, false, false));

        // After a GPU upload, further advances pause until presented or output submitted.
        gate.mark_uploaded(display);
        assert!(!gate.can_advance(display, false, false));
        gate.mark_presented(display);
        assert!(gate.can_advance(display, false, false));

        gate.mark_uploaded(display);
        gate.mark_output_frame(display);
        assert!(gate.can_advance(display, false, false));

        // Hidden windows stop unless they have an active while_hidden output.
        gate.set_visibility(display, true);
        assert!(!gate.can_advance(display, false, false));
        assert!(gate.can_advance(display, false, true));

        // Restoring visibility clears hidden and any stale submit_pending.
        gate.mark_uploaded(display);
        gate.set_visibility(display, false);
        assert!(gate.can_advance(display, false, false));

        // Minimizing to zero physical size blocks until restored to non-zero size.
        gate.update_minimized(display, (0, 0));
        assert!(!gate.can_advance(display, false, false));
        assert!(gate.can_advance(display, false, true));
        gate.mark_uploaded(display);
        gate.update_minimized(display, (640, 360));
        assert!(gate.can_advance(display, false, false));

        // Input window respects input_hidden even without VisibilityChanged.
        assert!(!gate.can_advance(input, true, false));
        assert!(gate.can_advance(input, false, false));
    }

    #[test]
    fn input_frame_policy_stays_on_demand_even_during_onboarding() {
        let mut settings = nanatype_settings::Settings::default();
        settings.general.onboarding_done = false;
        let ui = crate::ui::Ui::new(
            Arc::new(settings),
            Arc::new(nanatype_theme::Skin::default()),
            crate::i18n::Locale::ZhCn,
        );
        let now: u64 = 10_000;
        ui.now.set(100);
        ui.display.update(|view| {
            let v = Arc::make_mut(view);
            v.empty = false;
            v.entrance = nanatype_model::Entrance {
                kind: nanatype_model::EntranceKind::Fade,
                ms: 200,
            };
            v.doc = Arc::new(nanatype_model::Document::plain("hi"));
            v.reveal = nanatype_core::Reveal {
                visible_from: 0,
                shown: 0,
                segment: Some(nanatype_core::SegmentReveal {
                    origin_ms: now,
                    start: 0,
                    reveal_ms: Arc::from([0, 100]),
                }),
                unit_times: None,
                hidden_from: 2,
            };
        });
        let follow = overflow::Follow::default();
        let pager = overflow::Pager::default();
        let policy = frame_policy(ui, Some(WindowKind::Input), now + 100, &follow, &pager);
        assert!(!policy.tick_clock);
        assert!(matches!(policy.demand, FrameDemand::OnDemand));
        policy.advance(now + 100, false);
        assert_eq!(ui.now.get_untracked(), 100);

        ui.settings
            .update(|s| Arc::make_mut(s).general.onboarding_done = true);
        ui.now.set(200);
        let done_policy = frame_policy(ui, Some(WindowKind::Input), now + 110, &follow, &pager);
        assert!(!done_policy.tick_clock);
        done_policy.advance(now + 110, true);
        assert_eq!(ui.now.get_untracked(), 200);
    }

    #[test]
    fn closed_document_rescues_undrained_program_messages() {
        use nana_ui::runtime::{Activate, Button, HeadlessInput};
        use nana_ui_platform::{InputPayload, PointerInput, PointerPhase};

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, || {
                widget(Button::new("Open")).on_cx(|_, _: &Activate, cx| {
                    cx.dispatch_program_all(Msg::Window(WindowMsg::OpenSettings));
                })
            })
            .unwrap();
        let mut shaper = nana_ui::NanaTextShaper::default();
        doc.flush(LayoutViewport::new(200.0, 100.0), &mut shaper)
            .unwrap();
        let btn_bounds = {
            let world = doc.context().world();
            world
                .document_order(id)
                .into_iter()
                .filter_map(|node| world.presentation_input_bounds(node))
                .find(|b| b.width > 0.0 && b.height > 0.0)
                .expect("button bounds")
        };
        let (cx, cy) = (
            btn_bounds.x + btn_bounds.width / 2.0,
            btn_bounds.y + btn_bounds.height / 2.0,
        );
        let mut headless = HeadlessInput::bind(doc.context_mut(), id);
        for phase in [PointerPhase::Move, PointerPhase::Down, PointerPhase::Up] {
            headless.advance(std::time::Duration::from_millis(16));
            headless
                .route_shaped(
                    doc.context_mut(),
                    InputPayload::Pointer(PointerInput::mouse(phase, cx, cy)),
                    Some(&mut shaper),
                )
                .unwrap();
        }

        let window_id = WindowKind::Settings.id();
        let mut docs = HashMap::new();
        docs.insert(window_id, doc);
        let rescued = take_closed_document_messages(&mut docs, window_id);
        assert!(!docs.contains_key(&window_id));
        assert!(
            rescued
                .iter()
                .any(|m| matches!(m, Msg::Window(WindowMsg::OpenSettings)))
        );
        assert!(take_closed_document_messages(&mut docs, window_id).is_empty());
    }
}
