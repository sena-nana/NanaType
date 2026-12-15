//! Viewport tracking: dialogue overflow scroll/page-breaks and split-pane/window
//! geometry persistence.

use std::collections::HashMap;
use std::sync::Arc;

use nana_ui::runtime::RuntimeDocument;
use nana_ui_platform::{WindowGeometry, WindowId};
use nanatype_core::Cmd;
use nanatype_model::Overflow;

use crate::app::App;
use crate::msg::Msg;
use crate::ui::Stage;
use crate::ui::overflow::{self, Measure, PageKey};
use crate::windows::{ManagedWindow, OverlayId, WindowKind};

#[derive(Default)]
pub(super) struct ViewportSync {
    pub follow: overflow::Follow,
    pub pager: overflow::Pager,
    pub lyrics_follow: overflow::Follow,
}

impl ViewportSync {
    pub fn follow_display(
        &mut self,
        app: &mut App,
        docs: &HashMap<WindowId, RuntimeDocument>,
        now: u64,
    ) {
        let stage = app.ui.stage;
        apply_follow(
            app,
            docs,
            now,
            stage,
            WindowKind::Display,
            &mut self.follow,
            Some(&mut self.pager),
        );
    }

    pub fn follow_lyrics(
        &mut self,
        app: &mut App,
        docs: &HashMap<WindowId, RuntimeDocument>,
        now: u64,
    ) {
        let stage = app.ui.lyrics_display();
        apply_follow(
            app,
            docs,
            now,
            stage,
            WindowKind::Lyrics,
            &mut self.lyrics_follow,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_follow(
    app: &mut App,
    docs: &HashMap<WindowId, RuntimeDocument>,
    now: u64,
    ui: Stage,
    kind: WindowKind,
    follower: &mut overflow::Follow,
    pager: Option<&mut overflow::Pager>,
) {
    let skin = if kind == WindowKind::Lyrics {
        app.appearance.lyrics_skin.clone()
    } else {
        app.appearance.skin.clone()
    };
    let view = ui.display.get_untracked();
    if view.exit.and_then(|e| e.presentation()).is_some() {
        return;
    }
    let mut mode = skin.dialogue.overflow;
    let mirror = kind == WindowKind::Display
        && app.settings.general.input_mode == nanatype_settings::InputMode::Mirror;
    if mode == Overflow::Page && (mirror || view.line.is_none() || kind == WindowKind::Lyrics) {
        mode = Overflow::Scroll;
    }
    let canvas = kind.canvas().unwrap_or(crate::canvas::Canvas::Display);
    let key = (!view.empty && mode != Overflow::Clip).then(|| PageKey::of(&view));
    let page = overflow::published_for(canvas).filter(|p| Some(p.key) == key);
    let measure = page.as_ref().and_then(|page| {
        let world = docs.get(&kind.id())?.context().world();
        let (_, layout) = world.text_layout(ui.text_node.get_untracked()?)?;
        let vertical = canvas.vertical_text(&app.settings, &skin);
        if layout.is_vertical() != vertical {
            return None;
        }
        let end = layout.lines.last()?.source.end;
        if end < page.text_trimmed || end > page.text_len {
            return None;
        }
        let port = world.layout_box(ui.text_port.get_untracked()?)?;
        let lines = overflow::line_spans(layout);
        let inline = (mode == Overflow::Ticker)
            .then(|| {
                let along = if vertical { port.height } else { port.width };
                overflow::inline_measure(layout, &lines, page, now, along)
            })
            .flatten();
        Some(Measure {
            vertical,
            lines,
            viewport: if vertical { port.width } else { port.height },
            glyphs: &page.glyphs,
            inline,
        })
    });
    let reduced = ui.reduced_motion.get_untracked();
    let (page_key, break_key) = match mode {
        Overflow::Page => (None, key),
        _ => (key, None),
    };
    let y = follower.frame(page_key, measure.as_ref(), now, reduced);
    if let Some(pager) = pager
        && let Some(breaks) = pager.frame(break_key, measure.as_ref())
        && let Some(line) = view.line
    {
        app.post(Msg::Core(Cmd::PageBreaks { line, breaks }));
    }
    if ui.text_scroll.get_untracked() != y {
        ui.text_scroll.set(y);
    }
}

pub(super) fn record_overlay_move_or_resize(
    app: &mut App,
    win: &ManagedWindow,
    geometry: WindowGeometry,
) -> bool {
    app.shell.windows.record_geometry_window(win, geometry);
    let (w, h) = geometry.logical_size;
    let Some(overlay) = win.overlay() else {
        return false;
    };
    if let OverlayId::Custom(cid) = overlay {
        app.ui.custom_overlay_sizes.update(|sizes| {
            let map = Arc::make_mut(sizes);
            map.insert(cid.clone(), [w, h]);
        });
    }
    let unlocked = overlay
        .window_config(&app.settings)
        .is_some_and(|o| o.lock != nanatype_settings::Lock::Locked);
    let current = app.window_size_for(win);
    if unlocked && ((current.0 - w).abs() > 1.0 || (current.1 - h).abs() > 1.0) {
        let profile = matches!(overlay, OverlayId::Display | OverlayId::History)
            .then(|| {
                crate::ui::settings::preview::load_draft(
                    &app.settings,
                    &app.settings.skin.id,
                    app.ui,
                )
                .profile(&app.appearance.skin)
                .ok()
            })
            .flatten();
        app.remember_overlay_size_for(overlay, [w, h], profile);
        true
    } else {
        false
    }
}
