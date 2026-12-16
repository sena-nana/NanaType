//! Unified draft editor state, plain-text policy gate, and monotonic version
//! fence shared with host routing and speech dictation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use nanatype_markup::parse;
use nanatype_model::{AssetRef, Document, Inline};

use super::EditorCommand;
use crate::ui::Ui;

/// Whether the current outgoing context permits inline images / atoms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DraftPolicy {
    #[default]
    Rich,
    /// Active Twitch chat sync restricts drafts to plain text.
    PlainTextOnly,
}

impl DraftPolicy {
    pub fn is_plain_text_only(self) -> bool {
        matches!(self, Self::PlainTextOnly)
    }
}

/// Lock-free monotonic draft mutation & IME composition fence shared across the
/// host input router and speech dictation controller.
#[derive(Debug, Clone, Default)]
pub struct DraftFence {
    version: Arc<AtomicU64>,
    composing: Arc<AtomicBool>,
}

impl DraftFence {
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    pub fn bump_version(&self) -> u64 {
        self.version.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn is_composing(&self) -> bool {
        self.composing.load(Ordering::Acquire)
    }

    pub fn set_composing(&self, composing: bool) {
        self.composing.store(composing, Ordering::Release);
    }

    /// True only when no draft edit has occurred since `expected` and IME
    /// composition is inactive.
    pub fn allows_dictation(&self, expected_version: u64) -> bool {
        self.version() == expected_version && !self.is_composing()
    }
}

/// Process-wide shared clipboard service unifying draft image paste,
/// editor context-menu Cut/Copy/Paste, and quick text copy into one handle.
#[derive(Clone, Copy, Default)]
pub(crate) struct SharedClipboard;

static SHARED_CLIPBOARD: std::sync::LazyLock<std::sync::Mutex<Option<arboard::Clipboard>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

impl SharedClipboard {
    fn with<R>(self, f: impl FnOnce(&mut arboard::Clipboard) -> R) -> Option<R> {
        let mut guard = SHARED_CLIPBOARD
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = arboard::Clipboard::new().ok();
        }
        guard.as_mut().map(f)
    }

    pub(crate) fn paste_text_available(self) -> bool {
        self.with(|cb| cb.get_text().map_or(true, |t| !t.is_empty()))
            .unwrap_or(false)
    }

    pub(crate) fn read_text(self) -> Result<Option<String>, nana_ui_platform::HostServiceError> {
        let Some(res) = self.with(|cb| cb.get_text()) else {
            return Err(nana_ui_platform::HostServiceError::Failed);
        };
        match res {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(_) => Err(nana_ui_platform::HostServiceError::Failed),
        }
    }

    pub(crate) fn write_text(
        self,
        text: &str,
    ) -> Result<(), nana_ui_platform::HostServiceError> {
        let Some(res) = self.with(|cb| cb.set_text(text)) else {
            return Err(nana_ui_platform::HostServiceError::Failed);
        };
        res.map_err(|_| nana_ui_platform::HostServiceError::Failed)
    }

    pub(crate) fn read_image(self) -> Option<(u32, u32, Vec<u8>)> {
        self.with(|cb| {
            let image = cb.get_image().ok()?;
            Some((
                image.width as u32,
                image.height as u32,
                image.bytes.into_owned(),
            ))
        })
        .flatten()
    }
}

/// Owns pending editor bridge commands, completion state,
/// plain-text policy gating, and the shared [`DraftFence`].
pub struct DraftController {
    pub policy: DraftPolicy,
    pub fence: DraftFence,
    pub rich_commands: Vec<EditorCommand>,
    pub focus_editor: bool,
    pub completer: crate::completion::Completer,
}

impl DraftController {
    pub fn new(fence: DraftFence) -> Self {
        Self {
            policy: DraftPolicy::Rich,
            fence,
            rich_commands: Vec::new(),
            focus_editor: false,
            completer: crate::completion::Completer::default(),
        }
    }

    pub fn set_policy(&mut self, policy: DraftPolicy) {
        self.policy = policy;
    }

    pub fn is_plain_text_only(&self) -> bool {
        self.policy.is_plain_text_only()
    }

    /// Gate inserting a new image/atom (sticker, pasted image, image picker).
    pub fn allow_new_image(&self) -> bool {
        !self.policy.is_plain_text_only()
    }

    /// Gate a whole-document edit that might introduce additional outgoing images.
    pub fn allow_image_growth(&self, candidate: &Document, baseline: &Document) -> bool {
        !self.policy.is_plain_text_only()
            || nanatype_model::outgoing::image_count(candidate)
                <= nanatype_model::outgoing::image_count(baseline)
    }

    pub fn bump_version(&self) -> u64 {
        self.fence.bump_version()
    }

    pub fn version(&self) -> u64 {
        self.fence.version()
    }

    pub fn take_bridge_state(&mut self) -> (Vec<EditorCommand>, bool) {
        (
            std::mem::take(&mut self.rich_commands),
            std::mem::take(&mut self.focus_editor),
        )
    }

    pub fn clipboard_image(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        SharedClipboard.read_image()
    }
}

/// Pictures `doc` shows: atoms and the avatars of mentioned viewers.
pub(crate) fn doc_assets(doc: &Document) -> Vec<AssetRef> {
    doc.paragraphs
        .iter()
        .flat_map(|p| &p.inlines)
        .filter_map(|i| match i {
            Inline::Atom(a) => Some(a.asset.clone()),
            Inline::Mention(m) => m.user.avatar.clone(),
            _ => None,
        })
        .collect()
}

/// Synchronize an actual editor event before reactive views read the draft.
pub fn sync_rich_draft(ui: Ui, rich: nana_ui_core::RichText) -> Document {
    let look = crate::ui::dialogue::Base::editor(&ui.skin.get_untracked()).look();
    let doc = crate::ui::rich::from_rich(&rich, &look);
    ui.editor_value.set(rich);
    ui.status.diagnostics.set(Arc::new(Vec::new()));
    ui.draft.set(Arc::new(doc.clone()));
    doc
}

pub(crate) fn quote(v: &str) -> String {
    if v.chars()
        .any(|c| c.is_whitespace() || matches!(c, ']' | '"' | '[' | '\\'))
    {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        v.to_owned()
    }
}

impl super::App {
    /// Keep [`DraftController::policy`] synchronized with active plain-text transports
    /// (currently Twitch chat sending).
    pub(crate) fn sync_draft_policy(&mut self) {
        let policy = if self.ui.chat.twitch.with_untracked(|t| t.sending) {
            DraftPolicy::PlainTextOnly
        } else {
            DraftPolicy::Rich
        };
        self.draft.set_policy(policy);
    }

    /// Replace the rich draft document and line metadata programmatically.
    pub(super) fn set_draft(&mut self, doc: Document, meta: nanatype_model::LineMeta) {
        self.ui.status.diagnostics.set(Arc::new(Vec::new()));
        self.set_parsed_draft(doc, meta);
    }

    /// Parse markup text and replace the rich draft document and line metadata.
    pub(super) fn set_markup_draft(&mut self, text: &str) {
        let parsed = parse(text);
        let locale = self.ui.locale.get_untracked();
        let diags: Vec<String> = parsed
            .diagnostics
            .iter()
            .filter(|d| !matches!(d.kind, nanatype_markup::DiagnosticKind::Unclosed(_)))
            .map(|d| {
                let pos = text[..d.range.start.min(text.len())].chars().count() + 1;
                let message = match &d.kind {
                    nanatype_markup::DiagnosticKind::UnknownTag(t) => format!("[{t}] ?"),
                    nanatype_markup::DiagnosticKind::BadValue { tag, value } => {
                        format!("[{tag}={value}] ?")
                    }
                    nanatype_markup::DiagnosticKind::UnmatchedClose(t) => format!("[/{t}] ?"),
                    other => format!("{other:?}"),
                };
                crate::ui::I18N.tr_in(
                    locale,
                    "editor-diagnostic",
                    &[("pos", pos.into()), ("message", message.into())],
                )
            })
            .collect();
        self.ui.status.diagnostics.set(Arc::new(diags));
        self.set_parsed_draft(parsed.doc, parsed.meta);
    }

    fn set_parsed_draft(&mut self, doc: Document, meta: nanatype_model::LineMeta) {
        self.ui.editor_value.set(self.editor_rich(&doc));
        self.ui.draft.set(Arc::new(doc.clone()));
        self.run(nanatype_core::Cmd::DraftMeta(meta));
        self.run(nanatype_core::Cmd::DraftChanged(doc));
        self.refresh_completion();
    }

    /// The editor's look: the dialogue text of the active skin.
    pub(super) fn editor_look(&self) -> crate::ui::rich::Look {
        self.appearance
            .editor_look(self.settings.assets.sticker_scale)
    }

    /// `doc` as the editor's rich text.
    pub(super) fn editor_rich(&self, doc: &Document) -> nana_ui_core::RichText {
        let urls = self.ui.asset_urls.get_untracked();
        self.appearance.editor_rich(
            doc,
            self.settings.assets.sticker_scale,
            &urls,
            self.ui.locale.get_untracked(),
        )
    }

    /// The user edited the rich text.
    pub(super) fn editor_changed(&mut self, rich: nana_ui_core::RichText) {
        let previous = self.session.core.draft().clone();
        let doc = sync_rich_draft(self.ui, rich);
        if !self.draft.allow_image_growth(&doc, &previous) {
            self.set_draft(previous, self.session.core.draft_meta());
            self.notice(self.ui.now_t("chat-images-unavailable"), true);
            return;
        }
        self.run(nanatype_core::Cmd::DraftChanged(doc));
        self.refresh_atom_urls();
    }

    /// A toolbar action applied to the rich editor.
    pub(super) fn tool(&mut self, tool: crate::msg::Tool) {
        self.speech_user_edit();
        if !self.draft.allow_new_image()
            && matches!(tool, crate::msg::Tool::Insert(Inline::Atom(_)))
        {
            self.notice(self.ui.now_t("chat-images-unavailable"), true);
            return;
        }
        self.draft.focus_editor = true;
        use crate::msg::Tool;
        use nana_ui::runtime::{RichAttrMask, RichEditCommand};
        use nana_ui_core::{PaintColor, RichSpanStyle, RichTextShadow, RichTextStroke};

        let attrs = self.ui.sel_attrs.get_untracked();
        let look = self.editor_look();
        let uniform = |mask: RichAttrMask| !attrs.mixed.contains(mask);
        let paint = |c: nanatype_model::Rgba8| PaintColor::srgb(crate::skin_theme::rgba(c));
        // Effects and pacing share one interned attribute per span.
        let (mut effects, mut pace) = match attrs.style.effect {
            Some(index) if uniform(RichAttrMask::EFFECT) => crate::ui::rich::attr_of(index),
            _ => Default::default(),
        };
        let command = match tool {
            Tool::Bold => {
                let on = uniform(RichAttrMask::WEIGHT)
                    && attrs.style.shape.weight.is_some_and(|w| w >= 600);
                RichEditCommand::SetAttrs(RichSpanStyle::new().weight(if on {
                    400.min(look.weight)
                } else {
                    700.max(look.weight + 200).min(900)
                }))
            }
            Tool::Italic => {
                let on = uniform(RichAttrMask::ITALIC) && attrs.style.shape.italic == Some(true);
                RichEditCommand::SetAttrs(RichSpanStyle::new().italic(!on))
            }
            Tool::Underline | Tool::Strike => {
                let mut d = attrs.style.paint.decoration.unwrap_or_default();
                if matches!(tool, Tool::Underline) {
                    d.underline = !(uniform(RichAttrMask::DECORATION) && d.underline);
                } else {
                    d.line_through = !(uniform(RichAttrMask::DECORATION) && d.line_through);
                }
                let mut s = RichSpanStyle::new();
                s.paint.decoration = Some(d);
                RichEditCommand::SetAttrs(s)
            }
            Tool::Color(c) => RichEditCommand::SetAttrs(RichSpanStyle::new().color(paint(c))),
            Tool::ResetColor => RichEditCommand::ClearAttrs(RichAttrMask::COLOR),
            Tool::Size(Some(nanatype_model::Size::Em(em))) => {
                RichEditCommand::SetAttrs(RichSpanStyle::new().size_em(em))
            }
            Tool::Size(Some(nanatype_model::Size::Px(px))) => {
                RichEditCommand::SetAttrs(RichSpanStyle::new().size(px))
            }
            Tool::Size(None) => RichEditCommand::ClearAttrs(RichAttrMask::SIZE),
            Tool::Font(None) => RichEditCommand::ClearAttrs(RichAttrMask::FAMILY),
            Tool::Font(Some(font)) => RichEditCommand::SetAttrs(look.font_style(&font)),
            Tool::Align(align) => {
                RichEditCommand::SetParagraphAlignment(align.map(crate::ui::rich::align_to_rich))
            }
            Tool::Stroke(st) => {
                let (w, c) = st
                    .map(|s| (s.width_px, s.color))
                    .unwrap_or((0.0, look.color));
                RichEditCommand::SetAttrs(
                    RichSpanStyle::new().stroke(
                        RichTextStroke::new(w, paint(c))
                            .placement(nana_ui_core::TextStrokePlacement::Under),
                    ),
                )
            }
            Tool::Shadow(sh) => {
                let mut s = RichSpanStyle::new();
                s.paint.shadows = Some(match sh {
                    Some(sh) => Arc::from([RichTextShadow::new(
                        [sh.dx, sh.dy],
                        sh.blur,
                        paint(sh.color),
                    )]),
                    None => Arc::from([]),
                });
                RichEditCommand::SetAttrs(s)
            }
            Tool::Ruby(text) => {
                RichEditCommand::SetRuby((!text.trim().is_empty()).then(|| text.trim().to_owned()))
            }
            Tool::Effect(_)
            | Tool::Emphasis(_)
            | Tool::Entrance(..)
            | Tool::ClearEntrance
            | Tool::Pace(_) => {
                match tool {
                    Tool::Effect(effect) => effects.switch(effect),
                    Tool::Emphasis(em) => {
                        effects.emphasis = match effects.emphasis {
                            Some(on) if on == em => None,
                            _ => Some(em),
                        }
                    }
                    Tool::Entrance(kind, ms) => {
                        effects.entrance = if effects.entrance.is_some_and(|e| e.kind == kind) {
                            None
                        } else {
                            Some(nanatype_model::Entrance {
                                kind,
                                ms: ms.unwrap_or(
                                    self.appearance.skin.dialogue.reveal.entrance.ms.max(120),
                                ),
                            })
                        };
                    }
                    Tool::ClearEntrance => effects.entrance = None,
                    Tool::Pace(p) => pace = p,
                    _ => unreachable!(),
                }
                RichEditCommand::SetAttrs(
                    RichSpanStyle::new().effect(crate::ui::rich::attr_index_any(&effects, pace)),
                )
            }
            // Built the way the editor's text builds it: a tag for a marker,
            // a picture at its own aspect.
            Tool::Insert(inline) => {
                let doc = Document::from_inlines(vec![inline]);
                self.ensure_urls(doc_assets(&doc));
                match self.editor_rich(&doc).objects().first() {
                    Some((_, object)) => RichEditCommand::InsertObject(object.clone()),
                    None => return,
                }
            }
            Tool::ClearFormat => RichEditCommand::ClearFormatting,
        };
        self.draft.rich_commands.push(command.into());
    }

    pub(super) fn insert_asset(&mut self, asset: AssetRef) {
        if !self.draft.allow_new_image() {
            self.notice(self.ui.now_t("chat-images-unavailable"), true);
            return;
        }
        self.tool(crate::msg::Tool::Insert(Inline::Atom(
            nanatype_model::Atom {
                kind: nanatype_model::AtomKind::Image,
                asset,
                height_em: 2.0,
                alt: String::new(),
                effects: Default::default(),
            },
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_only_when_needed() {
        assert_eq!(quote("cats/hi"), "cats/hi");
        assert_eq!(quote("file:C:/My Pics/a.png"), "\"file:C:/My Pics/a.png\"");
    }
}
