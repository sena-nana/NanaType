use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use nana_ui_devtools::agent::{AgentError, AgentSession, ThemeName};
use nana_ui_devtools::capture::{
    CaptureAction, CaptureAdapter, CaptureContext, CaptureFrame, CaptureOutput, ClearSpec,
    RecordedEvent, ShotRequest, SurfaceRequest, apply_action_to_runtime_session, run_batch_file,
};
use nanatype::app::script::{LineView as ScriptLineView, View as ScriptView};
use nanatype::i18n::Locale;
use nanatype::ui::{danmaku, settings};
use nanatype_core::script::LineState;
use nanatype_core::{Cmd, DisplayView, Reveal, SegmentReveal};
use nanatype_model::{Document, Entrance, Inline, Paragraph, Rgba8, Size, Speaker, Style, TextRun};
use nanatype_settings::InputMode;
use nanatype_skin::SkinRegistry;
use serde_json::Value;

use crate::rig::Rig;
use crate::scenarios;
use crate::scene::Scene;

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn parse_package_id(package_toml: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(package_toml).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("id")
            && let Some(val) = rest.trim_start().strip_prefix('=')
        {
            let id = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !id.is_empty() {
                return Some(id.to_owned());
            }
        }
    }
    None
}

fn stage_skins_dir(src_root: &Path, work: &Path) -> Option<PathBuf> {
    if !src_root.is_dir() {
        return None;
    }
    let staged = work.join("dlc_skins");
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged).ok()?;
    for entry in std::fs::read_dir(src_root).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let target_name = parse_package_id(&path.join("package.toml"))
            .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
        let dst = staged.join(target_name);
        copy_dir_all(&path, &dst).ok()?;
    }
    Some(staged)
}

pub fn run_batch(batch_path: &Path) {
    let work = std::env::temp_dir().join(format!("nanatype-pv-bridge-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    nanatype::media::init(&work.join("data")).expect("media mirror");
    let skins_dir = std::env::var_os("NANATYPE_SKINS_DIR")
        .map(PathBuf::from)
        .and_then(|src| stage_skins_dir(&src, &work));
    let registry = SkinRegistry::new(skins_dir, env!("CARGO_PKG_VERSION"));
    let mut adapter = NanaTypeCaptureAdapter {
        registry,
        work: work.clone(),
        active: None,
    };
    let report = run_batch_file(&mut adapter, batch_path).expect("nanatype capture batch");
    drop(adapter);
    let _ = std::fs::remove_dir_all(&work);
    println!("{}", serde_json::to_string(&report).unwrap());
}

struct ScriptState {
    title: String,
    lines: Vec<String>,
    cursor: usize,
}

impl ScriptState {
    fn to_view(&self) -> ScriptView {
        ScriptView {
            title: self.title.clone(),
            lines: self
                .lines
                .iter()
                .enumerate()
                .map(|(idx, raw)| ScriptLineView {
                    text: nanatype_markup::parse(raw)
                        .doc
                        .plain_text()
                        .replace(['\r', '\n'], " "),
                    paragraph: false,
                    state: if idx < self.cursor {
                        LineState::Sent
                    } else {
                        LineState::Pending
                    },
                })
                .collect(),
            cursor: self.cursor,
            sent: self.cursor,
            loaded: self.cursor < self.lines.len(),
        }
    }
}

struct ActiveShot {
    _scene: Scene,
    rig: Rig,
    surfaces: HashMap<String, usize>,
    default_surface: String,
    emitted_events: usize,
    theme: Option<ThemeName>,
    shot_clear: ClearSpec,
    time_offset_ms: u64,
    script: Option<ScriptState>,
    lyrics_rev: u64,
}

struct NanaTypeCaptureAdapter {
    registry: SkinRegistry,
    work: PathBuf,
    active: Option<ActiveShot>,
}

impl NanaTypeCaptureAdapter {
    fn sync_events(active: &mut ActiveShot, t_ms: u64, out: &mut Vec<RecordedEvent>) {
        if active.emitted_events < active.rig.events.len() {
            for (ev_ms, kind, label) in &active.rig.events[active.emitted_events..] {
                // Report event timestamp relative to shot clock (t=0 of capture) when bumped by time_offset_ms.
                let rel_ms = ev_ms
                    .saturating_sub(active.time_offset_ms)
                    .min(t_ms.saturating_add(5000));
                out.push(RecordedEvent {
                    t_ms: rel_ms,
                    kind: (*kind).to_owned(),
                    label: Some(label.clone()),
                });
            }
            active.emitted_events = active.rig.events.len();
        }
    }

    fn mount_surface(
        rig: &mut Rig,
        surface: &SurfaceRequest,
        default_scale: f32,
        default_w: u32,
        default_h: u32,
    ) -> usize {
        let scale = surface.scale.unwrap_or(default_scale);
        let ui = rig.ui;
        match surface.name.as_str() {
            "display" => {
                if let (Some(w), Some(h)) = (surface.width, surface.height) {
                    rig.display_sized("display", (w, h), scale)
                } else {
                    rig.display("display", scale)
                }
            }
            "input" => rig.input("input", scale),
            "history" => rig.history("history", scale),
            "script" => rig.script_panel(
                "script",
                (surface.width.unwrap_or(400), surface.height.unwrap_or(520)),
                scale,
            ),
            "lyrics" => rig.lyrics("lyrics", surface.width.zip(surface.height), scale),
            "panel" => rig.mount(
                "panel",
                (
                    surface.width.unwrap_or(default_w).min(600),
                    surface.height.unwrap_or(default_h).min(800),
                ),
                scale,
                false,
                move || danmaku::chat_panel(ui),
            ),
            "settings" => rig.mount(
                "settings",
                (
                    surface.width.unwrap_or(default_w),
                    surface.height.unwrap_or(default_h),
                ),
                scale,
                false,
                move || settings::settings_window(ui),
            ),
            "vertical" => rig.vertical_display(
                "vertical",
                (
                    surface.width.unwrap_or(default_w),
                    surface.height.unwrap_or(default_h),
                ),
                scale,
            ),
            other => {
                let leaked: &'static str = Box::leak(other.to_owned().into_boxed_str());
                rig.display(leaked, scale)
            }
        }
    }
}

fn build_lyrics_view(
    primary: &str,
    secondary: Option<&str>,
    speaker: &str,
    base_text_color: Rgba8,
    entrance: Entrance,
    reveal_origin_ms: Option<u64>,
    rev: u64,
) -> DisplayView {
    let mut paragraphs = vec![Paragraph::new(vec![Inline::Text(TextRun::plain(primary))])];
    if let Some(sec) = secondary.filter(|s| !s.is_empty()) {
        let sec_color = Rgba8::rgba(
            base_text_color.r,
            base_text_color.g,
            base_text_color.b,
            ((f32::from(base_text_color.a) * 0.72).round() as u8).max(1),
        );
        let mut run = TextRun::plain(sec);
        run.style = Style {
            size: Some(Size::Em(0.78)),
            color: Some(sec_color),
            ..Style::default()
        };
        paragraphs.push(Paragraph::new(vec![Inline::Text(run)]));
    }
    let doc = Document::from_paragraphs(paragraphs);
    let total_units = doc.units().len();
    let total_u32 = total_units as u32;
    let reveal = match reveal_origin_ms {
        Some(origin) if total_units > 0 => {
            let offsets: Vec<u32> = (0..total_units).map(|i| (i as u32) * 14).collect();
            Reveal {
                visible_from: 0,
                shown: 0,
                segment: Some(SegmentReveal {
                    origin_ms: origin.max(1),
                    start: 0,
                    reveal_ms: Arc::from(offsets),
                }),
                unit_times: None,
                hidden_from: total_u32,
            }
        }
        _ => Reveal::full(total_u32),
    };
    let mut view = DisplayView::empty(entrance);
    view.revision = rev;
    view.doc = Arc::new(doc);
    view.speaker = Speaker {
        name: speaker.to_owned(),
        ..Speaker::default()
    };
    view.reveal = reveal;
    view.entrance = entrance;
    view.empty = false;
    view
}

impl CaptureAdapter for NanaTypeCaptureAdapter {
    fn begin_shot(&mut self, shot: &ShotRequest) -> Result<(), AgentError> {
        let setup = shot.setup.as_ref().and_then(Value::as_object);
        let skin = setup
            .and_then(|s| s.get("skin"))
            .and_then(Value::as_str)
            .unwrap_or("nanatype.halo")
            .to_owned();
        let locale_tag = setup
            .and_then(|s| s.get("locale"))
            .and_then(Value::as_str)
            .unwrap_or("zh-CN");
        let locale = Locale::from_tag(locale_tag)
            .ok_or_else(|| AgentError(format!("unknown locale {locale_tag:?}")))?;
        let speaker_override = setup
            .and_then(|s| s.get("speaker"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let input_mode = setup
            .and_then(|s| s.get("input_mode"))
            .and_then(Value::as_str)
            .unwrap_or("compose");
        let single_line = setup
            .and_then(|s| s.get("single_line"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let text_size = setup
            .and_then(|s| s.get("text_size"))
            .and_then(Value::as_f64)
            .map(|v| v as f32);
        let preset_id = setup
            .and_then(|s| s.get("preset"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let time_offset_ms = setup
            .and_then(|s| s.get("initial_idle_ms"))
            .and_then(Value::as_u64)
            .unwrap_or(0);

        let dark = shot.theme == Some(ThemeName::Dark) || scenarios::dark_chrome(&skin);
        let appearance = if dark { "dark" } else { "light" };
        // SAFETY: capture runner is single-threaded across shots.
        unsafe { std::env::set_var("NANATYPE_SNAPSHOT_APPEARANCE", appearance) };

        let (scene, mut core) = scenarios::setup(&self.registry, &self.work, &skin, locale, |s| {
            if let Some(sp) = &speaker_override {
                s.general.characters[0].name = sp.clone();
            }
            if input_mode == "mirror" {
                s.general.input_mode = InputMode::Mirror;
            }
        });

        let mut settings = (*scene.ui.chrome.settings.get_untracked()).clone();
        let mut rebuilt = false;
        if let Some(pid) = &preset_id
            && let Some(p) = scene.skin.presets.get(pid)
        {
            settings
                .skin
                .personalizations
                .entry(skin.clone())
                .or_default()
                .params = p.values.clone();
            rebuilt = true;
        }
        if single_line {
            settings.overlays.display.template =
                Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.to_owned());
            settings.skin.overrides.overflow = None;
            rebuilt = true;
        }
        if let Some(ts) = text_size {
            settings
                .skin
                .personalizations
                .entry(skin.clone())
                .or_default()
                .display
                .text_size = Some(ts);
            rebuilt = true;
        }

        let active_skin = if rebuilt {
            let prepared = Arc::new(nanatype::skin_theme::personalized(
                &scene.skin,
                &settings,
                &skin,
            ));
            let restore = prepared.dialogue.overflow;
            let prepared = nanatype::skin_theme::for_window(prepared, single_line, restore);
            scene.ui.chrome.settings.set(Arc::new(settings.clone()));
            scene.ui.display.skin.set(prepared.clone());
            core = nanatype::core_bridge::core_from_settings(&settings, &prepared);
            scene
                .ui
                .display
                .display
                .set(Arc::new(core.display().clone()));
            prepared
        } else {
            scene.ui.display.skin.get_untracked()
        };

        scene.ui.lyrics.skin.set(active_skin.clone());

        if let Some(earlier) = setup
            .and_then(|s| s.get("earlier_lines"))
            .and_then(Value::as_array)
        {
            for (i, line) in earlier.iter().enumerate() {
                if let Some(txt) = line.as_str() {
                    core.handle(Cmd::SendMarkup(txt.into()), i as u64);
                    core.handle(Cmd::Skip, i as u64);
                }
            }
            core.handle(Cmd::ClearDisplay, earlier.len() as u64);
            scene
                .ui
                .history
                .rows_raw
                .set(Arc::new(core.history().iter().cloned().collect()));
            scene
                .ui
                .display
                .display
                .set(Arc::new(core.display().clone()));
        }

        let mut script_state = None;
        if let Some(lines_val) = setup
            .and_then(|s| s.get("script_lines"))
            .and_then(Value::as_array)
        {
            let lines: Vec<String> = lines_val
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let title = setup
                .and_then(|s| s.get("script_title"))
                .and_then(Value::as_str)
                .unwrap_or("Script")
                .to_owned();
            let initial_sent = setup
                .and_then(|s| s.get("script_initial_sent"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let cursor = initial_sent.min(lines.len());
            if cursor > 0 {
                let first_sent = &lines[cursor - 1];
                core.handle(Cmd::SendMarkup(first_sent.as_str().into()), 0);
                core.handle(Cmd::Skip, 1);
                scene
                    .ui
                    .display
                    .display
                    .set(Arc::new(core.display().clone()));
            }
            let st = ScriptState {
                title,
                lines,
                cursor,
            };
            scene.ui.input.script.set(Some(Arc::new(st.to_view())));
            script_state = Some(st);
        }

        if let Some(line) = setup
            .and_then(|s| s.get("initial_line"))
            .and_then(Value::as_str)
        {
            core.handle(Cmd::SendMarkup(line.into()), 0);
            core.handle(Cmd::Skip, 1);
            scene.ui.display.set(Arc::new(core.display().clone()));
        }

        let mut lyrics_rev = 0u64;
        if let Some(lyr) = setup
            .and_then(|s| s.get("initial_lyrics"))
            .and_then(Value::as_object)
        {
            lyrics_rev += 1;
            let primary = lyr
                .get("primary")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let secondary = lyr.get("secondary").and_then(Value::as_str);
            let speaker = lyr
                .get("speaker")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let view = build_lyrics_view(
                primary,
                secondary,
                speaker,
                active_skin.dialogue.text.color,
                core.display().entrance.clone(),
                None,
                lyrics_rev,
            );
            scene.ui.lyrics_display.set(Arc::new(view));
        }

        let leaked_id: &'static str = Box::leak(shot.id.clone().into_boxed_str());
        let mut rig = Rig::new(leaked_id, &self.work, scene.ui, core, scene.theme.clone());
        let mut surfaces = HashMap::new();
        let default_surface;
        if shot.surfaces.is_empty() {
            let idx = rig.display("display", shot.scale);
            surfaces.insert("main".into(), idx);
            default_surface = "main".into();
        } else {
            default_surface = shot.surfaces[0].name.clone();
            for s in &shot.surfaces {
                let idx = Self::mount_surface(&mut rig, s, shot.scale, shot.width, shot.height);
                surfaces.insert(s.name.clone(), idx);
            }
        }

        self.active = Some(ActiveShot {
            _scene: scene,
            rig,
            surfaces,
            default_surface,
            emitted_events: 0,
            theme: shot.theme,
            shot_clear: shot.clear,
            time_offset_ms,
            script: script_state,
            lyrics_rev,
        });
        Ok(())
    }

    fn step_to(
        &mut self,
        _frame: u32,
        t_ms: u64,
        _dt: Duration,
        events: &mut Vec<RecordedEvent>,
    ) -> Result<(), AgentError> {
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| AgentError("no active shot".into()))?;
        let eff_ms = t_ms.saturating_add(active.time_offset_ms);
        nanatype::clock::capture_at(eff_ms, || {
            active.rig.ui.display.now.set(eff_ms);
            active.rig.ui.history.now.set(eff_ms);
            active.rig.ui.lyrics.now.set(eff_ms);
            active.rig.drain_wakes(eff_ms);
            active.rig.pump(eff_ms);
            active.rig.prepare_frame(eff_ms);
        });
        Self::sync_events(active, t_ms, events);
        Ok(())
    }

    fn run_action(
        &mut self,
        action: &CaptureAction,
        ctx: &mut CaptureContext<'_>,
    ) -> Result<(), AgentError> {
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| AgentError("no active shot".into()))?;
        let t_ms = ctx.t_ms;
        let eff_ms = t_ms.saturating_add(active.time_offset_ms);
        let mut res = Ok(());
        nanatype::clock::capture_at(eff_ms, || match action {
            CaptureAction::App { cmd, args } => {
                let obj = args.as_ref().and_then(Value::as_object);
                match cmd.as_str() {
                    "send_markup" => {
                        let text = obj
                            .and_then(|o| o.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        active.rig.cmd(Cmd::SendMarkup(text.into()), eff_ms);
                    }
                    "send" => active.rig.send(eff_ms),
                    "clear_display" => active.rig.cmd(Cmd::ClearDisplay, eff_ms),
                    "skip" => active.rig.cmd(Cmd::Skip, eff_ms),
                    "completion" => {
                        let draft = obj.and_then(|o| o.get("draft")).and_then(Value::as_str);
                        active.rig.completion(draft);
                    }
                    "advance_ms" => {
                        let delta = obj
                            .and_then(|o| o.get("ms"))
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        active.time_offset_ms = active.time_offset_ms.saturating_add(delta);
                    }
                    "script_next" => {
                        if let Some(st) = active.script.as_mut()
                            && st.cursor < st.lines.len()
                        {
                            let next_markup = st.lines[st.cursor].clone();
                            st.cursor += 1;
                            active.rig.ui.input.script.set(Some(Arc::new(st.to_view())));
                            active.rig.cmd(Cmd::SendMarkup(next_markup.into()), eff_ms);
                        }
                    }
                    "set_lyrics" => {
                        let primary = obj
                            .and_then(|o| o.get("primary"))
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let secondary =
                            obj.and_then(|o| o.get("secondary")).and_then(Value::as_str);
                        let speaker = obj
                            .and_then(|o| o.get("speaker"))
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        active.lyrics_rev += 1;
                        let skin = active.rig.ui.lyrics_skin.get_untracked();
                        let entrance = active
                            .rig
                            .ui
                            .lyrics_display
                            .get_untracked()
                            .entrance
                            .clone();
                        let view = build_lyrics_view(
                            primary,
                            secondary,
                            speaker,
                            skin.dialogue.text.color,
                            entrance,
                            Some(eff_ms),
                            active.lyrics_rev,
                        );
                        active.rig.ui.lyrics_display.set(Arc::new(view));
                    }
                    other => res = Err(AgentError(format!("unknown NanaType app cmd {other:?}"))),
                }
                active.rig.pump(eff_ms);
            }
            CaptureAction::Type { text, surface }
                if surface.as_deref().is_none_or(|s| s == "input")
                    && active.surfaces.contains_key("input") =>
            {
                active.rig.type_text(text, eff_ms);
            }
            CaptureAction::Key {
                key, code, surface, ..
            } if surface.as_deref().is_none_or(|s| s == "input")
                && active.surfaces.contains_key("input") =>
            {
                active
                    .rig
                    .key(key, code.as_deref().unwrap_or(key.as_str()), eff_ms);
            }
            other => {
                let sname = match other {
                    CaptureAction::Click { surface, .. }
                    | CaptureAction::Hover { surface, .. }
                    | CaptureAction::Pointer { surface, .. }
                    | CaptureAction::Scroll { surface, .. }
                    | CaptureAction::Key { surface, .. }
                    | CaptureAction::Type { surface, .. }
                    | CaptureAction::SetValue { surface, .. }
                    | CaptureAction::SetField { surface, .. }
                    | CaptureAction::Viewport { surface, .. }
                    | CaptureAction::Clear { surface, .. } => surface.as_deref(),
                    _ => None,
                }
                .unwrap_or(&active.default_surface);
                match active.surfaces.get(sname) {
                    Some(&idx) => {
                        res = apply_action_to_runtime_session(
                            &mut active.rig.surfaces[idx].session,
                            other,
                        );
                        active.rig.pump(eff_ms);
                    }
                    None => {
                        res = Err(AgentError(format!("unknown surface {sname:?}")));
                    }
                }
            }
        });
        Self::sync_events(active, t_ms, ctx.events);
        res
    }

    fn capture_surface(&mut self, surface: &SurfaceRequest) -> Result<CaptureOutput, AgentError> {
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| AgentError("no active shot".into()))?;
        let idx = *active
            .surfaces
            .get(&surface.name)
            .ok_or_else(|| AgentError(format!("unknown surface {:?}", surface.name)))?;
        let clear = surface.clear.unwrap_or(active.shot_clear);
        let session = &mut active.rig.surfaces[idx].session;
        let (size, pixels) = session.screenshot_rgba()?;
        let info = session.describe();
        let opaque = match surface.clear {
            Some(c) => c.is_opaque(),
            None => info.clear[3] >= 0.999,
        };
        let _ = clear;
        Ok(CaptureOutput {
            frame: CaptureFrame::PainterRgba { size, pixels },
            opaque,
            scale: info.scale,
            theme: active.theme,
        })
    }

    fn end_shot(&mut self, _shot: &ShotRequest) -> Result<(), AgentError> {
        self.active = None;
        Ok(())
    }
}
