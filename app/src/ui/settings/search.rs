//! Live Settings Search index and result view.

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Activate, IconGlyph, ListItem, Stack, StatusBadge, Text};
use nana_ui_core::{AlignSpec, LengthSpec, RadiusTier, SemanticColorRole, StatusTone};

use super::Page;
use crate::ui::kit::{self, Type, gap, icon};
use crate::ui::sources::PlatformTab;
use crate::ui::{I18N, Ui};
use nanatype_settings::BilibiliSource;

#[derive(Clone, Copy)]
struct Entry {
    id: &'static str,
    title_key: &'static str,
    hint_key: Option<&'static str>,
    subtab_key: Option<&'static str>,
    aliases: &'static str,
    page: Page,
    subtab: usize,
    advanced: bool,
}

const ENTRIES: &[Entry] = &[
    // General
    Entry {
        id: "general-language",
        title_key: "general-language",
        hint_key: None,
        subtab_key: None,
        aliases: "language locale 中文 繁體 English 日本語 语言 語言 言語",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-appearance",
        title_key: "general-appearance",
        hint_key: None,
        subtab_key: None,
        aliases: "theme chrome light dark system 主题 外观 深色 浅色 外観 ダーク ライト",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-accent",
        title_key: "general-accent",
        hint_key: None,
        subtab_key: None,
        aliases: "accent blue pink color 主题色 配色 晴空蓝 樱花粉 アクセント",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "close-action",
        title_key: "wb-close-action",
        hint_key: None,
        subtab_key: None,
        aliases: "close quit exit tray minimize 关闭 退出 最小化 托盘 關閉 最小化 トレイ 終了",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-accessibility",
        title_key: "general-accessibility",
        hint_key: Some("general-ui-scale-hint"),
        subtab_key: None,
        aliases: "accessibility contrast ui scale zoom 无障碍 高对比度 界面大小 缩放 アクセシビリティ",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-updates",
        title_key: "general-updates",
        hint_key: Some("general-update-proxy-hint"),
        subtab_key: None,
        aliases: "update check proxy github 更新 检查更新 代理 アップデート プロキシ",
        page: Page::General,
        subtab: 0,
        advanced: true,
    },
    // Roles & Profiles
    Entry {
        id: "general-characters",
        title_key: "general-characters",
        hint_key: Some("general-speaker-hint"),
        subtab_key: None,
        aliases: "character speaker avatar color name 角色 说话人 名字 头像 颜色 キャラクター",
        page: Page::RolesProfiles,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-profiles",
        title_key: "general-profiles",
        hint_key: Some("profile-hint"),
        subtab_key: None,
        aliases: "profile preset switch save 配置方案 方案 预设 プロファイル",
        page: Page::RolesProfiles,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-backup",
        title_key: "general-backup",
        hint_key: Some("backup-export-hint"),
        subtab_key: None,
        aliases: "backup export import restore reset migration 备份 迁移 导出 导入 恢复 默认 バックアップ",
        page: Page::RolesProfiles,
        subtab: 0,
        advanced: false,
    },
    // Typing & Hotkeys
    Entry {
        id: "general-presence",
        title_key: "general-presence",
        hint_key: None,
        subtab_key: Some("settings-subtab-typing"),
        aliases: "presence resident summon 常驻 唤出 出現方法",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-mode",
        title_key: "general-mode",
        hint_key: Some("mode-script-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "input mode compose mirror script 输入模式 编辑 镜像 台本 脚本 入力モード 台本",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-input-opacity",
        title_key: "general-input-opacity",
        hint_key: Some("general-input-opacity-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "input window opacity transparency 输入窗口 透明度 不透明度 入力ウィンドウ",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-input-edge-snap",
        title_key: "general-input-edge-snap",
        hint_key: Some("general-input-edge-snap-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "snap edge dock screen margin 吸附 边缘 对齐 画面端 スナップ",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "general-quick-opacity",
        title_key: "general-quick-opacity",
        hint_key: Some("general-quick-opacity-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "quick input bar opacity 快捷输入 透明度 クイック入力",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "text-match",
        title_key: "text-match",
        hint_key: Some("text-match-alert-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "sensitive word alert filter 敏感词 提示 过滤 NGワード",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "playback-stagger",
        title_key: "playback-stagger",
        hint_key: None,
        subtab_key: Some("settings-subtab-typing"),
        aliases: "mirror stagger delay ms 镜像 字间隔 延迟 ミラー",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "text-match-skip-symbols",
        title_key: "text-match-skip-symbols",
        hint_key: Some("text-match-skip-symbols-hint"),
        subtab_key: Some("settings-subtab-typing"),
        aliases: "sensitive skip symbols punctuation 敏感词 忽略符号 夹杂符号 NGワード",
        page: Page::TypingHotkeys,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "hotkeys-global",
        title_key: "hotkeys-global",
        hint_key: None,
        subtab_key: Some("settings-subtab-hotkeys"),
        aliases: "hotkey shortcut keybind f9 summon 快捷键 全局热键 ショートカット",
        page: Page::TypingHotkeys,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "hotkeys-local",
        title_key: "hotkeys-local",
        hint_key: None,
        subtab_key: Some("settings-subtab-hotkeys"),
        aliases: "input shortcut enter send newline chat reply 输入框快捷键 发送 换行 弹幕快捷键",
        page: Page::TypingHotkeys,
        subtab: 1,
        advanced: false,
    },
    // Look & Playback
    Entry {
        id: "skins",
        title_key: "settings-subtab-skins",
        hint_key: None,
        subtab_key: Some("settings-subtab-skins"),
        aliases: "skin theme library override color font overflow 皮肤 皮肤库 个性化 字体 スキン",
        page: Page::LookPlayback,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "font-import",
        title_key: "font-import",
        hint_key: None,
        subtab_key: Some("settings-subtab-skins"),
        aliases: "font family typeface ttf otf 字体 字体导入 フォント",
        page: Page::LookPlayback,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "skins-single-line",
        title_key: "skins-single-line",
        hint_key: Some("skins-single-line-hint"),
        subtab_key: Some("settings-subtab-skins"),
        aliases: "single line subtitle ticker bar 单行 字幕 字幕条 一行 テロップ",
        page: Page::LookPlayback,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "skins-hot-reload",
        title_key: "skins-hot-reload",
        hint_key: None,
        subtab_key: Some("settings-subtab-skins"),
        aliases: "skin hot reload watch 皮肤 自动重载 热重载 ホットリロード",
        page: Page::LookPlayback,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "skins-advanced-effects",
        title_key: "skins-advanced-effects",
        hint_key: Some("skins-motion-hint"),
        subtab_key: Some("settings-subtab-skins"),
        aliases: "skin shader effects motion fps 30 60 皮肤 高级效果 动态 刷新率 シェーダー FPS",
        page: Page::LookPlayback,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "playback",
        title_key: "settings-subtab-playback",
        hint_key: None,
        subtab_key: Some("settings-subtab-playback"),
        aliases: "playback typing speed entrance flow queue 播放 打字机 速度 入场 流转 排队 再生",
        page: Page::LookPlayback,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "playback-reduced",
        title_key: "playback-reduced",
        hint_key: None,
        subtab_key: Some("settings-subtab-playback"),
        aliases: "reduced motion animation 减少动态 减少动态效果 减弱动画 モーション",
        page: Page::LookPlayback,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "sound",
        title_key: "settings-subtab-sound",
        hint_key: Some("sound-pack-hint"),
        subtab_key: Some("settings-subtab-sound"),
        aliases: "sound audio typing sound pack keystroke mechanical bubble volume device overlap 声音 打字音 打字音效 音效 音效包 按键音 机械键盘 气泡 音量 输出设备 防重叠 聲音 按鍵音 機械鍵盤 氣泡 防重疊 サウンド タイプ音 効果音 キー音 メカニカル 泡 重なり防止",
        page: Page::LookPlayback,
        subtab: 2,
        advanced: false,
    },
    Entry {
        id: "keystroke-sound",
        title_key: "playback-keystroke",
        hint_key: Some("playback-keystroke-hint"),
        subtab_key: Some("settings-subtab-sound"),
        aliases: "keystroke mechanical bubble keyboard typing sound 输入按键音 按键音 打字音 键盘音 机械键盘 气泡 輸入按鍵音 按鍵音 機械鍵盤 氣泡 キー音 タイプ音",
        page: Page::LookPlayback,
        subtab: 2,
        advanced: false,
    },
    Entry {
        id: "sound-prevent-overlap",
        title_key: "playback-sound-prevent-overlap",
        hint_key: Some("playback-sound-prevent-overlap-hint"),
        subtab_key: Some("settings-subtab-sound"),
        aliases: "overlap choke fade typing keystroke 防重叠 重叠 淡出 防重疊 重疊 重なり防止 フェードアウト",
        page: Page::LookPlayback,
        subtab: 2,
        advanced: false,
    },
    Entry {
        id: "windows",
        title_key: "settings-subtab-windows",
        hint_key: Some("windows-lock-tip"),
        subtab_key: Some("settings-subtab-windows"),
        aliases: "window display history danmaku lock on top size reset 窗口 展示框 锁定 穿透 置顶 尺寸 ウィンドウ ロック",
        page: Page::LookPlayback,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "windows-background",
        title_key: "windows-background",
        hint_key: Some("windows-background-tip"),
        subtab_key: Some("settings-subtab-windows"),
        aliases: "chroma green background transparent capture 捕获背景 色键 绿幕 透明 クロマキー",
        page: Page::LookPlayback,
        subtab: 3,
        advanced: true,
    },
    Entry {
        id: "windows-vertical-text",
        title_key: "windows-vertical-text",
        hint_key: Some("windows-vertical-text-tip"),
        subtab_key: Some("settings-subtab-windows"),
        aliases: "vertical text name side 竖排文字 竖排姓名框 縦書き",
        page: Page::LookPlayback,
        subtab: 3,
        advanced: true,
    },
    // Assets & Voice
    Entry {
        id: "assets-stickers",
        title_key: "assets-stickers",
        hint_key: Some("assets-sticker-size-hint"),
        subtab_key: Some("settings-subtab-assets"),
        aliases: "sticker emote gif webp lottie 表情 贴纸 表情包 スタンプ",
        page: Page::AssetsVoice,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "assets-phrases",
        title_key: "assets-phrases",
        hint_key: None,
        subtab_key: Some("settings-subtab-assets"),
        aliases: "phrase quick phrases macro 短语 快捷短语 定型文",
        page: Page::AssetsVoice,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "telegram-stickers",
        title_key: "telegram-stickers",
        hint_key: None,
        subtab_key: Some("settings-subtab-assets"),
        aliases: "telegram t.me stickers 贴纸 スタンプ",
        page: Page::AssetsVoice,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "telegram-proxy",
        title_key: "telegram-proxy",
        hint_key: Some("telegram-proxy-hint"),
        subtab_key: Some("settings-subtab-assets"),
        aliases: "telegram bot token socks5 http proxy 代理 プロキシ",
        page: Page::AssetsVoice,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "speech-input",
        title_key: "speech-input",
        hint_key: Some("speech-background-hint"),
        subtab_key: Some("settings-subtab-voice"),
        aliases: "voice speech dictation mic 语音 语音输入 麦克风 音声 認識",
        page: Page::AssetsVoice,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "speech-model",
        title_key: "speech-preset",
        hint_key: Some("speech-preset-hint"),
        subtab_key: Some("settings-subtab-voice"),
        aliases: "sensevoice qwen3-asr whisper ggml offline model 离线模型 模型文件 音声モデル",
        page: Page::AssetsVoice,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "tts",
        title_key: "tts",
        hint_key: Some("tts-enabled-hint"),
        subtab_key: Some("settings-subtab-voice"),
        aliases: "tts read aloud voice rate volume speak 朗读 配音 语速 音声 読み上げ",
        page: Page::AssetsVoice,
        subtab: 1,
        advanced: false,
    },
    // Danmaku & History
    Entry {
        id: "platforms",
        title_key: "settings-subtab-platforms",
        hint_key: None,
        subtab_key: Some("settings-subtab-platforms"),
        aliases: "bilibili twitch blivechat laplace comet danmaku 直播平台 b站 弹幕 弹幕姬 彗星号 配信 コメント",
        page: Page::DanmakuHistory,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "bilibili",
        title_key: "settings-bilibili",
        hint_key: None,
        subtab_key: Some("settings-subtab-platforms"),
        aliases: "bilibili blivechat laplace b站 弹幕 弹幕姬 ライブチャット",
        page: Page::DanmakuHistory,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "twitch",
        title_key: "settings-twitch",
        hint_key: Some("tw-channel-hint"),
        subtab_key: Some("settings-subtab-platforms"),
        aliases: "twitch chat oauth channel 频道 聊天",
        page: Page::DanmakuHistory,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "comet-port",
        title_key: "int-comet-port",
        hint_key: Some("int-comet-port-hint"),
        subtab_key: Some("settings-subtab-platforms"),
        aliases: "comet port 19400 彗星号 端口 ポート",
        page: Page::DanmakuHistory,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "chat-panel",
        title_key: "settings-subtab-chat-panel",
        hint_key: None,
        subtab_key: Some("settings-subtab-chat-panel"),
        aliases: "chat panel danmaku filter style 弹幕面板 弹幕姬 筛选 样式 コメント",
        page: Page::DanmakuHistory,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "history",
        title_key: "settings-subtab-history",
        hint_key: Some("history-archive-enabled-hint"),
        subtab_key: Some("settings-subtab-history"),
        aliases: "history archive export txt srt danmaku 历史记录 存档 导出 弹幕 履歴",
        page: Page::DanmakuHistory,
        subtab: 2,
        advanced: false,
    },
    Entry {
        id: "history-advanced",
        title_key: "history-sync",
        hint_key: Some("history-archive-keep-hint"),
        subtab_key: Some("settings-subtab-history"),
        aliases: "history sync hide latest archive keep days chat 出现时机 保留期限 保存弹幕 保持期間",
        page: Page::DanmakuHistory,
        subtab: 2,
        advanced: true,
    },
    Entry {
        id: "interaction-vote",
        title_key: "interact-vote-section",
        hint_key: Some("interact-vote-options-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "vote poll danmaku 投票 弹幕投票 投票 アンケート",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-songs",
        title_key: "interact-song-section",
        hint_key: Some("interact-song-keyword-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "song request queue 点歌 歌单 队列 リクエスト 曲",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-counter",
        title_key: "interact-counter-section",
        hint_key: Some("interact-counter-value-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "counter death count 计数器 死亡次数 計數器 カウンター デス",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-keywords",
        title_key: "interact-keyword-section",
        hint_key: Some("interact-keywords-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "keyword count 关键词 统计 弹幕 關鍵詞 キーワード 集計",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-countdown",
        title_key: "interact-countdown-section",
        hint_key: Some("interact-countdown-secs-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "countdown timer 倒计时 计时器 倒數 カウントダウン タイマー",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-todo",
        title_key: "interact-todo-section",
        hint_key: Some("interact-todo-add-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "todo checklist goals 待办 清单 任务 待辦 やること",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "interaction-caption",
        title_key: "interact-caption-section",
        hint_key: Some("interact-caption-secs-hint"),
        subtab_key: Some("settings-subtab-interaction"),
        aliases: "caption subtitle speech 字幕 语音 語音 字幕 音声",
        page: Page::DanmakuHistory,
        subtab: 3,
        advanced: false,
    },
    // Stream & Extend
    Entry {
        id: "output-obs",
        title_key: "output-obs-title",
        hint_key: Some("output-spout-name-hint"),
        subtab_key: Some("settings-subtab-output"),
        aliases: "obs spout spout2 syphon output capture 推流 输出 透明 配信出力",
        page: Page::StreamExtend,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "obs-link",
        title_key: "obs-link",
        hint_key: Some("obs-link-hint"),
        subtab_key: Some("settings-subtab-output"),
        aliases: "obs websocket auto size scene profile captions 自动大小 场景 字幕",
        page: Page::StreamExtend,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "output-performance",
        title_key: "output-performance",
        hint_key: Some("output-gpu-high-hint"),
        subtab_key: Some("settings-subtab-output"),
        aliases: "gpu cpu priority affinity performance 性能 显卡 处理器 親和性",
        page: Page::StreamExtend,
        subtab: 0,
        advanced: true,
    },
    Entry {
        id: "integrations-avatar",
        title_key: "settings-subtab-integrations",
        hint_key: Some("int-vts-hint"),
        subtab_key: Some("settings-subtab-integrations"),
        aliases: "vtube studio vts nanalive avatar lipsync expr 口型 表情 主播联动 連携",
        page: Page::StreamExtend,
        subtab: 1,
        advanced: false,
    },
    Entry {
        id: "integrations-osc-ws",
        title_key: "int-osc",
        hint_key: Some("int-ws-hint"),
        subtab_key: Some("settings-subtab-integrations"),
        aliases: "osc websocket ws vnyan warudo vseeface 广播 端口",
        page: Page::StreamExtend,
        subtab: 1,
        advanced: true,
    },
    Entry {
        id: "packages",
        title_key: "settings-subtab-packages",
        hint_key: None,
        subtab_key: Some("settings-subtab-packages"),
        aliases: "plugin package script js vue ntpkg 插件 资源包 プラグイン",
        page: Page::StreamExtend,
        subtab: 2,
        advanced: false,
    },
    Entry {
        id: "lyrics-mode",
        title_key: "settings-subtab-lyrics",
        hint_key: Some("lyrics-enabled-hint"),
        subtab_key: Some("settings-subtab-lyrics"),
        aliases: "lyrics smtc lrc music lrclib netease qq song 歌词 歌词模式 音樂 歌詞",
        page: Page::StreamExtend,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "lyrics-sources",
        title_key: "lyrics-section-sources",
        hint_key: Some("lyrics-local-dir-hint"),
        subtab_key: Some("settings-subtab-lyrics"),
        aliases: "lrc folder local lrclib netease qqmusic cache 本地歌词 歌词源 缓存",
        page: Page::StreamExtend,
        subtab: 3,
        advanced: false,
    },
    Entry {
        id: "lyrics-players",
        title_key: "lyrics-section-filtering",
        hint_key: Some("lyrics-filter-browsers-hint"),
        subtab_key: Some("settings-subtab-lyrics"),
        aliases: "player smtc browser block pin 播放器 浏览器 屏蔽 锁定",
        page: Page::StreamExtend,
        subtab: 3,
        advanced: false,
    },
    // About
    Entry {
        id: "playbook",
        title_key: "playbook-title",
        hint_key: Some("playbook-subtitle"),
        subtab_key: None,
        aliases: "playbook guide tutorial tips 玩法指南 教程 新手 引导 ガイド",
        page: Page::General,
        subtab: 0,
        advanced: false,
    },
    Entry {
        id: "about",
        title_key: "settings-about",
        hint_key: Some("about-logs-hint"),
        subtab_key: None,
        aliases: "about version check update logs diagnostics onboarding 关于 版本 检查更新 日志 诊断 新手引导 バージョン",
        page: Page::About,
        subtab: 0,
        advanced: false,
    },
];

/// The ids of the search results available on this build that open a page
/// (the playbook result opens the guide instead).
pub fn result_ids() -> Vec<&'static str> {
    ENTRIES
        .iter()
        .filter(|e| entry_available(e) && e.id != "playbook")
        .map(|e| e.id)
        .collect()
}

/// Ready the page search result `id` opens (its platform tab, say) and say
/// where on it to scroll.
pub fn open_result(ui: Ui, id: &str) -> Option<super::SettingsAnchor> {
    let e = ENTRIES.iter().find(|e| e.id == id)?;
    let anchor = super::SettingsAnchor {
        page: e.page,
        subtab: e.subtab,
        advanced: e.advanced,
        title_key: e.title_key,
    };
    let tab = &ui.settings_ui.platform_tab;
    match id {
        "twitch" => tab.set(PlatformTab::Twitch),
        "bilibili" => tab.set(PlatformTab::Bilibili),
        "comet-port" => return Some(comet_port(ui, anchor)),
        _ => {}
    }
    Some(anchor)
}

/// The 彗星号 port shows, under Advanced, only on a platform tab that reads
/// from 彗星号. Until one does, open at the switch or choice that turns it on.
fn comet_port(ui: Ui, anchor: super::SettingsAnchor) -> super::SettingsAnchor {
    let tab = &ui.settings_ui.platform_tab;
    if tab.get_untracked() == PlatformTab::Twitch {
        tab.set(PlatformTab::Bilibili);
    }
    let other = tab.get_untracked() == PlatformTab::Other;
    let title_key = ui.chrome.settings.with_untracked(|s| {
        let b = &s.integrations.bilibili;
        match () {
            _ if other && s.integrations.comet.other_platforms => anchor.title_key,
            _ if other => "int-comet-other",
            _ if !b.enabled => "int-bili",
            _ if b.source != BilibiliSource::Comet => "int-bili-source",
            _ => anchor.title_key,
        }
    });
    super::SettingsAnchor {
        advanced: title_key == anchor.title_key,
        title_key,
        ..anchor
    }
}

fn entry_available(entry: &Entry) -> bool {
    match entry.id {
        "general-updates" => crate::UPDATES,
        "output-performance" => cfg!(windows),
        _ => true,
    }
}

fn effective_hint(entry: &Entry) -> Option<&'static str> {
    if entry.id == "output-obs" && cfg!(target_os = "macos") {
        Some("output-spout-name-hint-syphon")
    } else {
        entry.hint_key
    }
}

fn matches(ui: Ui, entry: &Entry, tokens: &[&str]) -> bool {
    let locale = ui.chrome.locale.get_untracked();
    let title = I18N.t_in(locale, entry.title_key).to_lowercase();
    let hint = effective_hint(entry)
        .map(|k| I18N.t_in(locale, k).to_lowercase())
        .unwrap_or_default();
    let page = I18N.t_in(locale, entry.page.label_key()).to_lowercase();
    let subtab = entry
        .subtab_key
        .map(|k| I18N.t_in(locale, k).to_lowercase())
        .unwrap_or_default();
    let aliases = entry.aliases.to_lowercase();
    tokens.iter().all(|tok| {
        title.contains(tok)
            || hint.contains(tok)
            || page.contains(tok)
            || subtab.contains(tok)
            || aliases.contains(tok)
    })
}

pub(super) fn results_page(ui: Ui, query: &str) -> AnyView {
    let lower = query.trim().to_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    let hits: Vec<&Entry> = ENTRIES
        .iter()
        .filter(|e| entry_available(e) && (tokens.is_empty() || matches(ui, e, &tokens)))
        .collect();

    if hits.is_empty() {
        return crate::ui::kit::empty_card(
            ui,
            ti::ZOOM_IN,
            "settings-search-empty-title",
            "settings-search-empty-body",
        );
    }

    let items: Vec<AnyView> = hits
        .into_iter()
        .map(|entry| {
            let page_label = ui.now_t(entry.page.label_key());
            let breadcrumb = match entry.subtab_key {
                Some(sub_key) => format!("{page_label} › {}", ui.now_t(sub_key)),
                None => page_label,
            };
            let title = ui.now_t(entry.title_key);
            let hint_line = effective_hint(entry).map(|k| ui.now_t(k));
            let adv_badge = entry.advanced.then(|| {
                widget(
                    StatusBadge::new(ui.now_t("settings-advanced-title"), StatusTone::Info)
                        .compact(true),
                )
                .into_any()
            });
            let mut item = ListItem::new(title.clone()).auto_height(true);
            item.style.padding_step = Some([kit::inset::step::CARD, kit::inset::step::ROW_Y]);
            let id = entry.id;
            widget(item)
                .key(format!("settings-search-result-{}", entry.id))
                .leading(
                    widget(
                        IconGlyph::new(entry.page.icon())
                            .size(icon::MD)
                            .decorative(),
                    )
                    .bind(|g: &mut IconGlyph| {
                        g.style.foreground = Some(SemanticColorRole::Accent);
                    }),
                )
                .content(
                    widget(kit::grow_column_step(gap::step::TIGHT)).children((
                        widget(
                            Stack::row(0.0)
                                .gap_step(gap::step::TIGHT)
                                .align(AlignSpec::Center)
                                .wrap(true)
                                .width(LengthSpec::Fill),
                        )
                        .children((
                            widget(Text::new(title).style(Type::Strong.style())),
                            adv_badge,
                        )),
                        widget(
                            Text::new(breadcrumb)
                                .style(Type::Caption.style())
                                .color(SemanticColorRole::AccentOnSoft),
                        ),
                        hint_line.map(|h| widget(Type::Caption.text(h))),
                    )),
                )
                .trailing(widget(
                    IconGlyph::new(ti::CHEVRON_RIGHT)
                        .size(icon::MD)
                        .role(SemanticColorRole::Muted)
                        .decorative(),
                ))
                .on_cx(move |_, _: &Activate, cx| {
                    if id == "playbook" {
                        ui.settings_ui.search.set(String::new());
                        ui.settings_ui.skins_library.set(false);
                        ui.input.playbook_open.set(true);
                        return;
                    }
                    if let Some(anchor) = open_result(ui, id) {
                        cx.dispatch_program_all(anchor.open(ui));
                    }
                })
                .into_any()
        })
        .collect();

    widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill))
        .key("settings-search-results")
        .children(kit::rows(items))
        .into_any()
}
