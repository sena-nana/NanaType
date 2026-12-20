//! Every built-in skin's dialogue box in its wide, single-line and vertical
//! layouts, with a speaker and a reply quote. Set `NANATYPE_DIALOGUE_PARITY`
//! to a directory to write the frames, then compare two runs pixel by pixel
//! when the dialogue box's structure changes.

mod common;

use nana_ui_devtools::agent::AgentSession;
use nanatype::assets;
use nanatype::i18n::Locale;
use nanatype::skin_fonts::{BuiltinFontSet, register_with_nana_ui};
use nanatype::ui::{Ui, effects::sweep};
use nanatype_core::Cmd;
use nanatype_model::{ChatRef, ChatUser, SourceKind};
use nanatype_settings::Settings;
use std::sync::Arc;

const CAPTURES: &str = "NANATYPE_DIALOGUE_PARITY";

#[test]
fn every_builtin_dialogue_box_renders_its_layouts() {
    let registry = common::registry();
    let mut fonts = BuiltinFontSet::default();
    for entry in registry.entries() {
        let loaded = registry.load(&entry.id).unwrap();
        let base = &loaded.skin;
        let wanted: Vec<&str> = [&base.fonts.body, &base.fonts.name, &base.fonts.accent]
            .into_iter()
            .chain(base.fonts.latin.as_ref())
            .filter_map(|spec| spec.file.as_deref())
            .filter(|file| nanatype_skin::is_builtin_font(file))
            .collect();
        fonts.sync(wanted, nanatype_skin::builtin_font, register_with_nana_ui);
        let urls = Arc::new(assets::skin_image_urls(&*loaded.files, loaded.files.list()));
        let short = entry.id.trim_start_matches("nanatype.");
        let mut cases = vec![("wide", false, false), ("single", true, false)];
        if base.dialogue.responsive.is_some() {
            cases.push(("vertical", false, true));
        }
        for (case, single_line, vertical) in cases {
            let mut settings = Settings::default();
            settings.skin.id = entry.id.clone();
            if single_line {
                settings.overlays.display.template =
                    Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.to_owned());
            }
            settings.overlays.display.vertical_text = vertical;
            settings.playback.typing = false;
            settings.playback.punctuation_pauses = false;
            settings.integrations.chat.quote_on_display = true;
            let skin = Arc::new(nanatype::skin_theme::prepare(
                &nanatype::skin_theme::personalized(base, &settings, &entry.id),
                &Default::default(),
                &Default::default(),
                "zh-CN",
            ));
            let restore = skin.dialogue.overflow;
            let skin = nanatype::skin_theme::for_window(skin, single_line, restore);
            let (w, h) = if vertical {
                (320.0, 620.0)
            } else {
                let d = &skin.dialogue;
                (
                    d.region[0] + d.overscan * 2.0,
                    d.region[1] + d.overscan * 2.0,
                )
            };
            if vertical {
                settings.overlays.display.size = Some([w, h]);
            }
            let ui = Ui::new(Arc::new(settings.clone()), skin.clone(), Locale::ZhCn);
            ui.display.asset_urls.set(urls.clone());
            let mut core = nanatype::core_bridge::core_from_settings(&settings, &skin);
            let start = 100_000;
            core.handle(
                Cmd::SendMarkup("今晚的星星很亮，[b]一起看看[/b]吧 Stars ♡".into()),
                start,
            );
            let mut view = core.display().clone();
            view.speaker.name = "七七".into();
            view.reply = Some(ChatRef {
                user: ChatUser {
                    uid: String::new(),
                    name: "小夜".into(),
                    avatar: None,
                },
                text: "晚上好呀".into(),
                kind: SourceKind::Chat,
            });
            ui.display.display.set(Arc::new(view));
            let mut session =
                common::session().mount_at(start, w.round() as u32, h.round() as u32, move || {
                    nanatype::ui::scene::display_window(ui)
                });
            session.set_gpu_renderers(sweep::renderers());
            session.set_clear(Some([0.; 4]));
            let rgba = common::frame(
                &mut session,
                ui,
                start + 6_000,
                6_000,
                &format!("{short}-{case}"),
                CAPTURES,
            );
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "{short}-{case} drew nothing"
            );
        }
    }
}
