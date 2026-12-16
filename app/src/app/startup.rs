use super::blive_feeds::BliveFeedManager;
use super::demo_editor;
use crate::i18n::Locale;
use crate::msg::Msg;
#[cfg(feature = "updates")]
use crate::msg::UpdateMsg;
use crate::msg::{ChatMsg, ObsMsg, StickerMsg, TwitchMsg};
use crate::paths::Paths;
use crate::scheduler::Scheduler;
use crate::services::chat_assets::ChatAssets;
use crate::services::hotkeys::Hotkeys;
use crate::skin_theme;
use crate::ui::Ui;
use nana_ui::RuntimeProgramContext;
use nanatype_audio::{AudioEngine, AudioHandle};
use nanatype_bridge::BridgeHandle;
use nanatype_settings::{GeometryStore, Settings};
use std::sync::Arc;
use std::time::Duration;

/// Background services started with the app; each posts back into the program.
pub(super) struct Workers {
    pub scheduler: Scheduler,
    pub audio: AudioHandle,
    pub bridge: BridgeHandle,
    pub chat_assets: ChatAssets,
    pub hotkeys: Hotkeys,
    pub twitch: nanatype_chat::twitch::TwitchHandle,
    pub blive: BliveFeedManager,
    pub obs: nanatype_bridge::obs::ObsHandle,
    pub sticker_manager: crate::stickers::Manager,
    pub telegram: crate::stickers::telegram::Service,
    #[cfg(feature = "updates")]
    pub updater: crate::services::updater::Updater,
}

impl Workers {
    pub fn start(
        paths: &Paths,
        settings: &Settings,
        post: impl Fn(Msg) + Clone + Send + Sync + 'static,
    ) -> Self {
        Self {
            scheduler: Scheduler::start(post.clone()),
            audio: AudioEngine::start(settings.sound.device.clone(), forward(&post, Msg::Audio)),
            bridge: BridgeHandle::new(forward(&post, Msg::Bridge)),
            chat_assets: ChatAssets::start_batched(
                paths.blobs(),
                forward(&post, |batch: Vec<crate::chat::ChatMessage>| {
                    Msg::Chat(ChatMsg::Batch(batch.into_iter().map(Arc::new).collect()))
                }),
                forward(&post, |e| Msg::Chat(ChatMsg::AssetReady(e))),
            ),
            hotkeys: Hotkeys::start(
                forward(&post, Msg::Hotkey),
                forward(&post, Msg::HotkeyStatus),
            ),
            twitch: nanatype_chat::twitch::TwitchHandle::new(
                paths.config.clone(),
                forward(&post, |e| Msg::Twitch(TwitchMsg::Event(e))),
            ),
            blive: BliveFeedManager::new(
                post.clone(),
                super::secret::LazySecret::new(
                    &paths.config,
                    "blivechat-auth",
                    super::secret::SecretSlot::BlivechatAuth,
                    &crate::diag::BLIVECHAT_SECRET_FAILED,
                    true,
                    forward(&post, |e| Msg::System(crate::msg::SystemMsg::Secret(e))),
                ),
                super::secret::LazySecret::new(
                    &paths.config,
                    "laplace-token",
                    super::secret::SecretSlot::LaplaceToken,
                    &crate::diag::LAPLACE_SECRET_FAILED,
                    true,
                    forward(&post, |e| Msg::System(crate::msg::SystemMsg::Secret(e))),
                ),
            ),
            obs: nanatype_bridge::obs::ObsHandle::new(forward(&post, |e| {
                Msg::Obs(ObsMsg::Event(e))
            })),
            sticker_manager: crate::stickers::Manager::new(
                &paths.data,
                forward(&post, |e| Msg::Sticker(StickerMsg::Event(e))),
            ),
            telegram: crate::stickers::telegram::Service::new(
                paths.data.clone(),
                paths.config.clone(),
                forward(&post, |e| Msg::Sticker(StickerMsg::TelegramEvent(e))),
            ),
            #[cfg(feature = "updates")]
            updater: crate::services::updater::Updater::new(
                paths.cache.join("updates"),
                forward(&post, |e| Msg::Update(UpdateMsg::Event(e))),
            ),
        }
    }
}

/// A callback posting each value wrapped in a message.
fn forward<T>(
    post: &(impl Fn(Msg) + Clone + Send + Sync + 'static),
    wrap: impl Fn(T) -> Msg + Send + Sync + 'static,
) -> impl Fn(T) + Send + Sync + 'static {
    let post = post.clone();
    move |value| post(wrap(value))
}

/// UI state seeded from settings, saved geometry and the platform.
pub(super) fn ui(
    ctx: &RuntimeProgramContext<Msg>,
    settings: &Settings,
    skin: &Arc<nanatype_skin::PreparedSkin>,
    locale: Locale,
    geometry: &GeometryStore,
    system_dark: bool,
) -> Ui {
    let ui = Ui::new(Arc::new(settings.clone()), skin.clone(), locale);
    let input_dock = geometry.input_dock.unwrap_or_default();
    ui.input.dock.set(input_dock);
    if let Some(chat_open) = geometry.input_chat_open {
        ui.input.chat_open.set(chat_open);
    }
    ui.chrome_dark.set(skin_theme::dark_mode(
        settings.accessibility.chrome,
        system_dark,
    ));
    ui.chrome_accent.set(settings.accessibility.accent);
    ui.chrome_contrast
        .set(settings.accessibility.high_contrast(ctx.high_contrast()));
    ui.settings_ui.system_text_scale.set(ctx.text_scale());
    ui.reduced_motion.set(settings.playback.reduced_motion);
    ui
}

/// Development switches: `NANATYPE_EXIT_AFTER` and (debug) `NANATYPE_DEMO`.
pub(super) fn dev_hooks(ctx: &RuntimeProgramContext<Msg>) {
    if let Some(ms) = std::env::var("NANATYPE_EXIT_AFTER")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            ctx.dispatch(Msg::Quit);
        });
    }
    if cfg!(debug_assertions) && std::env::var_os("NANATYPE_DEMO").is_some() {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            ctx.dispatch(Msg::PlaySample);
            if std::env::var("NANATYPE_DEMO").as_deref() == Ok("editor") {
                demo_editor(&ctx);
            }
        });
    }
}
