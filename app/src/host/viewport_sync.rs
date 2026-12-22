//! Viewport tracking: dialogue overflow scroll/page-breaks and split-pane/window
//! geometry persistence.

use std::collections::HashMap;

use nana_ui::runtime::RuntimeDocument;
use nana_ui_platform::{WindowGeometry, WindowId};
use nanatype_core::Cmd;
use nanatype_model::Overflow;

use crate::app::App;
use crate::msg::Msg;
use crate::ui::Stage;
use crate::ui::overflow::{self, Measure, PageKey};
use crate::windows::{AppWindow, OverlayId};

#[derive(Default)]
pub(super) struct ViewportSync {
    pub follow: overflow::Follow,
    pub pager: overflow::Pager,
    pub lyrics_follow: overflow::Follow,
    overflowing: overflow::Overflowing,
    lyrics_overflowing: overflow::Overflowing,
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
            &OverlayId::Display,
            AppWindow::DISPLAY_ID,
            &mut self.follow,
            Some(&mut self.pager),
            &mut self.overflowing,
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
            &OverlayId::Lyrics,
            AppWindow::LYRICS_ID,
            &mut self.lyrics_follow,
            None,
            &mut self.lyrics_overflowing,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_follow(
    app: &mut App,
    docs: &HashMap<WindowId, RuntimeDocument>,
    now: u64,
    ui: Stage,
    overlay: &OverlayId,
    window_id: WindowId,
    follower: &mut overflow::Follow,
    pager: Option<&mut overflow::Pager>,
    overflowing: &mut overflow::Overflowing,
) {
    let skin = app.effective_skin_for(overlay);
    let display = ui.display;
    let view = display.display.get_untracked();
    if view.exit.and_then(|e| e.presentation()).is_some() {
        return;
    }
    let mut mode = skin.dialogue.overflow;
    let mirror = *overlay == OverlayId::Display
        && app.settings.general.input_mode == nanatype_settings::InputMode::Mirror;
    if mode == Overflow::Page && (mirror || view.line.is_none() || *overlay == OverlayId::Lyrics) {
        mode = Overflow::Scroll;
    }
    let key = (!view.empty).then(|| PageKey::of(&view));
    let page = display.published_page().filter(|p| Some(p.key) == key);
    let measure = page.as_ref().and_then(|page| {
        let world = docs.get(&window_id)?.context().world();
        let (_, layout) = world.text_layout(display.text_node.get_untracked()?)?;
        let vertical = display.vertical_text(ui.chrome);
        if layout.is_vertical() != vertical {
            return None;
        }
        let end = layout.lines.last()?.source.end;
        if end < page.text_trimmed || end > page.text_len {
            return None;
        }
        let port = world.layout_box(display.text_port.get_untracked()?)?;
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
    let reduced = ui.chrome.reduced_motion.get_untracked();
    let (page_key, break_key) = match mode {
        Overflow::Page => (None, key),
        Overflow::Clip => (None, None),
        _ => (key, None),
    };
    let y = follower.frame(page_key, measure.as_ref(), now, reduced);
    if let Some(pager) = pager
        && let Some(breaks) = pager.frame(break_key, measure.as_ref())
        && let Some(line) = view.line
    {
        app.post(Msg::Core(Cmd::PageBreaks { line, breaks }));
    }
    display.text_overflowing.set_if_changed(overflowing.frame(
        key,
        display.size.get_untracked(),
        measure.as_ref(),
    ));
    if display.text_scroll.get_untracked() != y {
        display.text_scroll.set(y);
    }
}

pub(super) fn record_overlay_move_or_resize(
    app: &mut App,
    win: &AppWindow,
    geometry: WindowGeometry,
) -> bool {
    app.record_window_geometry(win, geometry);
    let (w, h) = geometry.logical_size;
    let Some(overlay) = win.overlay() else {
        return false;
    };
    app.record_custom_overlay_size(overlay, [w, h]);
    let unlocked = app
        .overlay_lock(overlay)
        .is_some_and(|lock| lock != nanatype_settings::Lock::Locked);
    let current = app.window_size_for(win);
    if unlocked && ((current.0 - w).abs() > 1.0 || (current.1 - h).abs() > 1.0) {
        app.set_overlay_size_for(overlay, Some([w, h]));
        true
    } else {
        false
    }
}
