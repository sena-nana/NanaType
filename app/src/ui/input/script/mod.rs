//! Script in the input window: the lines that follow under the editor, the
//! sidebar's outline and the import form that takes the editor's place while
//! it is open. Its card lives in the card stack (`input::cards`).

mod import;
mod window;

use super::*;
use crate::app::script::{Form, View};
use crate::msg::ScriptMsg;

pub(super) use window::window;

/// The column of line numbers, wide enough for three digits.
pub(super) const NUMBER_W: f32 = 28.0;

pub(super) fn script_mode(ui: Ui) -> bool {
    ui.chrome.settings.with(|s| s.general.script)
}

pub(super) fn form_open(ui: Ui) -> bool {
    ui.input.script_form.with(Option::is_some)
}

pub(super) fn msg(m: ScriptMsg) -> Msg {
    Msg::Script(m)
}

pub(super) fn grow_shrink(l: &mut nana_ui_core::LayoutStyle) {
    l.flex_grow = Some(1.0);
    l.flex_shrink = Some(1.0);
    l.min_width = Some(LengthSpec::Px(0.0));
}

pub(super) fn label(text: String, kind: Type, color: SemanticColorRole) -> AnyView {
    widget(Text::new(text).style(kind.style()).color(color)).into_any()
}

pub(super) fn progress(ui: Ui, view: &View) -> String {
    let total = view.lines.len();
    if view.finished() {
        ui.tr("script-progress-done", &[("total", total.into())])
    } else {
        ui.tr(
            "script-progress",
            &[("index", (view.cursor + 1).into()), ("total", total.into())],
        )
    }
}

pub(super) fn edit_form(ui: Ui, f: impl FnOnce(&mut Form)) {
    if let Some(form) = ui.input.script_form.get_untracked() {
        let mut next = (*form).clone();
        f(&mut next);
        if next != *form {
            ui.input.script_form.set(Some(Arc::new(next)));
        }
    }
}
