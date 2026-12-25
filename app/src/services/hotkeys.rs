//! System-wide shortcuts.
//!
//! Windows: one worker thread owns every `RegisterHotKey` registration and
//! blocks in `GetMessageW`; rebinding wakes it with a thread message, so
//! nothing polls. The summon key raises the input window from that thread,
//! because the foreground right granted by `WM_HOTKEY` belongs to it.
//!
//! macOS: the same worker owns `RegisterEventHotKey` and sleeps in
//! `CFRunLoop`. Carbon delivers the key to the application event target,
//! which the UI run loop already pumps, so the handler only posts the
//! action. Raising the input window happens later on the UI thread:
//! AppKit will not take it from the hotkey thread.

use std::collections::HashMap;
#[cfg(windows)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use nanatype_settings::Hotkey;

use crate::msg::GlobalAction;

#[cfg(target_os = "macos")]
#[path = "hotkeys_macos.rs"]
mod mac;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyState {
    Registered,
    /// Another program owns this chord.
    Conflict,
    /// The key cannot be registered (unknown key name).
    Invalid,
    Unsupported,
}

pub type Bindings = Vec<(GlobalAction, Hotkey)>;

struct Shared {
    bindings: Bindings,
    suspended: bool,
    status: HashMap<GlobalAction, HotkeyState>,
}

pub struct Hotkeys {
    shared: Arc<Mutex<Shared>>,
    input_hwnd: Arc<AtomicIsize>,
    /// The quick input bar, raised by the dedicated QuickInput shortcut.
    quick_hwnd: Arc<AtomicIsize>,
    /// A QuickInput activation received before the quick HWND was ready.
    #[cfg(windows)]
    pending_quick_activation: Arc<AtomicBool>,
    #[cfg(windows)]
    thread_id: Arc<std::sync::atomic::AtomicU32>,
    #[cfg(target_os = "macos")]
    mac: Arc<mac::State>,
}

impl Hotkeys {
    /// `hit` runs on the hotkey thread; `status` after each re-registration.
    pub fn start(
        hit: impl Fn(GlobalAction) + Send + 'static,
        status: impl Fn(HashMap<GlobalAction, HotkeyState>) + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            bindings: Vec::new(),
            suspended: false,
            status: HashMap::new(),
        }));
        let input_hwnd = Arc::new(AtomicIsize::new(0));
        let quick_hwnd = Arc::new(AtomicIsize::new(0));
        #[cfg(windows)]
        {
            let pending_quick_activation = Arc::new(AtomicBool::new(false));
            let thread_id = Arc::new(std::sync::atomic::AtomicU32::new(0));
            let (s, h, t) = (shared.clone(), input_hwnd.clone(), thread_id.clone());
            let q = quick_hwnd.clone();
            let pending = pending_quick_activation.clone();
            std::thread::Builder::new()
                .name("nanatype-hotkeys".into())
                .spawn(move || win::run(s, [h, q], pending, t, hit, status))
                .expect("spawn hotkey thread");
            Self {
                shared,
                input_hwnd,
                quick_hwnd,
                pending_quick_activation,
                thread_id,
            }
        }
        #[cfg(target_os = "macos")]
        {
            let state = mac::State::new(shared.clone(), hit, status);
            let thread_state = Arc::clone(&state);
            std::thread::Builder::new()
                .name("nanatype-hotkeys".into())
                .spawn(move || mac::run(thread_state))
                .expect("spawn hotkey thread");
            Self {
                shared,
                input_hwnd,
                quick_hwnd,
                mac: state,
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = hit;
            let _ = status;
            Self {
                shared,
                input_hwnd,
                quick_hwnd,
            }
        }
    }

    pub fn set_input_window(&self, hwnd: isize) {
        self.input_hwnd.store(hwnd, Ordering::Release);
    }

    pub fn input_window(&self) -> isize {
        self.input_hwnd.load(Ordering::Acquire)
    }

    /// `0` means the quick window is not ready yet.
    pub fn set_quick_window(&self, hwnd: isize) {
        self.quick_hwnd.store(hwnd, Ordering::Release);
        #[cfg(windows)]
        if hwnd != 0 && self.pending_quick_activation.load(Ordering::Acquire) {
            win::poke_activate(self.thread_id.load(Ordering::Acquire));
        }
    }

    /// Request activation on the WM_HOTKEY thread, retaining its foreground rights.
    #[cfg(windows)]
    pub fn request_quick_activation(&self) {
        // Always defer one activation to WM_HOTKEY.  Even an existing HWND may
        // still be hidden or not foregroundable when the UI receives QuickInput.
        self.pending_quick_activation.store(true, Ordering::Release);
        win::poke_activate(self.thread_id.load(Ordering::Acquire));
    }

    #[cfg(windows)]
    pub fn cancel_quick_activation(&self) {
        self.pending_quick_activation
            .store(false, Ordering::Release);
    }

    pub fn quick_window(&self) -> isize {
        self.quick_hwnd.load(Ordering::Acquire)
    }

    /// Replace all registrations. `suspended` unregisters everything (while
    /// the user records a new chord).
    pub fn apply(&self, bindings: Bindings, suspended: bool) {
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.bindings == bindings && s.suspended == suspended {
                return;
            }
            // Linux has no registration thread yet: every binding reports so.
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                s.status = bindings
                    .iter()
                    .map(|(a, _)| (*a, HotkeyState::Unsupported))
                    .collect();
            }
            s.bindings = bindings;
            s.suspended = suspended;
        }
        #[cfg(windows)]
        win::poke(self.thread_id.load(Ordering::Acquire));
        #[cfg(target_os = "macos")]
        mac::poke(&self.mac);
    }
}

/// Bring the input window forward. Used by the hotkey thread (global actions) and as
/// a best effort from the UI thread.
#[cfg(windows)]
pub fn activate(hwnd: isize) -> bool {
    win::activate(hwnd)
}

/// Bring this process forward and order the input window front.
/// `ns_view` is the content view. Must run on the main thread.
#[cfg(target_os = "macos")]
pub fn activate(ns_window: isize) -> bool {
    mac::activate(ns_window)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn activate(_hwnd: isize) -> bool {
    false
}

#[cfg(windows)]
mod win {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_MENU, keybd_event,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow, GetMessageW,
        GetWindowThreadProcessId, IsIconic, IsWindow, MSG, PM_NOREMOVE, PeekMessageW,
        PostThreadMessageW, SW_RESTORE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SetForegroundWindow, SetWindowPos, ShowWindow, WM_APP, WM_HOTKEY,
    };

    use super::{HotkeyState, Shared};
    use crate::msg::GlobalAction;
    use nanatype_settings::Hotkey;

    const WM_REBIND: u32 = WM_APP + 1;
    const WM_ACTIVATE_QUICK: u32 = WM_APP + 2;

    pub fn poke(thread: u32) {
        post_thread_message(thread, WM_REBIND);
    }

    pub fn poke_activate(thread: u32) {
        post_thread_message(thread, WM_ACTIVATE_QUICK);
    }

    fn post_thread_message(thread: u32, message: u32) {
        if thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn virtual_key(code: &str) -> Option<u32> {
        if let Some(letter) = code.strip_prefix("Key").filter(|v| v.len() == 1) {
            let b = letter.as_bytes()[0];
            return b.is_ascii_uppercase().then_some(u32::from(b));
        }
        if let Some(digit) = code.strip_prefix("Digit").filter(|v| v.len() == 1) {
            let b = digit.as_bytes()[0];
            return b.is_ascii_digit().then_some(u32::from(b));
        }
        if let Some(n) = code
            .strip_prefix('F')
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (1..=24).contains(v))
        {
            return Some(0x70 + n - 1);
        }
        if let Some(n) = code
            .strip_prefix("Numpad")
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v <= 9)
        {
            return Some(0x60 + n);
        }
        Some(match code {
            "Space" => 0x20,
            "Tab" => 0x09,
            "Escape" => 0x1B,
            "Enter" | "NumpadEnter" => 0x0D,
            "Backspace" => 0x08,
            "CapsLock" => 0x14,
            "Insert" => 0x2D,
            "Delete" => 0x2E,
            "Help" => 0x2F,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "ArrowLeft" => 0x25,
            "ArrowUp" => 0x26,
            "ArrowRight" => 0x27,
            "ArrowDown" => 0x28,
            "PrintScreen" => 0x2C,
            "Pause" => 0x13,
            "ContextMenu" => 0x5D,
            "NumpadMultiply" => 0x6A,
            "NumpadAdd" => 0x6B,
            "NumpadComma" => 0x6C,
            "NumpadSubtract" => 0x6D,
            "NumpadDecimal" => 0x6E,
            "NumpadDivide" => 0x6F,
            "NumLock" => 0x90,
            "ScrollLock" => 0x91,
            "BrowserBack" => 0xA6,
            "BrowserForward" => 0xA7,
            "BrowserRefresh" => 0xA8,
            "BrowserStop" => 0xA9,
            "BrowserSearch" => 0xAA,
            "BrowserFavorites" => 0xAB,
            "BrowserHome" => 0xAC,
            "AudioVolumeMute" => 0xAD,
            "AudioVolumeDown" => 0xAE,
            "AudioVolumeUp" => 0xAF,
            "MediaTrackNext" => 0xB0,
            "MediaTrackPrevious" => 0xB1,
            "MediaStop" => 0xB2,
            "MediaPlayPause" => 0xB3,
            "LaunchMail" => 0xB4,
            "MediaSelect" => 0xB5,
            "LaunchApp1" => 0xB6,
            "LaunchApp2" => 0xB7,
            "Minus" => 0xBD,
            "Equal" => 0xBB,
            "Comma" => 0xBC,
            "Period" => 0xBE,
            "Slash" => 0xBF,
            "Semicolon" => 0xBA,
            "Quote" => 0xDE,
            "BracketLeft" => 0xDB,
            "BracketRight" => 0xDD,
            "Backslash" => 0xDC,
            "Backquote" => 0xC0,
            "IntlBackslash" => 0xE2,
            _ => return None,
        })
    }

    fn modifiers(h: &Hotkey) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        if h.ctrl {
            m |= MOD_CONTROL;
        }
        if h.shift {
            m |= MOD_SHIFT;
        }
        if h.alt {
            m |= MOD_ALT;
        }
        if h.meta {
            m |= MOD_WIN;
        }
        m
    }

    /// Stable, non-user-facing action codes for diagnostics.
    fn action_code(action: GlobalAction) -> u64 {
        match action {
            GlobalAction::Summon => 0,
            GlobalAction::QuickInput => 15,
            GlobalAction::ShowChat => 1,
            GlobalAction::ReplyLatest => 2,
            GlobalAction::QuickPhrases => 3,
            GlobalAction::ToggleMode => 8,
            GlobalAction::ToggleOverlays => 9,
            GlobalAction::ToggleHistory => 10,
            GlobalAction::ToggleLock => 11,
            GlobalAction::ToggleLyrics => 16,
            GlobalAction::NextCharacter => 12,
            GlobalAction::PrevCharacter => 13,
            GlobalAction::ToggleVote => 17,
            GlobalAction::NextSong => 18,
            GlobalAction::ToggleCountdown => 19,
            GlobalAction::CounterUp => 20,
            GlobalAction::CounterDown => 21,
            GlobalAction::Phrase(index) => 1000 + index as u64,
            GlobalAction::Character(index) => 2000 + index as u64,
        }
    }

    fn target_window(
        action: GlobalAction,
        input: &AtomicIsize,
        quick: &AtomicIsize,
    ) -> (isize, u64) {
        if action == GlobalAction::QuickInput {
            return (quick.load(Ordering::Acquire), 2); // quick window, or pending
        }
        let hwnd = input.load(Ordering::Acquire);
        (hwnd, u64::from(hwnd != 0)) // input window, or no target
    }

    fn activate_with_retry(
        action: GlobalAction,
        mut hwnd: isize,
        mut target: u64,
        input: &AtomicIsize,
        quick: &AtomicIsize,
    ) -> (bool, u64, u64) {
        for attempts in 1..=3 {
            if activate(hwnd) {
                return (true, target, attempts);
            }
            if attempts < 3 {
                std::thread::sleep(std::time::Duration::from_millis(15));
                (hwnd, target) = target_window(action, input, quick);
            }
        }
        (false, target, 3)
    }

    pub fn run(
        shared: Arc<Mutex<Shared>>,
        [input, quick]: [Arc<AtomicIsize>; 2],
        pending_quick_activation: Arc<AtomicBool>,
        thread_id: Arc<AtomicU32>,
        hit: impl Fn(GlobalAction),
        status: impl Fn(HashMap<GlobalAction, HotkeyState>),
    ) {
        // A thread receives WM_HOTKEY only once it owns a message queue.
        let mut warm = MSG::default();
        unsafe {
            let _ = PeekMessageW(&mut warm, None, 0, 0, PM_NOREMOVE);
        }
        thread_id.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
        let mut registered: Vec<(i32, GlobalAction)> = Vec::new();
        let rebind = |registered: &mut Vec<(i32, GlobalAction)>| {
            for (id, _) in registered.drain(..) {
                unsafe {
                    let _ = UnregisterHotKey(None, id);
                }
            }
            let (bindings, suspended) = {
                let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                (s.bindings.clone(), s.suspended)
            };
            let mut report = HashMap::new();
            if !suspended {
                for (i, (action, key)) in bindings.iter().enumerate() {
                    let id = i as i32 + 1;
                    let state = match virtual_key(&key.key) {
                        None => HotkeyState::Invalid,
                        Some(vk) => {
                            let result = unsafe { RegisterHotKey(None, id, modifiers(key), vk) };
                            if result.is_ok() {
                                registered.push((id, *action));
                                HotkeyState::Registered
                            } else {
                                let error = unsafe { GetLastError().0 as u64 };
                                nanatype_diag::event!(
                                    crate::diag::HOTKEY_REGISTER_FAILED,
                                    action = action_code(*action),
                                    key = vk as u64,
                                    error = error,
                                );
                                HotkeyState::Conflict
                            }
                        }
                    };
                    report.insert(*action, state);
                }
            }
            shared.lock().unwrap_or_else(|e| e.into_inner()).status = report.clone();
            status(report);
        };
        rebind(&mut registered);
        let mut msg = MSG::default();
        loop {
            let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if got.0 <= 0 {
                break;
            }
            match msg.message {
                WM_HOTKEY => {
                    let id = msg.wParam.0 as i32;
                    if let Some((_, action)) = registered.iter().find(|(i, _)| *i == id) {
                        nanatype_diag::event!(
                            crate::diag::HOTKEY_TRIGGERED,
                            action = action_code(*action),
                        );
                        if action.raises_input() {
                            let (hwnd, target) = target_window(*action, &input, &quick);
                            let waiting_for_quick =
                                *action == GlobalAction::QuickInput && hwnd == 0;
                            if waiting_for_quick {
                                pending_quick_activation.store(true, Ordering::Release);
                            } else {
                                let (activated, target, attempts) =
                                    activate_with_retry(*action, hwnd, target, &input, &quick);
                                if !activated {
                                    nanatype_diag::event!(
                                        crate::diag::HOTKEY_ACTIVATE_FAILED,
                                        action = action_code(*action),
                                        target = target,
                                        attempts = attempts,
                                    );
                                }
                            }
                        }
                        hit(*action);
                    }
                }
                WM_REBIND => rebind(&mut registered),
                WM_ACTIVATE_QUICK => {
                    let hwnd = quick.load(Ordering::Acquire);
                    if hwnd != 0 && pending_quick_activation.swap(false, Ordering::AcqRel) {
                        let (activated, target, attempts) =
                            activate_with_retry(GlobalAction::QuickInput, hwnd, 2, &input, &quick);
                        if !activated {
                            nanatype_diag::event!(
                                crate::diag::HOTKEY_ACTIVATE_FAILED,
                                action = action_code(GlobalAction::QuickInput),
                                target = target,
                                attempts = attempts,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        for (id, _) in registered {
            unsafe {
                let _ = UnregisterHotKey(None, id);
            }
        }
    }

    pub fn activate(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return false;
            }
            // Use the foreground right from WM_HOTKEY before anything else
            // (an injected menu key can lock the foreground again).
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = ShowWindow(
                hwnd,
                if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            let _ = BringWindowToTop(hwnd);
            if SetForegroundWindow(hwnd).as_bool() {
                return true;
            }
            keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            let foreground = GetForegroundWindow();
            let fg_thread = GetWindowThreadProcessId(foreground, None);
            let ours = GetCurrentThreadId();
            let attached = fg_thread != 0
                && fg_thread != ours
                && AttachThreadInput(ours, fg_thread, true).as_bool();
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let raised = SetForegroundWindow(hwnd).as_bool();
            if attached {
                let _ = AttachThreadInput(ours, fg_thread, false);
            }
            raised
        }
    }

    #[cfg(test)]
    mod tests {
        use super::target_window;
        use crate::msg::GlobalAction;
        use std::sync::atomic::AtomicIsize;

        #[test]
        fn quick_input_does_not_fall_back_to_input_while_quick_is_unready() {
            let input = AtomicIsize::new(11);
            let quick = AtomicIsize::new(0);

            assert_eq!(
                target_window(GlobalAction::QuickInput, &input, &quick),
                (0, 2)
            );
        }

        #[test]
        fn quick_input_uses_quick_handle_when_ready() {
            let input = AtomicIsize::new(11);
            let quick = AtomicIsize::new(22);

            assert_eq!(
                target_window(GlobalAction::QuickInput, &input, &quick),
                (22, 2)
            );
        }

        #[test]
        fn input_actions_use_input_handle() {
            let input = AtomicIsize::new(11);
            let quick = AtomicIsize::new(22);

            assert_eq!(target_window(GlobalAction::Summon, &input, &quick), (11, 1));
        }

        #[test]
        fn virtual_key_maps_function_navigation_media_and_numpad_keys() {
            use super::virtual_key;
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                VK_ADD, VK_APPS, VK_BROWSER_BACK, VK_BROWSER_FAVORITES, VK_BROWSER_FORWARD,
                VK_BROWSER_HOME, VK_BROWSER_REFRESH, VK_BROWSER_SEARCH, VK_BROWSER_STOP,
                VK_CAPITAL, VK_DECIMAL, VK_DIVIDE, VK_END, VK_F1, VK_F13, VK_F24, VK_HELP, VK_HOME,
                VK_INSERT, VK_LAUNCH_APP1, VK_LAUNCH_APP2, VK_LAUNCH_MAIL, VK_LAUNCH_MEDIA_SELECT,
                VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP,
                VK_MULTIPLY, VK_NEXT, VK_NUMLOCK, VK_OEM_102, VK_PAUSE, VK_PRIOR, VK_RETURN,
                VK_SCROLL, VK_SEPARATOR, VK_SNAPSHOT, VK_SUBTRACT, VK_VOLUME_DOWN, VK_VOLUME_MUTE,
                VK_VOLUME_UP,
            };

            let cases = [
                ("F1", VK_F1.0),
                ("F13", VK_F13.0),
                ("F24", VK_F24.0),
                ("PrintScreen", VK_SNAPSHOT.0),
                ("ScrollLock", VK_SCROLL.0),
                ("Pause", VK_PAUSE.0),
                ("Insert", VK_INSERT.0),
                ("Home", VK_HOME.0),
                ("End", VK_END.0),
                ("PageUp", VK_PRIOR.0),
                ("PageDown", VK_NEXT.0),
                ("NumLock", VK_NUMLOCK.0),
                ("CapsLock", VK_CAPITAL.0),
                ("ContextMenu", VK_APPS.0),
                ("Help", VK_HELP.0),
                ("NumpadEnter", VK_RETURN.0),
                ("NumpadAdd", VK_ADD.0),
                ("NumpadSubtract", VK_SUBTRACT.0),
                ("NumpadMultiply", VK_MULTIPLY.0),
                ("NumpadDivide", VK_DIVIDE.0),
                ("NumpadDecimal", VK_DECIMAL.0),
                ("NumpadComma", VK_SEPARATOR.0),
                ("IntlBackslash", VK_OEM_102.0),
                ("BrowserBack", VK_BROWSER_BACK.0),
                ("BrowserForward", VK_BROWSER_FORWARD.0),
                ("BrowserRefresh", VK_BROWSER_REFRESH.0),
                ("BrowserStop", VK_BROWSER_STOP.0),
                ("BrowserSearch", VK_BROWSER_SEARCH.0),
                ("BrowserFavorites", VK_BROWSER_FAVORITES.0),
                ("BrowserHome", VK_BROWSER_HOME.0),
                ("AudioVolumeMute", VK_VOLUME_MUTE.0),
                ("AudioVolumeDown", VK_VOLUME_DOWN.0),
                ("AudioVolumeUp", VK_VOLUME_UP.0),
                ("MediaTrackNext", VK_MEDIA_NEXT_TRACK.0),
                ("MediaTrackPrevious", VK_MEDIA_PREV_TRACK.0),
                ("MediaStop", VK_MEDIA_STOP.0),
                ("MediaPlayPause", VK_MEDIA_PLAY_PAUSE.0),
                ("LaunchMail", VK_LAUNCH_MAIL.0),
                ("MediaSelect", VK_LAUNCH_MEDIA_SELECT.0),
                ("LaunchApp1", VK_LAUNCH_APP1.0),
                ("LaunchApp2", VK_LAUNCH_APP2.0),
            ];
            for (code, vk) in cases {
                assert_eq!(virtual_key(code), Some(u32::from(vk)), "{code}");
            }
            assert_eq!(virtual_key("Unidentified"), None);
        }
    }
}
