[简体中文](../usage.md) · [English](usage.md) · [日本語](../ja/usage.md)

# User Guide

> **Purpose:** Set up NanaType for live typing, chat, OBS, voice, history, stickers, and skins.
>
> **Start here:** [Basics](#basics) · [OBS](#connecting-to-obs) · [Voice and speech](#text-to-speech) · [History](#saving-and-searching-the-history) · [Accessibility](#accessibility)


Everything about day-to-day use: streaming platforms, OBS, sessions with friends, stickers and skins. For a feature overview, see the [README](../../README.en.md).

## Basics

1. On launch the input window appears near the bottom of the screen; after that it remembers wherever you move and resize it. Closing the input window hides it to the tray and keeps your draft; press F8 to bring it back. The display and history windows are transparent overlays.
2. Type your line straight into the input window and press **Enter** to send (Shift+Enter for a new line; you can switch to Ctrl+Enter in settings). Ctrl+↑ / ↓ recalls lines you have already sent, and Esc hides the window.
3. Select text and use the toolbar (or Ctrl+B / I / U) to make it bold, color it, add an outline, ruby, effects or rhythm. With nothing selected, the setting applies to whatever you type next. Pauses, page breaks, sounds, expressions and other markers appear as thin vertical bars between characters and take up no layout width, so line wrapping in the input window matches the display exactly.
4. Global hotkeys: **F8** shows the input window and **F9** brings up quick input (one plain-text line, sent as typed).
5. From the tray menu you can show or hide each window, lock the overlays, switch modes and skins, and open settings. The tray icon also shows the current state: a pink dot while mirroring, grayed out when both the display and history are hidden, and a small padlock while the overlays are locked.

The display, history, danmaku, lyrics, and custom scene overlays can be dragged with the left mouse button and scaled proportionally with the scroll wheel (the input window uses `InputWindowSettings` with `visible` and `always_on_top` only and is not a broadcast overlay).

Their right-click menu lets you close the window, switch the global skin or open skin adjustments, toggle **Always on top**, lock the window, and **Restore default position and size**.

Your own display can also continue playback, skip what is currently playing and clear the display; the history window can toggle avatars, names and timestamps, and clear this session's history via **Clear history › Confirm clear** (unavailable during a session with friends).

A locked window lets the mouse pass through; unlock it from the tray or from **Window** on its component under **Settings › Look & Playback › Skins & components**.

Closing a window only hides it — any enabled Spout2 / Syphon output keeps running, and native context menus never end up in the shared-texture output.

Input modes:

The editor supports scrolling with the wheel / trackpad and PageUp / PageDown navigation, with Shift to extend the selection. The context menu offers undo, redo, cut, copy, paste and select all. While an IME is composing, Enter, Esc and the arrow keys go to the IME first.

- **Compose & send**: finish writing, then send; the display plays it back at typewriter pace.
- **Live mirror**: the display follows your typing in real time; when you send, the line goes into history.

A separate **Script** switch works with either mode: import long text cut at full stops and send it line by line; the editor always holds the next line. See [Script](script-mode.md).

### Auto-match

Add rules under **Settings › Typing & Hotkeys › Auto-match**. Each rule is a regular expression and a style: opening [markup](markup.md) tags such as `[color=#e86a92][shake]`, put on the matched text when a line is sent (quick phrases and other ways of sending included). Tags you typed yourself win, and an earlier rule wins over a later one; a style holds opening tags only, with no text and no point tags such as `[wait]`. A rule with **Point out while typing** names its matches in the input window's bottom bar; it is only a hint, and the line can still be sent. A rule whose pattern or tags are wrong shows why under it and is skipped; the rest still run. An old sensitive-word list becomes one such alerting rule.

### Twitch chat and sending lines

1. Open **Settings › Twitch**, enter a channel name or `https://www.twitch.tv/channelname`, and turn on **Receive chat**. Reading chat does not require signing in.
2. To send lines, click **Sign in with Twitch**, open twitch.tv/activate and enter the code shown on the page. The token is kept in OS-protected storage (Windows DPAPI / macOS Keychain).
3. Turn on **Send lines to Twitch chat** and confirm; from then on, lines you send are posted to the channel as you. Long lines are split at 500 characters; if sending fails, the queue pauses so you can retry or skip.

For protocol, sign-in and rate-limit details, see [Twitch integration](twitch.md).

### Bilibili and other platforms

**Settings › Live platforms** has three tabs at the top: **Bilibili**, **Twitch** and **Other platforms**. One chat source connects at a time: turning one on turns the others off.

On **Bilibili**, turn on **Receive Bilibili chat** and choose a source:

- **Chat page link**: paste the link blivechat or LAPLACE Chat makes for OBS into **OBS link** and click **Save and connect**. NanaType works out which one it is:
  - blivechat: set up the room on its home page and copy the room link (the release's default `loader.html` link works too). Only a blivechat on this computer or your own server works, not the public blive.chat server.
  - LAPLACE: paste an OBS link in Event Fetcher mode or an Event Bridge address (such as `ws://localhost:9696`); see [LAPLACE integration](laplace.md). Links in Anonymous or Open Platform mode name nothing to connect to, and you are told to use Event Bridge or Event Fetcher instead.
  - An auth code or token in the link is kept in OS-protected storage (Windows DPAPI / macOS Keychain); nothing else in it is kept.
- **彗星号 (Comet)**: open the Comet client and start listening to your rooms; NanaType connects to it directly (port 19400 by default) and reads only its Bilibili rooms here. See [Comet integration](comet.md).

**Other platforms** has 彗星号 alone: turned on, it reads the rooms Comet listens to on Douyin, Kuaishou and other platforms besides Bilibili. Bilibili and the other platforms share Comet's port setting.

These messages show up in the chat panel, and @-mentions, replies and mixing into history work the same way. With no live room at hand, you can try blivechat mode against the mock server:

```bash
cargo run -p nanatype-chat --example mock_blivechat
```

For Comet mode, a mock server can stand in for the Comet client:

```bash
cargo run -p nanatype-chat --example mock_comet
```

### Connecting to OBS

- **Spout2**: turn on Spout2 output in **Settings › Output / OBS**. In OBS, install the Spout2 plugin, add *Spout2 Capture*, pick the sender name (default `NanaType Display` / `NanaType History` / `NanaType Danmaku` / `NanaType Lyrics`, plus any custom scene overlay senders) and set the composite mode to *Premultiplied Alpha*.
- **Separate outputs**: enable **Display**, **History**, **Lyrics**, the separate **Danmaku** window, or custom scene overlays under **Settings › Output / OBS** (custom overlay outputs are stored in global `settings.output.custom` so switching characters preserves their sender names). Enabled sender names must all be different.
- **Window capture**: *Window Capture* with the capture method *Windows 10 (1903 and up)*.
- **Syphon** (macOS): turn on Syphon output in **Settings › Output / OBS**. In OBS, add *Syphon Client*, pick the sender name (`NanaType Display` / `NanaType History` / `NanaType Danmaku` / `NanaType Lyrics`, or a custom overlay sender) and set the composite mode to *Premultiplied Alpha*. You can also capture the display window with *macOS Screen Capture*. Spout2 is Windows-only.
- **Stream captions**: with **Connect to OBS** on, turn on **Send as stream captions** under **Settings › Output / OBS**. Each line is sent with the stream as OBS's own closed captions (CEA-608) as it starts playing, worded as text to speech reads it (ruby as its base, stickers and markers left out). It works only while streaming, and viewers turn captions on in the platform's player. CEA-608 shows Latin letters only, so Chinese and Japanese text is dropped.
- **Switch character by scene**: also under **Connect to OBS**, add rules that pair an OBS scene with a character. When OBS's program scene changes to a scene in a rule (or is found there on connecting), that character and its look come into use; other scenes leave the character as it is. The scene list comes from OBS, and a rule whose scene or character has since been deleted is marked.

Turning an output off and back on within 5 seconds reuses the original sender, and the OBS picture comes back in a median of about 15–30 ms. For sender lifecycles and measurements with real OBS, see [OBS / Spout output](obs-spout.md).

### Character info

- The character menu on the right of the **Settings › Appearance & Playback** tabs edits who your lines are said by. Each character has a name, an avatar, a name colour for the name plate (**Use skin colour** goes back to the skin's) and, with **Own look** on, its own skin and settings (see [Character looks](#character-looks-export-and-import)). Add, duplicate, reorder and remove them; the last one cannot be removed. An empty name hides the name plate. The name and avatar of older versions become the first character.
- Switch with the character button in the input window's bottom bar (shown once there are two or more), the tray's **Character** submenu, or **Next character**, **Previous character** and each character's own key under **Settings › Hotkeys › Character switching**. The current character is remembered. Each line records its speaker when sent, so a later switch or rename never changes the history, the saved sessions or the `speaker` of `line_start` events.
- **Settings › Hotkeys** can also bind **Lock/unlock overlays** and **Show/hide history**. The tray's lock item does the same.

### Text to speech

- **Settings › Voice › Text to speech › Read sent lines aloud** (off by default) reads each line with the operating system's own voices as it starts on the display: AVSpeechSynthesizer on macOS; on Windows both the OneCore voices (WinRT, played through NanaType's own sound output, so on the output device chosen under **Sound**, with word timing) and the SAPI voices, each name listed once (the OneCore one kept). Nothing is downloaded and nothing leaves the computer; install more voices in the system settings, then choose **Refresh voices**.
- What is read is the line's text: ruby reads as its base, a mention as the viewer's name, and stickers, images and markers are left out. A line of only stickers or punctuation is not read.
- A new line cuts off the one being read.
- Pick a **Default voice** and one per character (the list shows the interface language's voices first; **Voice language** shows others or all). **Rate** and **Volume** apply to every voice, and **Test** plays a sample.
- **Also read viewer chat** is off by default. It reads with the default voice, after what is being said, and only chat that joins the history.
- **Type along with the voice** (off by default) makes the typewriter type word by word as the voice says them, each word up to where it is spoken. If the voice gives no word timing within 0.3 seconds (or reading fails or ends), the rest types at its own pace; continue and skip show it at once as always.
- While reading aloud is on, VTube Studio and NanaLive lip sync (and the `speaking` event) follows the voice instead of the typewriter. When the voice gives word timing, the mouth opens on each word's syllables and closes between words; otherwise it flaps at a steady pace.
- The switch, default voice, rate, volume and the options are global; each character keeps its own voice.

### Saving and searching the history

- **Autosave**: sent lines are saved by default to `history/` in the data folder, one JSON Lines file per session (e.g. `2026-11-02_213005.jsonl`), appended line by line, so a crash loses at most the line being written. Viewer chat is saved only with **Settings › History › Saved history › Also save viewer chat** on (off by default), and only the chat that joins the history. **Keep for (days)** defaults to 30: older sessions are deleted at startup, and 0 keeps them forever. **Clear history** only clears the window, never the saved files.
- **Viewing and exporting**: **Settings › History › Saved sessions** lists each session's start time and line count. **View** shows its lines (time · name · text; the newest 500 first, and **Show … earlier lines** at the top loads the batch before, back to the session's start), which export as `.txt`, or as `.srt` subtitles timed from the session's first line, each shown until the next starts or for a reading time by its length. **Delete** removes the session's file after a confirmation; **Open folder** shows where they are kept.
- **Search**: while the history window is unlocked, the search button in its top corner opens a field that filters the log by text or name (case-insensitive). The button again, or Esc, closes it and clears the filter. While the history window's Spout2/Syphon output is on there is no search, so the output always shows the whole log.

### Character looks, export and import

- **Character looks**: the skin and settings go with the characters. A character with **Own look** on has a look of its own, and switching to it brings the whole look. The character menu on the right of the **Settings › Appearance & Playback** tabs shows whose look is being edited; it also edits the current character in place (avatar, name, name colour, **Own look**, order, duplicate, remove), switches to another or creates one. Changes on those pages go straight into the current character's look: there is nothing to save. When the look switched to brings quick-phrase hotkeys that clash with a global hotkey (or with each other or a character's), the global one wins, the clashing ones stay unregistered until changed, and a notice names them (phrases before characters, each in list order).
- **Borrowed looks**: a character with **Own look** off keeps the look in use, so two characters can talk in one scene without the windows and skin changing per line. Appearance & Playback then says whose look the changes reach, and **Give it its own look** copies the look in use to it. At least one character keeps a look of its own. For one character in different setups (say "Karaoke" and "Just chatting"), duplicate its card and rename the copy.
- **What a look holds** (Settings Schema 16): playback, sound (but not the output device), the skin and its adjustments (but not the Settings window's light/dark look or hot reload; both are marked "Shared by all characters"), broadcast overlay state (display, history, danmaku, lyrics and custom overlays, not their screen positions — excluding `settings.input`, which uses `InputWindowSettings`), and quick phrases. Everything else is global: language, hotkeys, input behaviour, the history, integrations with their addresses and channels, outputs (including `settings.output.custom` for custom overlays), speech input, text to speech, updates, package/plugin state (`disabled_packages` for non-script resources vs `enabled_plugins` + `plugin_approvals` for script consent), and window positions on screen.
- **Profiles from earlier versions** become characters on the first start: each profile turns into a character card with that profile's look, its hotkey and OBS scene rules move to that character, **Next profile** becomes **Next character** where that is unbound, and the old `profiles` folder is kept as `profiles.migrated`.
- **Export**: **Settings › General › Backup and transfer › Export settings** saves all settings to a `.json` file carrying the app name, settings schema, export time and NanaType version, with integration addresses and channels and the character avatars (the images are embedded; any over 4 MB or not found are left out and counted afterwards). Sign-ins and passwords (Twitch, OBS, the blivechat code) live in the system keychain and are never exported; neither are the VTube Studio and NanaLive plugin tokens or a proxy's `user:password@`. What belongs to this computer stays behind as well: window positions, plugin approvals, audio devices, GPU and log options and sticker folders.
- **Import**: **Import settings** reads an exported file or a hand-copied `settings.json`. Files written in another settings version, older or newer, are refused. A confirmation lists what may change and asks how to apply the file, and nothing is applied before it. **Merge** puts what the file has over your settings and keeps the rest; its characters and quick phrases join yours, a same-named one taking the file's version. **Replace** puts the file's settings in place of yours, and what it lacks goes back to the default. Either way, the current settings are first backed up to `settings.previous.json`, and **Restore previous settings** undoes the import (pressing it again returns to the imported settings). A file without integrations keeps yours; your sign-ins are always kept. Embedded avatars are written to `avatars/` in the data folder.
- **Reset all to defaults**: after a confirmation, the settings go back to a new install's, keeping the language, the finished first-run guide and the sign-ins (keychain passwords are not touched and you stay signed in). The current settings are backed up first, so **Restore previous settings** undoes it. Window positions are not affected.

### Accessibility

- **Settings › General › Accessibility** changes only the app's own windows: Settings and the input window (with its history and chat panels). Skins, and what the display and history windows show (Spout2 / Syphon output included), always stay as they are.
- **High contrast**: **Follow system**, **Off** or **On**. On, the interface switches to opaque black and white with text at 7:1 or more, borders, control outlines and focus indicators at 3:1 or more, and heavier rules and focus rings. **Follow system** follows the Windows high-contrast theme and macOS **Increase contrast**, and changes the moment they do.
- **Interface size**: 80%–200% (100% by default) enlarges everything in the window together on top of the system's display scale: text, controls, icons and spacing, skin previews included. Windows' minimum sizes change at once, and an open window that is too small grows to fit.
- **Follow the system text size** (Windows only): uses **Settings › Accessibility › Text size** as the interface size, and follows it as it changes.
- **Reduce motion** is under **Settings › Playback** (it does not follow the system's reduce-motion setting).
- Every control has a name a screen reader announces, and switches and sliders report their state. Tab / Shift+Tab move between controls, Enter or Space operates them, Esc closes dialogs and pop-up menus. An action asked twice (clearing the history, deleting a saved session) puts the focus on its confirming button: Enter goes ahead, Esc backs out to the button you started from.
- These settings are global; switching characters does not change them.

### Checking for updates

NanaType checks GitHub Releases for new versions from **Settings › About**, and **Settings › General › Updates** checks automatically once a day by default.

A new installer is only opened after it passes verification.

Downloads try GitHub and the built-in proxies (gh-proxy.com, ghfast.top, ghproxy.net) in parallel, plus the app-wide proxy in **Settings › General › Advanced › Network**.

Proxies only carry the bytes: the version manifest is signed with Ed25519 and installers are checked against SHA-256.

See [Checking for updates](updates.md).

## Line markup

Lines are stored as BBCode-style markup, shared by quick phrases and templates. See [Line markup](markup.md) for the full reference.

```text
[@auto=1500]大家好！[wait=400][b][color=#e86a92]今天[/color][/b]也来[wave]打字[/wave]啦～
[pause][shake amp=2]哇！[/shake][se=coin][expr=smile]
[ruby=かんじ]漢字[/ruby][sticker=cats/hello h=1.6]
```

## Sticker packs

In **Settings › Stickers & Voice › Stickers** you can add a local image folder, an Echo-Live root folder (containing `res/data/emoji.js`) or an Echo-Live emote extension folder (containing `main.js`).

The **Sheep's pixel heads (static)** and **Sheep's animated emotes** presets are collab sticker packs, managed as sticker-pack plugins in **Settings › Plugins & packages** with a **Collab** label. They start out not downloaded and only go online when you click download; after that they use the same import and management flow as local folders.

On import, images, thumbnails and full GIF frame caches are prepared in the background; the list shows downloading, processing, ready or failed.

Once done everything works offline, the source files stay untouched, and unchanged content reuses its cache after a restart.

Changing an image or the emote definitions rebuilds the affected cache automatically; removing a pack only stops loading it and never deletes the original files.

In the input window's sticker panel, search by name or pack name and click to insert.

The result is still saved as NanaType markup such as `[sticker=sp/happy h=1.35]` or `[sticker=sprel/laugh h=4]`.

Animated stickers play in the preview, display, history and Spout / Syphon output; with reduced motion they show their first frame.

This feature only reads Echo-Live's image emote definitions and never runs extension scripts.

The sticker area on the right of the input window has **All** and per-series sub-tabs along the bottom; the sticker grid scrolls on its own and search only filters the current series. Drag one or more folders onto the sticker area or the sticker tab at the top to add them quickly; dropping on the tab opens the area automatically, and imported packs are managed together with the settings page.

The preset images come from [Echo-Live](https://github.com/sheep-realms/Echo-Live) and the [Sheep-realms animated emote extension](https://github.com/sheep-realms/Echo-Live-Sheep-realms-EmoteLab-Extension). Authors and image licenses are shown in the list, and the download folder keeps the source, definitions and license.

The Telegram section of **Settings › Stickers & Voice › Stickers** lets you sign in to a Telegram account and find sticker packs with the official search, or download a whole pack by entering its name or `https://t.me/addstickers/packname`.

The first sign-in needs your own API ID and API Hash from [my.telegram.org](https://my.telegram.org), a phone number with country code, then the code you receive and your optional two-step verification password.

Clicking **Connect / log in** again restores the local session without re-entering credentials.

Telegram downloads use the app-wide proxy in **Settings › General › Advanced › Network** when it is an `http://` or `socks5://` proxy (authenticated `socks5://user:password@host:port` works too); a GitHub mirror prefix there, or an empty field, means the system proxy or a direct connection.

Static WebP, TGS vector animations and VP9 WebM with transparency are supported.

After downloading, packs go through the same parsing, pre-transcoding and registration as local folders, appear in the same sticker list and bottom series tabs, and are identified as `tg_packname/fileID`.

Animations are converted to full PNG frame caches that work offline after a restart; animations beyond Telegram's size or duration limits, or beyond what the current renderer supports, report a clear error.

Original files and their sources are kept, and the stickers' rights remain with their creators.

The API Hash, phone number, code and password are only used while signing in and are never written to the config.

The authorized session is stored separately as `telegram.session` in the app data folder, encrypted with the current user's DPAPI on Windows and protected by user-only file permissions elsewhere; do not share this session file. **Log out and clear session** signs out and deletes the local session; downloaded stickers keep working offline.

## Skins

A skin is a folder containing `skin.toml`, or a `.ntpkg` archive, and can inherit from a built-in skin and only write the differences. See [Skin format](skins.md) for the format.

A sound pack is a package containing `sounds.toml`. Choose it in **Settings › Look & Playback › Sound & Typing › Sound pack** to replace the skin's typing, opening and continue sounds; the remaining sounds still come from the skin. See [Sound packs](skins.md#sound-packs).
