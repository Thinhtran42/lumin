use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_C, VK_CONTROL, VK_F24, VK_LCONTROL, VK_LMENU, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RWIN, VK_SHIFT, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CallNextHookEx, DispatchMessageW, GetAncestor,
    GetClassNameW, GetForegroundWindow, GetMessageW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, SetForegroundWindow, SetWindowsHookExW, ShowWindow, TranslateMessage,
    WindowFromPoint, ASFW_ANY, GA_ROOT, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SW_RESTORE,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

// Trigger modes: 0 = off, 1 = alt_drag, 2 = ctrl_drag, 3 = double_ctrl_c
static WIN_KEY_ENABLED: AtomicBool = AtomicBool::new(false);
static SELECTION_MODE: AtomicU8 = AtomicU8::new(1);
static WIN_DOWN_SOLO: AtomicBool = AtomicBool::new(false);

static MOUSE_DOWN_X: AtomicI32 = AtomicI32::new(0);
static MOUSE_DOWN_Y: AtomicI32 = AtomicI32::new(0);
static LAST_UP_MS: AtomicU64 = AtomicU64::new(0);
static LAST_CTRL_C_MS: AtomicU64 = AtomicU64::new(0);
static LAST_TRIGGER_MS: AtomicU64 = AtomicU64::new(0);
static LAST_EXTERNAL_HWND: AtomicIsize = AtomicIsize::new(0);
static OWN_HWNDS: [AtomicIsize; 6] = [
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
];

pub fn register_own_hwnd(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    for slot in &OWN_HWNDS {
        let cur = slot.load(Ordering::Relaxed);
        if cur == hwnd {
            return;
        }
        if cur == 0
            && slot
                .compare_exchange(0, hwnd, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
        {
            return;
        }
    }
}

pub fn is_registered_own_hwnd(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    OWN_HWNDS.iter().any(|s| s.load(Ordering::Relaxed) == hwnd)
}

unsafe fn is_ignorable_system_window(hwnd: *mut core::ffi::c_void) -> bool {
    if hwnd.is_null() {
        return true;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == std::process::id() {
        return true;
    }
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if len <= 0 {
        return false;
    }
    let cls = String::from_utf16_lossy(&buf[..len as usize]);
    matches!(
        cls.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

pub fn record_external_hwnd(hwnd: isize) {
    if hwnd == 0 || is_registered_own_hwnd(hwnd) {
        return;
    }
    if unsafe { is_ignorable_system_window(hwnd as *mut core::ffi::c_void) } {
        return;
    }
    LAST_EXTERNAL_HWND.store(hwnd, Ordering::SeqCst);
}

pub fn get_window_title(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let len = unsafe { GetWindowTextW(hwnd as *mut core::ffi::c_void, buf.as_mut_ptr(), buf.len() as i32) };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

pub fn get_last_external_hwnd() -> isize {
    LAST_EXTERNAL_HWND.load(Ordering::SeqCst)
}

static WIN_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static SELECTION_CALLBACK: OnceLock<Box<dyn Fn(i32, i32, bool) + Send + Sync>> = OnceLock::new();

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn set_enabled(enabled: bool) {
    WIN_KEY_ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled {
        WIN_DOWN_SOLO.store(false, Ordering::SeqCst);
    }
}

pub fn set_selection_mode(mode: &str) {
    let val = match mode {
        "alt_drag" => 1,
        "ctrl_drag" => 2,
        "double_ctrl_c" => 3,
        _ => 0,
    };
    SELECTION_MODE.store(val, Ordering::SeqCst);
}

pub fn get_foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

pub fn start_hooks<FWin, FSel>(
    need_keyboard_hook: bool,
    on_win_key: FWin,
    on_selection: FSel,
) where
    FWin: Fn() + Send + Sync + 'static,
    FSel: Fn(i32, i32, bool) + Send + Sync + 'static,
{
    let _ = WIN_CALLBACK.set(Box::new(on_win_key));
    let _ = SELECTION_CALLBACK.set(Box::new(on_selection));

    std::thread::spawn(move || unsafe {
        let khook = if need_keyboard_hook {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), null_mut(), 0)
        } else {
            null_mut()
        };
        let mhook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), null_mut(), 0);
        if khook.is_null() && mhook.is_null() {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

unsafe fn is_key_down(vk: u16) -> bool {
    (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let ms = &*(lparam as *const MSLLHOOKSTRUCT);
        let x = ms.pt.x;
        let y = ms.pt.y;

        // Always track the last clicked external top-level window across ALL monitors
        if wparam == WM_LBUTTONDOWN as WPARAM {
            let hit = WindowFromPoint(POINT { x, y });
            if !hit.is_null() {
                let root = GetAncestor(hit, GA_ROOT);
                let root_ptr = if !root.is_null() { root } else { hit };
                let root_id = root_ptr as isize;
                if root_id != 0
                    && !is_registered_own_hwnd(root_id)
                    && !is_ignorable_system_window(root_ptr)
                {
                    LAST_EXTERNAL_HWND.store(root_id, Ordering::SeqCst);
                }
            }
        }

        let mode = SELECTION_MODE.load(Ordering::Relaxed);
        if mode == 1 || mode == 2 {
            if wparam == WM_LBUTTONDOWN as WPARAM {
                MOUSE_DOWN_X.store(x, Ordering::Relaxed);
                MOUSE_DOWN_Y.store(y, Ordering::Relaxed);
            } else if wparam == WM_LBUTTONUP as WPARAM {
                let modifier_ok = if mode == 1 {
                    is_key_down(VK_MENU) || is_key_down(VK_LMENU) || is_key_down(VK_RMENU)
                } else {
                    is_key_down(VK_CONTROL) || is_key_down(VK_LCONTROL) || is_key_down(VK_RCONTROL)
                };

                let now = now_ms();
                let prev_up = LAST_UP_MS.swap(now, Ordering::Relaxed);
                let dx = (x - MOUSE_DOWN_X.load(Ordering::Relaxed)).abs();
                let dy = (y - MOUSE_DOWN_Y.load(Ordering::Relaxed)).abs();
                let is_drag = dx + dy >= 10;
                let is_dbl_click = now.saturating_sub(prev_up) < 420 && dx + dy < 8;

                if modifier_ok && (is_drag || is_dbl_click) {
                    let prev_trig = LAST_TRIGGER_MS.load(Ordering::Relaxed);
                    if now.saturating_sub(prev_trig) > 450 {
                        LAST_TRIGGER_MS.store(now, Ordering::Relaxed);
                        if let Some(cb) = SELECTION_CALLBACK.get() {
                            cb(x, y, false);
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as u16;
        let is_down = wparam == WM_KEYDOWN as WPARAM || wparam == WM_SYSKEYDOWN as WPARAM;
        let is_up = wparam == WM_KEYUP as WPARAM || wparam == WM_SYSKEYUP as WPARAM;
        let injected = (kb.flags & 0x10) != 0; // LLKHF_INJECTED

        if !injected {
            // Double Ctrl+C detection (works whenever selection translate is not off)
            let sel_mode = SELECTION_MODE.load(Ordering::Relaxed);
            if sel_mode != 0 && is_down && vk == VK_C {
                let ctrl_down =
                    is_key_down(VK_CONTROL) || is_key_down(VK_LCONTROL) || is_key_down(VK_RCONTROL);
                if ctrl_down {
                    let now = now_ms();
                    let prev = LAST_CTRL_C_MS.swap(now, Ordering::Relaxed);
                    if now.saturating_sub(prev) <= 420 {
                        let prev_trig = LAST_TRIGGER_MS.load(Ordering::Relaxed);
                        if now.saturating_sub(prev_trig) > 500 {
                            LAST_TRIGGER_MS.store(now, Ordering::Relaxed);
                            let mut pt: windows_sys::Win32::Foundation::POINT = std::mem::zeroed();
                            windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                            if let Some(cb) = SELECTION_CALLBACK.get() {
                                cb(pt.x, pt.y, true);
                            }
                        }
                    }
                }
            }

            // Optional solo Win key toggle
            if WIN_KEY_ENABLED.load(Ordering::Relaxed) {
                if vk == VK_LWIN || vk == VK_RWIN {
                    if is_down {
                        WIN_DOWN_SOLO.store(true, Ordering::SeqCst);
                    } else if is_up {
                        if WIN_DOWN_SOLO.swap(false, Ordering::SeqCst) {
                            send_dummy_key();
                            if let Some(cb) = WIN_CALLBACK.get() {
                                cb();
                            }
                        }
                    }
                } else if is_down
                    && vk != VK_SHIFT
                    && vk != VK_CONTROL
                    && vk != VK_MENU
                    && vk != VK_F24
                {
                    WIN_DOWN_SOLO.store(false, Ordering::SeqCst);
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

/// Captures currently highlighted text in the active app via Ctrl+C (or reads clipboard directly if already_copied).
pub fn capture_selected_text(already_copied: bool) -> Option<String> {
    if already_copied {
        std::thread::sleep(Duration::from_millis(60));
        let mut cb = arboard::Clipboard::new().ok()?;
        let txt = cb.get_text().ok()?;
        let trimmed = txt.trim().to_string();
        return if trimmed.is_empty() || trimmed.len() > 2500 {
            None
        } else {
            Some(trimmed)
        };
    }

    let mut cb = arboard::Clipboard::new().ok()?;
    let prev = cb.get_text().ok();
    let sentinel = format!("__LUMINA_SEL_{}__", now_ms());
    let _ = cb.set_text(sentinel.clone());

    // Wait briefly for user to release Alt/mouse, then release Alt/Ctrl and send Ctrl+C
    std::thread::sleep(Duration::from_millis(55));
    unsafe {
        send_ctrl_combo(VK_C);
    }

    let mut captured: Option<String> = None;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(22));
        if let Ok(t) = cb.get_text() {
            if t != sentinel {
                let trimmed = t.trim().to_string();
                if !trimmed.is_empty() && trimmed.len() <= 2500 {
                    captured = Some(trimmed);
                }
                break;
            }
        }
    }

    // Restore user's previous clipboard cleanly
    if let Some(old) = prev {
        let _ = cb.set_text(old);
    }
    captured
}

/// Transfers foreground focus to `target_hwnd`. Should be called from the UI thread while
/// our process owns foreground so Windows grants immediate foreground handoff.
pub fn focus_target_hwnd(target_hwnd: isize) -> bool {
    if target_hwnd == 0 {
        return false;
    }
    let hwnd_ptr = target_hwnd as *mut core::ffi::c_void;
    unsafe {
        if IsWindow(hwnd_ptr) == 0 {
            return false;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd_ptr) != 0 {
            let _ = ShowWindow(hwnd_ptr, SW_RESTORE);
        }
        let fg_hwnd = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg_hwnd.is_null() {
            GetWindowThreadProcessId(fg_hwnd, null_mut())
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(hwnd_ptr, null_mut());

        let attached_fg =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        let attached_target = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && AttachThreadInput(cur_tid, target_tid, 1) != 0;

        let _ = BringWindowToTop(hwnd_ptr);
        let ok = SetForegroundWindow(hwnd_ptr) != 0;

        if attached_target {
            let _ = AttachThreadInput(cur_tid, target_tid, 0);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
        }
        ok
    }
}

/// Copies `text` to clipboard with retries (handles transient Windows clipboard locks).
pub fn set_clipboard_reliable(text: &str) -> Result<(), String> {
    let mut last_err = String::new();
    for _ in 0..6 {
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text.to_string())) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    Err(last_err)
}

/// Waits for `target_hwnd` to become foreground and sends a crisp Ctrl+V.
pub fn paste_after_focus(target_hwnd: isize) -> bool {
    // 1. Wait briefly for user's finger to release Enter so Ctrl+V doesn't become Ctrl+Enter
    for _ in 0..8 {
        if unsafe { !is_key_down(VK_RETURN) } {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    if target_hwnd == 0 {
        return false;
    }

    // 2. Confirm target window is foreground (retry once if needed)
    let mut focused = unsafe { GetForegroundWindow() as isize } == target_hwnd;
    if !focused {
        let _ = focus_target_hwnd(target_hwnd);
        for _ in 0..12 {
            if unsafe { GetForegroundWindow() as isize } == target_hwnd {
                focused = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    if !focused {
        return false;
    }

    // 3. Brief settle for Chromium/Electron caret, then send clean Ctrl+V
    std::thread::sleep(Duration::from_millis(30));
    unsafe {
        send_ctrl_paste_staggered();
    }
    true
}

unsafe fn send_ctrl_paste_staggered() {
    let release_mods = [
        key_input(VK_LMENU, true),
        key_input(VK_RMENU, true),
        key_input(VK_MENU, true),
        key_input(VK_SHIFT, true),
    ];
    SendInput(
        release_mods.len() as u32,
        release_mods.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
    let ctrl_down = [key_input(VK_LCONTROL, false)];
    SendInput(1, ctrl_down.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    std::thread::sleep(Duration::from_millis(12));
    let v_down = [key_input(VK_V, false)];
    SendInput(1, v_down.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    std::thread::sleep(Duration::from_millis(12));
    let v_up = [key_input(VK_V, true)];
    SendInput(1, v_up.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    std::thread::sleep(Duration::from_millis(12));
    let ctrl_up = [key_input(VK_LCONTROL, true)];
    SendInput(1, ctrl_up.as_ptr(), std::mem::size_of::<INPUT>() as i32);
}

unsafe fn key_input(vk: u16, up: bool) -> INPUT {
    let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

unsafe fn send_ctrl_combo(vk: u16) {
    // Release Alt if still held so Alt+Ctrl+C doesn't misfire
    let inputs = [
        key_input(VK_LMENU, true),
        key_input(VK_RMENU, true),
        key_input(VK_MENU, true),
        key_input(VK_CONTROL, false),
        key_input(vk, false),
        key_input(vk, true),
        key_input(VK_CONTROL, true),
    ];
    SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
}

unsafe fn send_dummy_key() {
    let inputs = [key_input(VK_F24, false), key_input(VK_F24, true)];
    SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
}
