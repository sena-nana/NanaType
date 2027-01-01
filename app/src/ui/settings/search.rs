//! Live Settings Search index and result view.

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Activate, IconGlyph, ListItem, Stack, StatusBadge, Text};
use nana_ui_core::{AlignSpec, LengthSpec, RadiusTier, SemanticColorRole, StatusTone};

use super::{
    AssetsVoiceTab, DanmakuHistoryTab, LookPlaybackTab, SettingsRoute, StreamTab, TypingHotkeysTab,
};
use crate::ui::kit::{self, Type, gap, icon};
use crate::ui::sources::PlatformTab;
use crate::ui::{I18N, Ui};
use nanatype_settings::BilibiliSource;

#[derive(Clone, Copy)]
struct Entry {
    id: &'static str,
    title_key: &'static str,
    hint_key: Option<&'static str>,
    aliases: &'static str,
    route: SettingsRoute,
    advanced: bool,
    anchor_id: &'static str,
}

const ENTRIES: &[Entry] = &[
    // General
    Entry {
        id: "general-language",
        title_key: "general-language",
        hint_key: None,
        aliases: "language locale 中文 繁體 English 日本語 语言 語言 言語",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "general-language",
    },
    Entry {
        id: "general-appearance",
        title_key: "general-appearance",
        hint_key: None,
        aliases: "theme chrome light dark system 主题 外观 深色 浅色 外観 ダーク ライト",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "general-appearance",
    },
    Entry {
        id: "general-accent",
        title_key: "general-accent",
        hint_key: None,
        aliases: "accent blue pink color 主题色 配色 晴空蓝 樱花粉 アクセント",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "general-accent",
    },
    Entry {
        id: "close-action",
        title_key: "wb-close-action",
        hint_key: None,
        aliases: "close quit exit tray minimize 关闭 退出 最小化 托盘 關閉 最小化 トレイ 終了",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "close-action",
    },
    Entry {
        id: "general-accessibility",
        title_key: "general-accessibility",
        hint_key: Some("general-ui-scale-hint"),
        aliases: "accessibility contrast ui scale zoom 无障碍 高对比度 界面大小 缩放 アクセシビリティ",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "general-accessibility",
    },
    Entry {
        id: "general-proxy",
        title_key: "general-proxy",
        hint_key: Some("general-proxy-hint"),
        aliases: "proxy network socks5 http mirror github telegram download 网络 代理 镜像 下载 網路 代理 鏡像 ネットワーク プロキシ ミラー",
        route: SettingsRoute::General,
        advanced: true,
        anchor_id: "general-proxy",
    },
    Entry {
        id: "general-updates",
        title_key: "general-updates",
        hint_key: None,
        aliases: "update check github 更新 检查更新 アップデート",
        route: SettingsRoute::General,
        advanced: true,
        anchor_id: "general-updates",
    },
    // Characters (the menu on Appearance & Playback) and backup (General)
    Entry {
        id: "general-characters",
        title_key: "general-characters",
        hint_key: Some("general-speaker-hint"),
        aliases: "character speaker avatar color name profile preset look skin switch 角色 说话人 名字 头像 颜色 配置方案 方案 预设 外观 キャラクター プロファイル",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "look-characters",
    },
    Entry {
        id: "general-backup",
        title_key: "general-backup",
        hint_key: Some("backup-export-hint"),
        aliases: "backup export import restore reset migration 备份 迁移 导出 导入 恢复 默认 バックアップ",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "general-backup",
    },
    // Typing & Hotkeys
    Entry {
        id: "general-presence",
        title_key: "general-presence",
        hint_key: None,
        aliases: "presence resident summon 常驻 唤出 出現方法",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-presence",
    },
    Entry {
        id: "general-mode",
        title_key: "general-mode",
        hint_key: None,
        aliases: "input mode compose mirror 输入模式 编辑 逐句 镜像 入力モード ミラー",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-mode",
    },
    Entry {
        id: "general-script",
        title_key: "general-script",
        hint_key: Some("mode-script-hint"),
        aliases: "script teleprompter line by line 台本 脚本 按句发送 提词 台本 セリフ",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-script",
    },
    Entry {
        id: "general-input-opacity",
        title_key: "general-input-opacity",
        hint_key: Some("general-input-opacity-hint"),
        aliases: "input window opacity transparency 输入窗口 透明度 不透明度 入力ウィンドウ",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-input-opacity",
    },
    Entry {
        id: "general-input-edge-snap",
        title_key: "general-input-edge-snap",
        hint_key: Some("general-input-edge-snap-hint"),
        aliases: "snap edge dock screen margin 吸附 边缘 对齐 画面端 スナップ",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-input-edge-snap",
    },
    Entry {
        id: "general-quick-opacity",
        title_key: "general-quick-opacity",
        hint_key: Some("general-quick-opacity-hint"),
        aliases: "quick input bar opacity 快捷输入 透明度 クイック入力",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: false,
        anchor_id: "general-quick-opacity",
    },
    Entry {
        id: "auto-match",
        title_key: "auto-match",
        hint_key: Some("auto-match-enabled-hint"),
        aliases: "auto match regex rule highlight style effect sensitive word alert 自动匹配 正则 规则 高亮 样式 效果 敏感词 提示 自動マッチ 正規表現 NGワード",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::AutoMatch),
        advanced: false,
        anchor_id: "auto-match",
    },
    Entry {
        id: "auto-match-rules",
        title_key: "auto-match-rules",
        hint_key: None,
        aliases: "auto match regex rules pattern look markup 自动匹配 正则 规则 样式标记 ルール",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::AutoMatch),
        advanced: false,
        anchor_id: "auto-match-rules",
    },
    Entry {
        id: "playback-stagger",
        title_key: "playback-stagger",
        hint_key: None,
        aliases: "mirror stagger delay ms 镜像 字间隔 延迟 ミラー",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Typing),
        advanced: true,
        anchor_id: "playback-stagger",
    },
    Entry {
        id: "hotkeys-global",
        title_key: "hotkeys-global",
        hint_key: None,
        aliases: "hotkey shortcut keybind f9 summon 快捷键 全局热键 ショートカット",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Hotkeys),
        advanced: false,
        anchor_id: "hotkeys-global",
    },
    Entry {
        id: "hotkeys-local",
        title_key: "hotkeys-local",
        hint_key: None,
        aliases: "input shortcut enter send newline chat reply 输入框快捷键 发送 换行 弹幕快捷键",
        route: SettingsRoute::TypingHotkeys(TypingHotkeysTab::Hotkeys),
        advanced: false,
        anchor_id: "hotkeys-local",
    },
    // Look & Playback
    Entry {
        id: "skins",
        title_key: "settings-subtab-skins",
        hint_key: None,
        aliases: "skin theme library palette base text accent surface secondary params preset 皮肤 皮肤库 主题 色板 基础色板 文字色 强调色 表面色 辅助色 参数 预设 スキン パレット",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "skins",
    },
    Entry {
        id: "font-import",
        title_key: "font-import",
        hint_key: None,
        aliases: "font family typeface ttf otf 字体 字体导入 フォント",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "font-import",
    },
    Entry {
        id: "skins-single-line",
        title_key: "skins-single-line",
        hint_key: Some("skins-single-line-hint"),
        aliases: "single line subtitle ticker bar 单行 字幕 字幕条 一行 テロップ",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "skins-single-line",
    },
    Entry {
        id: "skins-hot-reload",
        title_key: "skins-hot-reload",
        hint_key: None,
        aliases: "skin hot reload watch 皮肤 自动重载 热重载 ホットリロード",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "skins-hot-reload",
    },
    Entry {
        id: "skins-advanced-effects",
        title_key: "skins-advanced-effects",
        hint_key: Some("skins-motion-hint"),
        aliases: "skin shader effects motion fps 30 60 皮肤 高级效果 动态 刷新率 シェーダー FPS",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "skins-advanced-effects",
    },
    Entry {
        id: "playback",
        title_key: "settings-subtab-playback",
        hint_key: None,
        aliases: "playback typing speed entrance flow queue 播放 打字机 速度 入场 流转 排队 再生",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Playback),
        advanced: false,
        anchor_id: "playback",
    },
    Entry {
        id: "playback-reduced",
        title_key: "playback-reduced",
        hint_key: None,
        aliases: "reduced motion animation 减少动态 减少动态效果 减弱动画 モーション",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Playback),
        advanced: false,
        anchor_id: "playback-reduced",
    },
    Entry {
        id: "sound",
        title_key: "settings-subtab-sound",
        hint_key: Some("sound-pack-hint"),
        aliases: "sound audio typing sound pack keystroke mechanical bubble volume device overlap 声音 打字音 打字音效 音效 音效包 按键音 机械键盘 气泡 音量 输出设备 防重叠 聲音 按鍵音 機械鍵盤 氣泡 防重疊 サウンド タイプ音 効果音 キー音 メカニカル 泡 重なり防止",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Sound),
        advanced: false,
        anchor_id: "sound",
    },
    Entry {
        id: "keystroke-sound",
        title_key: "playback-keystroke",
        hint_key: Some("playback-keystroke-hint"),
        aliases: "keystroke mechanical bubble keyboard typing sound 输入按键音 按键音 打字音 键盘音 机械键盘 气泡 輸入按鍵音 按鍵音 機械鍵盤 氣泡 キー音 タイプ音",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Sound),
        advanced: false,
        anchor_id: "keystroke-sound",
    },
    Entry {
        id: "sound-prevent-overlap",
        title_key: "playback-sound-prevent-overlap",
        hint_key: Some("playback-sound-prevent-overlap-hint"),
        aliases: "overlap choke fade typing keystroke 防重叠 重叠 淡出 防重疊 重疊 重なり防止 フェードアウト",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Sound),
        advanced: false,
        anchor_id: "sound-prevent-overlap",
    },
    Entry {
        id: "components",
        title_key: "settings-subtab-components",
        hint_key: Some("components-hint"),
        aliases: "component window overlay display history danmaku lyrics scene template lock on top size reset 组件 窗口 悬浮窗 场景 模板 展示框 锁定 穿透 置顶 尺寸 元件 視窗 コンポーネント ウィンドウ シーン ロック",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "components",
    },
    Entry {
        id: "component-look",
        title_key: "components-look",
        hint_key: None,
        aliases: "font size typography name plate box overflow page dialogue 字体 字号 排版 姓名框 展示框 超出 翻页 文本框 字型 フォント 名前",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "component-look",
    },
    Entry {
        id: "windows-background",
        title_key: "windows-background",
        hint_key: Some("windows-background-tip"),
        aliases: "chroma green background transparent capture 捕获背景 色键 绿幕 透明 クロマキー",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "windows-background",
    },
    Entry {
        id: "windows-vertical-text",
        title_key: "windows-vertical-text",
        hint_key: Some("windows-vertical-text-tip"),
        aliases: "vertical text name side 竖排文字 竖排姓名框 縦書き",
        route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        advanced: false,
        anchor_id: "windows-vertical-text",
    },
    // Assets & Voice
    Entry {
        id: "assets-stickers",
        title_key: "assets-stickers",
        hint_key: Some("assets-sticker-size-hint"),
        aliases: "sticker emote gif webp lottie 表情 贴纸 表情包 スタンプ",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Stickers),
        advanced: false,
        anchor_id: "assets-stickers",
    },
    Entry {
        id: "assets-phrases",
        title_key: "assets-phrases",
        hint_key: None,
        aliases: "phrase quick phrases macro 短语 快捷短语 定型文",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Phrases),
        advanced: false,
        anchor_id: "assets-phrases",
    },
    Entry {
        id: "telegram-stickers",
        title_key: "telegram-stickers",
        hint_key: None,
        aliases: "telegram t.me stickers 贴纸 スタンプ",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Stickers),
        advanced: false,
        anchor_id: "telegram-stickers",
    },
    Entry {
        id: "speech-input",
        title_key: "speech-input",
        hint_key: Some("speech-background-hint"),
        aliases: "voice speech dictation mic 语音 语音输入 麦克风 音声 認識",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice),
        advanced: false,
        anchor_id: "speech-input",
    },
    Entry {
        id: "speech-model",
        title_key: "speech-preset",
        hint_key: Some("speech-preset-hint"),
        aliases: "sensevoice qwen3-asr whisper ggml offline model 离线模型 模型文件 音声モデル",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice),
        advanced: false,
        anchor_id: "speech-model",
    },
    Entry {
        id: "tts",
        title_key: "tts",
        hint_key: Some("tts-enabled-hint"),
        aliases: "tts read aloud voice rate volume speak 朗读 配音 语速 音声 読み上げ",
        route: SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice),
        advanced: false,
        anchor_id: "tts",
    },
    // Danmaku & History
    Entry {
        id: "platforms",
        title_key: "settings-subtab-platforms",
        hint_key: None,
        aliases: "bilibili twitch blivechat laplace comet danmaku 直播平台 b站 弹幕 弹幕姬 彗星号 配信 コメント",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        advanced: false,
        anchor_id: "platforms",
    },
    Entry {
        id: "bilibili",
        title_key: "settings-bilibili",
        hint_key: None,
        aliases: "bilibili blivechat laplace b站 弹幕 弹幕姬 ライブチャット",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        advanced: false,
        anchor_id: "bilibili",
    },
    Entry {
        id: "twitch",
        title_key: "settings-twitch",
        hint_key: Some("tw-channel-hint"),
        aliases: "twitch chat oauth channel 频道 聊天",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        advanced: false,
        anchor_id: "twitch",
    },
    Entry {
        id: "comet-port",
        title_key: "int-comet-port",
        hint_key: Some("int-comet-port-hint"),
        aliases: "comet port 19400 彗星号 端口 ポート",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        advanced: true,
        anchor_id: "comet-port",
    },
    Entry {
        id: "chat-panel",
        title_key: "settings-subtab-chat-panel",
        hint_key: None,
        aliases: "chat panel danmaku filter style 弹幕面板 弹幕姬 筛选 样式 コメント",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::ChatPanel),
        advanced: false,
        anchor_id: "chat-panel",
    },
    Entry {
        id: "history",
        title_key: "settings-subtab-history",
        hint_key: Some("history-archive-enabled-hint"),
        aliases: "history archive export txt srt danmaku 历史记录 存档 导出 弹幕 履歴",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
        advanced: false,
        anchor_id: "history",
    },
    Entry {
        id: "history-advanced",
        title_key: "history-sync",
        hint_key: Some("history-archive-keep-hint"),
        aliases: "history sync hide latest archive keep days chat 出现时机 保留期限 保存弹幕 保持期間",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
        advanced: true,
        anchor_id: "history-advanced",
    },
    Entry {
        id: "interaction-vote",
        title_key: "interact-vote-section",
        hint_key: Some("interact-vote-options-hint"),
        aliases: "vote poll danmaku 投票 弹幕投票 投票 アンケート",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-vote",
    },
    Entry {
        id: "interaction-songs",
        title_key: "interact-song-section",
        hint_key: Some("interact-song-keyword-hint"),
        aliases: "song request queue 点歌 歌单 队列 リクエスト 曲",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-songs",
    },
    Entry {
        id: "interaction-counter",
        title_key: "interact-counter-section",
        hint_key: Some("interact-counter-value-hint"),
        aliases: "counter death count 计数器 死亡次数 計數器 カウンター デス",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-counter",
    },
    Entry {
        id: "interaction-keywords",
        title_key: "interact-keyword-section",
        hint_key: Some("interact-keywords-hint"),
        aliases: "keyword count 关键词 统计 弹幕 關鍵詞 キーワード 集計",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-keywords",
    },
    Entry {
        id: "interaction-countdown",
        title_key: "interact-countdown-section",
        hint_key: Some("interact-countdown-secs-hint"),
        aliases: "countdown timer 倒计时 计时器 倒數 カウントダウン タイマー",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-countdown",
    },
    Entry {
        id: "interaction-todo",
        title_key: "interact-todo-section",
        hint_key: Some("interact-todo-add-hint"),
        aliases: "todo checklist goals 待办 清单 任务 待辦 やること",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-todo",
    },
    Entry {
        id: "interaction-caption",
        title_key: "interact-caption-section",
        hint_key: Some("interact-caption-secs-hint"),
        aliases: "caption subtitle speech 字幕 语音 語音 字幕 音声",
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Interaction),
        advanced: false,
        anchor_id: "interaction-caption",
    },
    // Streaming
    Entry {
        id: "output-obs",
        title_key: "output-obs-title",
        hint_key: Some("output-spout-name-hint"),
        aliases: "obs spout spout2 syphon output capture 推流 输出 透明 配信出力",
        route: SettingsRoute::Stream(StreamTab::Output),
        advanced: false,
        anchor_id: "output-obs",
    },
    Entry {
        id: "obs-link",
        title_key: "obs-link",
        hint_key: Some("obs-link-hint"),
        aliases: "obs websocket auto size scene character captions 自动大小 场景 角色 字幕",
        route: SettingsRoute::Stream(StreamTab::Output),
        advanced: true,
        anchor_id: "obs-link",
    },
    Entry {
        id: "output-performance",
        title_key: "output-performance",
        hint_key: Some("output-gpu-high-hint"),
        aliases: "gpu cpu priority affinity performance 性能 显卡 处理器 親和性",
        route: SettingsRoute::Stream(StreamTab::Output),
        advanced: true,
        anchor_id: "output-performance",
    },
    Entry {
        id: "integrations-avatar",
        title_key: "settings-subtab-integrations",
        hint_key: Some("int-vts-hint"),
        aliases: "vtube studio vts nanalive avatar lipsync expr 口型 表情 主播联动 連携",
        route: SettingsRoute::Stream(StreamTab::Integrations),
        advanced: false,
        anchor_id: "integrations-avatar",
    },
    Entry {
        id: "integrations-osc-ws",
        title_key: "int-osc",
        hint_key: Some("int-ws-hint"),
        aliases: "osc websocket ws vnyan warudo vseeface 广播 端口",
        route: SettingsRoute::Stream(StreamTab::Integrations),
        advanced: true,
        anchor_id: "integrations-osc-ws",
    },
    Entry {
        id: "packages",
        title_key: "settings-packages",
        hint_key: None,
        aliases: "plugin package script js vue ntpkg 插件 资源包 プラグイン",
        route: SettingsRoute::Packages,
        advanced: false,
        anchor_id: "packages",
    },
    Entry {
        id: "lyrics-mode",
        title_key: "settings-subtab-lyrics",
        hint_key: Some("lyrics-enabled-hint"),
        aliases: "lyrics smtc lrc music lrclib netease qq song 歌词 歌词模式 音樂 歌詞",
        route: SettingsRoute::Stream(StreamTab::Lyrics),
        advanced: false,
        anchor_id: "lyrics-mode",
    },
    Entry {
        id: "lyrics-sources",
        title_key: "lyrics-section-sources",
        hint_key: Some("lyrics-local-dir-hint"),
        aliases: "lrc folder local lrclib netease qqmusic cache 本地歌词 歌词源 缓存",
        route: SettingsRoute::Stream(StreamTab::Lyrics),
        advanced: false,
        anchor_id: "lyrics-sources",
    },
    Entry {
        id: "lyrics-players",
        title_key: "lyrics-section-filtering",
        hint_key: Some("lyrics-filter-browsers-hint"),
        aliases: "player smtc browser block pin 播放器 浏览器 屏蔽 锁定",
        route: SettingsRoute::Stream(StreamTab::Lyrics),
        advanced: false,
        anchor_id: "lyrics-players",
    },
    // About
    Entry {
        id: "playbook",
        title_key: "playbook-title",
        hint_key: Some("playbook-subtitle"),
        aliases: "playbook guide tutorial tips 玩法指南 教程 新手 引导 ガイド",
        route: SettingsRoute::General,
        advanced: false,
        anchor_id: "playbook",
    },
    Entry {
        id: "about",
        title_key: "settings-about",
        hint_key: Some("about-logs-hint"),
        aliases: "about version check update logs diagnostics onboarding 关于 版本 检查更新 日志 诊断 新手引导 バージョン",
        route: SettingsRoute::About,
        advanced: false,
        anchor_id: "about",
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
    // Which component, and which group of settings, has it on the Skins &
    // components page.
    use super::{BuiltinComponent::Display, EditTab};
    let (component, tab) = match e.anchor_id {
        "skins-single-line" => (Some(Display), Some(EditTab::Template)),
        "component-look" => (Some(Display), Some(EditTab::Look)),
        "windows-background" | "windows-vertical-text" => (Some(Display), Some(EditTab::Window)),
        "font-import" => (None, Some(EditTab::Look)),
        "skins-hot-reload" | "skins-advanced-effects" => (None, Some(EditTab::Effects)),
        _ => (None, None),
    };
    let anchor = super::SettingsAnchor {
        route: e.route,
        advanced: e.advanced,
        anchor_id: e.anchor_id,
        component,
        tab,
    };
    let tab = &ui.settings_ui.platform_tab;
    match id {
        "twitch" => tab.set(PlatformTab::Twitch),
        "bilibili" => tab.set(PlatformTab::Bilibili),
        "comet-port" => return Some(comet_port(ui, anchor)),
        "speech-model" => return Some(speech_model(ui, anchor)),
        "general-characters" => ui.settings_ui.character_menu.set(true),
        _ => {}
    }
    Some(anchor)
}

/// The speech model preset row is hidden under System or Web backends; fall
/// back to the backend selector so the jump always lands on a visible setting.
fn speech_model(ui: Ui, anchor: super::SettingsAnchor) -> super::SettingsAnchor {
    let has_local = ui.chrome.settings.with_untracked(|s| {
        matches!(
            s.speech.backend,
            nanatype_settings::SpeechBackend::Auto | nanatype_settings::SpeechBackend::Local
        )
    });
    if has_local {
        anchor
    } else {
        super::SettingsAnchor {
            anchor_id: "speech-backend",
            ..anchor
        }
    }
}

/// The 彗星号 port shows, under Advanced, only on a platform tab that reads
/// from 彗星号. Until one does, open at the switch or choice that turns it on.
fn comet_port(ui: Ui, anchor: super::SettingsAnchor) -> super::SettingsAnchor {
    let tab = &ui.settings_ui.platform_tab;
    if tab.get_untracked() == PlatformTab::Twitch {
        tab.set(PlatformTab::Bilibili);
    }
    let other = tab.get_untracked() == PlatformTab::Other;
    let anchor_id = ui.chrome.settings.with_untracked(|s| {
        let b = &s.integrations.bilibili;
        match () {
            _ if other && s.integrations.comet.other_platforms => anchor.anchor_id,
            _ if other => "int-comet-other",
            _ if !b.enabled => "int-bili",
            _ if b.source != BilibiliSource::Comet => "int-bili-source",
            _ => anchor.anchor_id,
        }
    });
    super::SettingsAnchor {
        advanced: anchor_id == anchor.anchor_id,
        anchor_id,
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
    let page = I18N
        .t_in(locale, entry.route.page().label_key())
        .to_lowercase();
    let subtab = entry
        .route
        .subtab_key()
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
            let page_label = ui.now_t(entry.route.page().label_key());
            let breadcrumb = match entry.route.subtab_key() {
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
            item.style
                .set_padding_step(Some([kit::inset::step::CARD, kit::inset::step::ROW_Y]));
            let id = entry.id;
            widget(item)
                .key(format!("settings-search-result-{}", entry.id))
                .leading(
                    widget(
                        IconGlyph::new(entry.route.page().icon())
                            .size(icon::MD)
                            .decorative(),
                    )
                    .bind(|g: &mut IconGlyph| {
                        g.style.set_foreground(Some(SemanticColorRole::Accent));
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
                        ui.settings_ui.component_add.set(false);
                        ui.settings_ui.component.set(None);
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
