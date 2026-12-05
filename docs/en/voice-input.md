[简体中文](../voice-input.md) · [English](voice-input.md) · [日本語](../ja/voice-input.md)

# Voice input

> **Purpose:** Configure microphone input and choose between system and on-device speech recognition.
>
> **On this page:** [Voice modes](#voice-input) · [Recognition methods](#recognition-method-and-language) · [Model management](#recognition-method-and-language) · [Implementation and checks](#implementation-and-verification)


The microphone button in the input window's bottom bar starts and stops voice input; the menu next to it switches the mode, resumes recognition and opens the settings. **Settings › Input › Voice** gathers the recognition method, microphone, language, offline model preset, network route, and style adaptation settings in one place.

The voice mode is independent of the existing **Compose & send** / **Live mirror** modes:

- **Edit manually** (the default on first run): confirmed recognized text goes into the draft and you send it yourself.
- **Send automatically**: once you stop speaking, NanaType waits 3 seconds by default (configurable from 1 to 10 seconds) and, as soon as recognition has finished, submits the current line. Speaking again cancels the countdown.

Typing, IME composition, pasting, deleting, undo/redo, formatting, inserting a phrase or recalling an earlier line all pause recognition and cancel the automatic send for that line.

Listening resumes after a successful manual send; you can also click **Resume recognition** after clearing or keeping the draft.

Merely moving the cursor, selecting text or switching between the rich-text and source views does not pause it.

If there is already a draft when you start, voice results are appended to the end and that line must be sent manually.

Changing recognition settings also pauses recognition, and the current draft has to be confirmed manually first.

Interim results are shown in the input window's status area and only written into the draft once confirmed.

Recognized text is always inserted as plain text: saying `[pause]` out loud will not run any markup.

Once turned on, it keeps listening even when the input window loses focus, is hidden or is minimized. The tray shows the current state and offers a way to stop. The microphone is never turned on automatically after restarting the app; pausing, stopping, device errors and quitting all release the capture device. Stopping keeps the text already confirmed and does not send the current draft.

Automatic sending goes through the normal send path, so it respects the playback queue, online-session permissions and any chat sync you have turned on. If a submission is rejected, the draft is kept and recognition pauses; there is no automatic retry. Set up chat sync according to what you actually need.

## Recognition method and language

**Prefer system** first uses the system recognizer for the selected language and falls back to the chosen local model when that isn't available; you can also choose system or local explicitly.

- **macOS**: uses the Speech framework's `SFSpeechRecognizer`; the first run asks for microphone and speech recognition permission. When the system supports on-device recognition it is processed on the device; otherwise Apple's online service may be used. Permissions can be managed in System Settings.
- **Windows**: uses the recognition engines installed for desktop SAPI; MSIX is not required. The available languages depend on the engines installed on the system. If no engine is available, pick the local model. If the microphone is unavailable, check Windows' microphone permission for desktop apps and the device connection.
- **Local model**: runs entirely on device CPU using `sherpa-onnx` (**SenseVoice INT8**, **Whisper Base INT8**, or **Qwen3-ASR 0.6B INT8**) with Silero VAD segmentation (falling back to WebRTC VAD for offline-imported archives)—no Python, no external process, and zero GPU/VRAM usage. Audio never leaves your device. Automatic language detection is local and never translates.
- **Browser online ASR (Web API)**: opens a loopback page in your default browser to use `SpeechRecognition` / `webkitSpeechRecognition`. Requires no local model download, though it relies on the browser vendor's online servers and may be blocked in restricted networks.

The default recognition language follows the UI language. If a backend error occurs during recognition, NanaType does not silently carry on with another backend, to avoid mixed or duplicated results; the draft is kept and you can continue after changing the recognition method.

## Managed models, gaming load control, and style adaptation

No large models are bundled in the installer. On first use (or from **Settings › Input › Voice**), NanaType automatically downloads and unpacks the chosen preset into `<data_dir>/speech/models/`:

- **SenseVoice Lightweight (Recommended, ~230 MB)**: default on-device engine supporting Chinese, English, Japanese, Korean, and Cantonese with minimal CPU and memory overhead.
- **Whisper Base Multilingual (99 languages, ~140 MB)**: compact 99-language preset (`whisper-base-int8`, ~240–320 MB RAM, 0 MB VRAM) for broad multilingual coverage on a tight footprint.
- **Qwen3-ASR 0.6B Multilingual (~990 MB)**: supports 52 languages and Chinese dialects, strong code-switching, and native context hotword biasing.
- **Network-aware resumable downloads & offline import**: automatically detects update proxies, environment proxies, or Windows system proxies, probes direct/China mirrors in parallel when unproxied, resumes partial transfers over HTTP `Range`, and supports offline `.tar.bz2` archive import via **Import local archive…** (flat or nested layouts, such as `sherpa-onnx-whisper-base.tar.bz2`).
- **Steady CPU-only footprint**: local inference runs on low-priority CPU threads (Windows EcoQoS / macOS Utility QoS) with zero GPU/VRAM usage, avoiding frequent model reloads or quality degradation while displaying the estimated RAM, disk, and thread footprint right in Settings.
- **Style adaptation & bounded vocabulary**: even when voice input and TTS are off, NanaType can continuously learn frequent terms, punctuation habits, and manual edit corrections (with an explicit on/off toggle and configurable vocabulary limit of 20–500 entries).

The app does not keep recordings and never writes recognized text to the diagnostic logs. Third-party licenses ship with the app; see `THIRD_PARTY_NOTICES.md`.

## Implementation and verification

Capture, resampling and voice activity detection are independent of the UI and of the local inference thread.

Input is mono 16 kHz, with 20 ms VAD frames and 200 ms of pre-roll audio; 500 ms of silence ends a recognition segment, and segments are cut at 20 seconds at most.

Re-decoding a growing sentence costs more the longer it gets, so by default (the `eco` load profile) the local model decodes each segment once, when it ends. With `"load_profile": "balanced"` in the settings file, sentences between 3 and 12 seconds long get an interim refresh every 3.5 seconds; final results take precedence over interim refreshes.

After a normal send, the listener and model are reused, and a draft version number invalidates stale timer tasks.

The automatic-send pause is independent of recognition segmentation and is measured from voice activity timestamps.

The start/stop state is derived from the recognition phase alone; pending and finished segments share one ordered table. Audio format conversion and mono downmixing happen in the same pass.

Capture and inference use bounded queues; overload, device errors and recognition timeouts all pause and keep the draft. A session generation counter isolates stale callbacks; segments are merged in audio order and de-duplicated. Input routing raises an edit barrier early, and both timers and result callbacks check it, so nothing is sent automatically while the IME still has uncommitted text.

Automated tests cover the state machine, settings compatibility, model file checks, edit-key classification, escaping of markup in the text, and the real input/settings views. The real-model-file test is run separately:

```sh
NANATYPE_SPEECH_FIXTURES=/absolute/fixture/directory \
  cargo test -p nanatype-speech offline_fixtures -- --ignored --nocapture
```

The directory contains downloaded SenseVoice INT8 files under `speech/models/sense-voice-int8/` plus `jfk.wav`, `zh.wav` and `ja.wav` (16 kHz, mono PCM16). This test checks real local decoding and prints load time, inference time and real-time factor; it does not replace testing with a real microphone, permission prompts, system recognition quality or long live streams.
