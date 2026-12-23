#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calc;
mod config;
mod glossary;
mod icons;
mod indexer;
mod models;
mod preview;
mod sys_cmd;
mod translate;
mod win_hook;

use config::AppConfig;
use icons::IconCache;
use indexer::SearchEngine;
use models::{IndexStats, PreviewData, SearchItem};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    Emitter, LogicalSize, Manager, PhysicalPosition, Position, Size, State, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use translate::{
    DeepAiResult, FastTranslateResult, ReverseTranslateResult, TranslatorState, WritingToolResult,
};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

struct AppState {
    engine: Arc<SearchEngine>,
    icons: Arc<IconCache>,
    config: Arc<RwLock<AppConfig>>,
    translator: Arc<TranslatorState>,
    last_shown_ms: Arc<AtomicU64>,
    last_translator_shown_ms: Arc<AtomicU64>,
    last_reverse_shown_ms: Arc<AtomicU64>,
    translator_pinned: Arc<AtomicBool>,
    reverse_pinned: Arc<AtomicBool>,
    reverse_target_hwnd: Arc<AtomicIsize>,
    last_selection_lang: Arc<RwLock<String>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn toggle_spotlight(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let visible = win.is_visible().unwrap_or(false);
        if visible {
            let _ = win.hide();
        } else {
            show_spotlight(app);
        }
    }
}

fn position_spotlight(win: &tauri::WebviewWindow, saved_pos: Option<(i32, i32)>) {
    if let Some((sx, sy)) = saved_pos {
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(sx, sy)));
        return;
    }
    if let Ok(Some(monitor)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
        let mon_pos = monitor.position();
        let mon_size = monitor.size();
        let scale = monitor.scale_factor();
        let win_w = (680.0 * scale).round() as i32;
        let x = mon_pos.x + (mon_size.width as i32 - win_w) / 2;
        // Classic macOS Spotlight vertical anchor: ~20% from the top of the screen
        let y = mon_pos.y + ((mon_size.height as f64) * 0.20).round() as i32;
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
    } else {
        let _ = win.center();
    }
}

fn show_spotlight(app: &tauri::AppHandle) {
    let mut saved_pos = None;
    if let Some(state) = app.try_state::<AppState>() {
        state.last_shown_ms.store(now_ms(), Ordering::SeqCst);
        if let Ok(c) = state.config.read() {
            saved_pos = c.spotlight_pos;
        }
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        position_spotlight(&win, saved_pos);
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit("lumina:focus", ());
    }
}

fn is_own_lumina_hwnd(app: &tauri::AppHandle, hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    for label in ["main", "translator", "reverse", "settings"] {
        if let Some(w) = app.get_webview_window(label) {
            if w.hwnd().map(|h| h.0 as isize).unwrap_or(0) == hwnd {
                return true;
            }
        }
    }
    false
}

fn show_translator_selection(app: &tauri::AppHandle, text: String, cursor_x: i32, cursor_y: i32) {
    let fg_hwnd = win_hook::get_foreground_hwnd();
    if let Some(state) = app.try_state::<AppState>() {
        if fg_hwnd != 0 && !is_own_lumina_hwnd(app, fg_hwnd) {
            state.reverse_target_hwnd.store(fg_hwnd, Ordering::SeqCst);
        }
        if let Ok(mut lang) = state.last_selection_lang.write() {
            *lang = if translate::looks_russian(&text) {
                "ru".to_string()
            } else {
                "en".to_string()
            };
        }
        state
            .last_translator_shown_ms
            .store(now_ms(), Ordering::SeqCst);
    }
    if let Some(win) = app.get_webview_window("translator") {
        let _ = win.set_size(Size::Logical(LogicalSize::new(440.0, 310.0)));
        // Position neatly near cursor while keeping completely inside primary monitor bounds
        if let Ok(Some(mon)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
            let mp = mon.position();
            let ms = mon.size();
            let scale = mon.scale_factor();
            let w_px = (440.0 * scale).round() as i32;
            let h_px = (320.0 * scale).round() as i32;
            let pad = (14.0 * scale).round() as i32;

            let mut x = cursor_x + pad;
            let mut y = cursor_y + pad;
            if x + w_px > mp.x + ms.width as i32 - pad {
                x = (cursor_x - w_px - pad).max(mp.x + pad);
            }
            if y + h_px > mp.y + ms.height as i32 - (48.0 * scale).round() as i32 {
                y = (cursor_y - h_px - pad).max(mp.y + pad);
            }
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
        }
        let _ = win.unminimize();
        let was_visible = win.is_visible().unwrap_or(false);
        let is_pinned = if let Some(state) = app.try_state::<AppState>() {
            if !was_visible {
                state.translator_pinned.store(true, Ordering::SeqCst);
            }
            state.translator_pinned.load(Ordering::SeqCst)
        } else {
            true
        };
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit_to(
            "translator",
            "translator:open",
            serde_json::json!({ "mode": "selection", "text": text, "pinned": is_pinned }),
        );
    }
}

fn show_translator_writing(app: &tauri::AppHandle, text: String, saved_hwnd: isize) {
    if let Some(state) = app.try_state::<AppState>() {
        if saved_hwnd != 0 {
            state.reverse_target_hwnd.store(saved_hwnd, Ordering::SeqCst);
        }
        state
            .last_translator_shown_ms
            .store(now_ms(), Ordering::SeqCst);
    }
    if let Some(win) = app.get_webview_window("translator") {
        let _ = win.set_size(Size::Logical(LogicalSize::new(560.0, 345.0)));
        if let Ok(Some(mon)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
            let mp = mon.position();
            let ms = mon.size();
            let scale = mon.scale_factor();
            let w_px = (560.0 * scale).round() as i32;
            let x = mp.x + (ms.width as i32 - w_px) / 2;
            let y = mp.y + ((ms.height as f64) * 0.20).round() as i32;
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
        } else {
            let _ = win.center();
        }
        let _ = win.unminimize();
        let was_visible = win.is_visible().unwrap_or(false);
        let is_pinned = if let Some(state) = app.try_state::<AppState>() {
            if !was_visible {
                state.translator_pinned.store(true, Ordering::SeqCst);
            }
            state.translator_pinned.load(Ordering::SeqCst)
        } else {
            true
        };
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                    hwnd.0 as *mut core::ffi::c_void,
                );
            }
        }
        let _ = win.set_focus();
        let _ = app.emit_to(
            "translator",
            "translator:open",
            serde_json::json!({ "mode": "writing", "text": text, "pinned": is_pinned }),
        );
    }
}

fn show_settings_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.unminimize();
        let _ = win.center();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit("settings:refresh", ());
        return;
    }
    // IMPORTANT (Tauri v2 / Windows WebView2): Never call WebviewWindowBuilder::build()
    // synchronously on the main UI thread or inside a sync #[tauri::command] — it deadlocks WebView2!
    let app_handle = app.clone();
    std::thread::spawn(move || {
        if let Ok(win) = WebviewWindowBuilder::new(
            &app_handle,
            "settings",
            WebviewUrl::App("settings.html".into()),
        )
        .title("Lumin Settings")
        .inner_size(580.0, 710.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .center()
        .shadow(true)
        .build()
        {
            let theme = app_handle
                .try_state::<AppState>()
                .and_then(|s| s.config.read().ok().map(|c| c.theme.clone()))
                .unwrap_or_else(|| "dark".into());
            apply_theme_vibrancy(&win, &theme);
            let _ = win.show();
            let _ = win.set_focus();
        }
    });
}

fn show_translator_reverse(app: &tauri::AppHandle) {
    let fg_hwnd = win_hook::get_foreground_hwnd();
    let mut default_target = "en".to_string();
    let mut saved_pos = None;
    if let Some(state) = app.try_state::<AppState>() {
        // Keep the underlying external app's HWND even if user was reading our translator popup!
        if fg_hwnd != 0 && !is_own_lumina_hwnd(app, fg_hwnd) {
            state.reverse_target_hwnd.store(fg_hwnd, Ordering::SeqCst);
            win_hook::record_external_hwnd(fg_hwnd);
        }
        if let Ok(lang) = state.last_selection_lang.read() {
            default_target = lang.clone();
        }
        if let Ok(c) = state.config.read() {
            saved_pos = c.reverse_pos;
        }
        state
            .last_reverse_shown_ms
            .store(now_ms(), Ordering::SeqCst);
    }
    if let Some(win) = app.get_webview_window("reverse") {
        let _ = win.set_size(Size::Logical(LogicalSize::new(560.0, 355.0)));
        if let Some((sx, sy)) = saved_pos {
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(sx, sy)));
        } else if let Ok(Some(mon)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
            let mp = mon.position();
            let ms = mon.size();
            let scale = mon.scale_factor();
            let w_px = (560.0 * scale).round() as i32;
            let x = mp.x + (ms.width as i32 - w_px) / 2;
            let y = mp.y + ((ms.height as f64) * 0.18).round() as i32;
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
        } else {
            let _ = win.center();
        }
        let _ = win.unminimize();
        let was_visible = win.is_visible().unwrap_or(false);
        let is_pinned = if let Some(state) = app.try_state::<AppState>() {
            if !was_visible {
                state.reverse_pinned.store(true, Ordering::SeqCst);
            }
            state.reverse_pinned.load(Ordering::SeqCst)
        } else {
            true
        };
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                    hwnd.0 as *mut core::ffi::c_void,
                );
            }
        }
        let _ = win.set_focus();
        let _ = app.emit_to(
            "reverse",
            "translator:open",
            serde_json::json!({ "mode": "reverse", "text": "", "target_lang": default_target, "pinned": is_pinned }),
        );
    }
}

#[tauri::command]
async fn search(query: String, state: State<'_, AppState>) -> Result<Vec<SearchItem>, String> {
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.search(&query))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_preview(path: String, kind: String) -> Result<PreviewData, String> {
    tauri::async_runtime::spawn_blocking(move || preview::build_preview(&path, &kind))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_icons_batch(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, String> {
    let icons = Arc::clone(&state.icons);
    tauri::async_runtime::spawn_blocking(move || icons.get_batch(&paths))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fast_translate(
    text: String,
    domain: Option<String>,
    target_lang: Option<String>,
    state: State<'_, AppState>,
) -> Result<FastTranslateResult, String> {
    let tr = Arc::clone(&state.translator);
    let dom = domain.unwrap_or_else(|| {
        state
            .config
            .read()
            .map(|c| c.translate_domain.clone())
            .unwrap_or_else(|_| "it".into())
    });
    tauri::async_runtime::spawn_blocking(move || {
        tr.fast_translate(&text, &dom, target_lang.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reverse_translate_ai(
    text: String,
    target_lang: Option<String>,
    state: State<'_, AppState>,
) -> Result<ReverseTranslateResult, String> {
    let tr = Arc::clone(&state.translator);
    let cfg = state.config.read().map(|c| c.clone()).unwrap_or_default();
    let tl = target_lang.unwrap_or_else(|| "en".to_string());
    tauri::async_runtime::spawn_blocking(move || tr.reverse_translate_ai(&text, &tl, &cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn deep_ai_translate(
    text: String,
    state: State<'_, AppState>,
) -> Result<DeepAiResult, String> {
    let tr = Arc::clone(&state.translator);
    let cfg = state.config.read().map(|c| c.clone()).unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || tr.deep_ai_translate(&text, &cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn writing_tool_ai(
    text: String,
    action: String,
    state: State<'_, AppState>,
) -> Result<WritingToolResult, String> {
    let tr = Arc::clone(&state.translator);
    let cfg = state.config.read().map(|c| c.clone()).unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || tr.writing_tool_ai(&text, &action, &cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_settings_window(app: tauri::AppHandle) {
    show_settings_window(&app);
}

#[tauri::command]
fn hide_settings_window(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn open_config_file() {
    open_config_file_in_editor();
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https:// URLs are allowed".into());
    }
    sys_cmd::open_file_or_app(&url)
}

fn startup_lnk_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| {
        d.join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("Lumina.lnk")
    })
}

#[tauri::command]
async fn get_autostart() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        use std::os::windows::process::CommandExt;
    let task_exists = std::process::Command::new("schtasks")
        .args(["/Query", "/TN", "LuminAutoStart"])
        .creation_flags(0x08000000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
        || std::process::Command::new("schtasks")
            .args(["/Query", "/TN", "LuminaAutoStart"])
            .creation_flags(0x08000000)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if task_exists {
            return true;
        }
        startup_lnk_path().map(|p| p.exists()).unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use std::os::windows::process::CommandExt;
        if let Some(lnk) = startup_lnk_path() {
            if lnk.exists() {
                let _ = std::fs::remove_file(&lnk);
            }
        }
        if !enabled {
            let _ = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    "Unregister-ScheduledTask -TaskName 'LuminAutoStart' -Confirm:$false -ErrorAction SilentlyContinue; Unregister-ScheduledTask -TaskName 'LuminaAutoStart' -Confirm:$false -ErrorAction SilentlyContinue",
                ])
                .creation_flags(0x08000000)
                .status();
            return Ok(false);
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "Unregister-ScheduledTask -TaskName 'LuminaAutoStart' -Confirm:$false -ErrorAction SilentlyContinue; $a=New-ScheduledTaskAction -Execute '{}' -Argument '--background --with-arke'; $t=New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Seconds 0); Register-ScheduledTask -TaskName 'LuminAutoStart' -Action $a -Trigger $t -Settings $s -Force | Out-Null",
            exe_str
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(0x08000000)
            .status()
            .map_err(|e| e.to_string())?;
        Ok(status.success())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_ai_models(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let cfg = config::load_config();
    if let Ok(mut w) = state.config.write() {
        *w = cfg.clone();
    }
    let gemini_key = cfg.ai_api_key.clone();
    let groq_key = cfg.groq_api_key.clone();
    let openrouter_key = if !cfg.openrouter_api_key.trim().is_empty() {
        cfg.openrouter_api_key.clone()
    } else if gemini_key.trim().starts_with("sk-or-") {
        gemini_key.clone()
    } else if groq_key.trim().starts_with("sk-or-") {
        groq_key.clone()
    } else {
        String::new()
    };
    let use_gemini = !gemini_key.trim().is_empty() && !gemini_key.trim().starts_with("sk-or-") && !gemini_key.trim().starts_with("gsk_");
    let use_groq = !groq_key.trim().is_empty() && !groq_key.trim().starts_with("sk-or-");
    let use_openrouter = !openrouter_key.trim().is_empty();

    tauri::async_runtime::spawn_blocking(move || {
        let mut all = Vec::new();
        if use_groq {
            all.extend(translate::list_groq_text_models(&groq_key));
        }
        if use_openrouter {
            all.extend(translate::list_openrouter_text_models(&openrouter_key));
        }
        if use_gemini {
            all.extend(translate::list_gemini_text_models(&gemini_key));
        }
        all
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn insert_reverse_translation(
    text: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let is_pinned = if window.label() == "reverse" {
        state.reverse_pinned.load(Ordering::SeqCst)
    } else {
        state.translator_pinned.load(Ordering::SeqCst)
    };
    let last_ext = win_hook::get_last_external_hwnd();
    let target_hwnd = if last_ext != 0 {
        last_ext
    } else {
        state.reverse_target_hwnd.load(Ordering::SeqCst)
    };

    // 1. Copy reliably to clipboard first (with retries)
    let text_for_cb = text.clone();
    tauri::async_runtime::spawn_blocking(move || win_hook::set_clipboard_reliable(&text_for_cb))
        .await
        .map_err(|e| e.to_string())??;

    // 2. Transfer foreground focus ON THE MAIN UI THREAD (which owns our foreground window!)
    let win_for_ui = window.clone();
    let _ = app.run_on_main_thread(move || {
        if target_hwnd != 0 {
            let _ = win_hook::focus_target_hwnd(target_hwnd);
        }
        if !is_pinned {
            let _ = win_for_ui.hide();
        }
    });

    // 3. Confirm focus & send crisp Ctrl+V
    let pasted = tauri::async_runtime::spawn_blocking(move || win_hook::paste_after_focus(target_hwnd))
        .await
        .map_err(|e| e.to_string())?;

    if pasted {
        let title = win_hook::get_window_title(target_hwnd);
        let short = title.chars().take(24).collect::<String>();
        Ok(if short.is_empty() {
            "Đã chèn!".into()
        } else {
            format!("Đã chèn → {}", short)
        })
    } else {
        Ok("Đã copy (bấm Ctrl+V)".into())
    }
}

#[tauri::command]
fn hide_translator(window: tauri::WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
fn set_translator_pinned(pinned: bool, window: tauri::WebviewWindow, state: State<'_, AppState>) {
    if window.label() == "reverse" {
        state.reverse_pinned.store(pinned, Ordering::SeqCst);
    } else {
        state.translator_pinned.store(pinned, Ordering::SeqCst);
    }
}

#[tauri::command]
fn set_translator_size(width: f64, height: f64, window: tauri::WebviewWindow) {
    let _ = window.set_size(Size::Logical(LogicalSize::new(width, height)));
}

#[tauri::command]
fn execute_item(
    id: String,
    path: String,
    kind: String,
    reveal: bool,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    match kind.as_str() {
        "calculator" => {
            let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
            cb.set_text(path).map_err(|e| e.to_string())?;
            Ok("Đã sao chép kết quả!".into())
        }
        "command" => {
            if id == "cmd:reindex" {
                state.engine.start_indexing(Some(Arc::clone(&state.icons)));
                return Ok("Đang quét lại ứng dụng & tệp...".into());
            }
            if id == "cmd:reverse_tr" {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
                show_translator_reverse(&app);
                return Ok("Mở Dịch ngược".into());
            }
            if id == "cmd:lumina_settings" {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
                show_settings_window(&app);
                return Ok("Mở Cài đặt Lumin".into());
            }
            let msg = sys_cmd::run_system_command(&id)?;
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.hide();
            }
            Ok(msg)
        }
        _ => {
            state.engine.record_usage(&path);
            if reveal {
                sys_cmd::reveal_in_file_manager(&path)?;
            } else {
                sys_cmd::open_file_or_app(&path)?;
            }
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.hide();
            }
            Ok("OK".into())
        }
    }
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_index_stats(state: State<'_, AppState>) -> IndexStats {
    state.engine.stats()
}

#[tauri::command]
fn trigger_reindex(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.start_indexing(Some(Arc::clone(&state.icons)));
    Ok(())
}

#[tauri::command]
fn hide_window(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn set_window_expanded(expanded: bool, app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let height = if expanded { 460.0 } else { 58.0 };
        let _ = win.set_size(Size::Logical(LogicalSize::new(680.0, height)));
    }
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> AppConfig {
    let fresh = config::load_config();
    if let Ok(mut w) = state.config.write() {
        *w = fresh.clone();
    }
    fresh
}

#[tauri::command]
fn update_config(mut new_cfg: AppConfig, state: State<'_, AppState>, app: tauri::AppHandle) {
    // Preserve saved window positions when Settings UI saves config
    if let Ok(cur) = state.config.read() {
        if new_cfg.spotlight_pos.is_none() {
            new_cfg.spotlight_pos = cur.spotlight_pos;
        }
        if new_cfg.reverse_pos.is_none() {
            new_cfg.reverse_pos = cur.reverse_pos;
        }
    }
    win_hook::set_enabled(new_cfg.win_key_enabled);
    win_hook::set_selection_mode(&new_cfg.selection_trigger);
    config::save_config(&new_cfg);
    let theme = new_cfg.theme.clone();
    if let Ok(mut w) = state.config.write() {
        *w = new_cfg;
    }
    for label in ["main", "translator", "reverse", "settings"] {
        if let Some(win) = app.get_webview_window(label) {
            apply_theme_vibrancy(&win, &theme);
            let _ = win.emit("lumina:theme", theme.clone());
        }
    }
}

fn open_config_file_in_editor() {
    if let Some(dir) = dirs::config_dir() {
        let path = dir.join("Lumin").join("config.json");
        if !path.exists() {
            config::save_config(&AppConfig::default());
        }
        let path_str = path.to_string_lossy().to_string();
        // Prefer VS Code, then Notepad, so .json doesn't open an empty IDE window
        if let Some(local_app) = dirs::data_local_dir() {
            let vscode = local_app
                .join("Programs")
                .join("Microsoft VS Code")
                .join("Code.exe");
            if vscode.exists() && std::process::Command::new(vscode).arg(&path_str).spawn().is_ok() {
                return;
            }
        }
        if std::process::Command::new("notepad.exe")
            .arg(&path_str)
            .spawn()
            .is_err()
        {
            let _ = sys_cmd::open_file_or_app(&path_str);
        }
    }
}

fn apply_theme_vibrancy(win: &tauri::WebviewWindow, theme: &str) {
    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = win.hwnd() {
            win_hook::register_own_hwnd(hwnd.0 as isize);
            let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
            unsafe {
                let corner_pref: u32 = DWMWCP_ROUND as u32;
                let _ = DwmSetWindowAttribute(
                    raw_hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    &corner_pref as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );

                let dark_mode: u32 = if theme == "light" { 0 } else { 1 };
                let _ = DwmSetWindowAttribute(
                    raw_hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    &dark_mode as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );

                let backdrop: u32 = 3;
                let hr = DwmSetWindowAttribute(
                    raw_hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    &backdrop as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
                if hr != 0 {
                    let _ = window_vibrancy::apply_mica(win, Some(theme != "light"));
                }
            }
        }
    }
}

fn selection_mode_label(mode: &str) -> &'static str {
    match mode {
        "alt_drag" => "Bôi đen dịch: Alt + Kéo chuột",
        "ctrl_drag" => "Bôi đen dịch: Ctrl + Kéo chuột",
        "double_ctrl_c" => "Bôi đen dịch: Ctrl+C hai lần",
        _ => "Bôi đen dịch: Đang TẮT",
    }
}

fn domain_label(dom: &str) -> &'static str {
    match dom {
        "it" => "Chuyên ngành dịch: IT / Lập trình",
        "academic" => "Chuyên ngành dịch: Học thuật",
        "business" => "Chuyên ngành dịch: Kinh doanh",
        _ => "Chuyên ngành dịch: Tổng quát",
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn acquire_single_instance(start_in_background: bool) -> Option<usize> {
    let mutex_name = to_wide("Local\\LuminaSpotlightMutex_v1");
    let event_name = to_wide("Local\\LuminaSpotlightWakeEvent_v1");
    unsafe {
        let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            if !start_in_background {
                let ev = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if !ev.is_null() {
                    SetEvent(ev);
                }
            }
            return None;
        }
        let wake_event = CreateEventW(null(), 0, 0, event_name.as_ptr());
        Some(wake_event as usize)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let start_in_background = args.iter().any(|a| a == "--background");
    let launch_arke = args.iter().any(|a| a == "--with-arke");

    let Some(wake_event_raw) = acquire_single_instance(start_in_background) else {
        return;
    };

    if launch_arke {
        if let Some(arke) = sys_cmd::find_arke_exe() {
            let _ = std::process::Command::new(arke)
                .arg("--background")
                .spawn();
        }
    }

    let icons = Arc::new(IconCache::new());
    let engine = Arc::new(SearchEngine::new());
    // Apps are already loaded in ~2ms from apps_cache.json; defer full disk crawl slightly
    // on background boot so Alt+Space / Alt+R become ready immediately!
    {
        let eng_bg = Arc::clone(&engine);
        let icons_bg = Arc::clone(&icons);
        let delay_secs = if start_in_background { 4 } else { 0 };
        std::thread::spawn(move || {
            if delay_secs > 0 {
                std::thread::sleep(std::time::Duration::from_secs(delay_secs));
            }
            eng_bg.start_indexing(Some(icons_bg));
            eng_bg.start_watcher();
        });
    }

    let cfg = config::load_config();
    config::save_config(&cfg); // Ensure config.json exists with all fields
    win_hook::set_enabled(cfg.win_key_enabled);
    win_hook::set_selection_mode(&cfg.selection_trigger);
    let config_arc = Arc::new(RwLock::new(cfg.clone()));

    let translator = Arc::new(TranslatorState::new());
    let last_shown_ms = Arc::new(AtomicU64::new(now_ms()));
    let last_translator_shown_ms = Arc::new(AtomicU64::new(0));
    let last_reverse_shown_ms = Arc::new(AtomicU64::new(0));
    // Default pinned ON for both reading popup and reverse translate
    let translator_pinned = Arc::new(AtomicBool::new(true));
    let reverse_pinned = Arc::new(AtomicBool::new(true));
    let reverse_target_hwnd = Arc::new(AtomicIsize::new(0));
    let last_selection_lang = Arc::new(RwLock::new("en".to_string()));

    let shortcut_spotlight = Shortcut::new(Some(Modifiers::ALT), Code::Space);
    let shortcut_reverse = Shortcut::new(Some(Modifiers::ALT), Code::KeyR);
    let shortcut_writing = Shortcut::new(Some(Modifiers::ALT), Code::KeyW);

    tauri::Builder::default()
        .manage(AppState {
            engine: Arc::clone(&engine),
            icons: Arc::clone(&icons),
            config: Arc::clone(&config_arc),
            translator: Arc::clone(&translator),
            last_shown_ms: Arc::clone(&last_shown_ms),
            last_translator_shown_ms: Arc::clone(&last_translator_shown_ms),
            last_reverse_shown_ms: Arc::clone(&last_reverse_shown_ms),
            translator_pinned: Arc::clone(&translator_pinned),
            reverse_pinned: Arc::clone(&reverse_pinned),
            reverse_target_hwnd: Arc::clone(&reverse_target_hwnd),
            last_selection_lang: Arc::clone(&last_selection_lang),
        })
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if *shortcut == shortcut_reverse {
                        if event.state() == ShortcutState::Released {
                            show_translator_reverse(app);
                        }
                    } else if *shortcut == shortcut_writing {
                        if event.state() == ShortcutState::Released {
                            let fg = win_hook::get_foreground_hwnd();
                            let h = app.clone();
                            std::thread::spawn(move || {
                                let txt = win_hook::capture_selected_text(false).unwrap_or_default();
                                show_translator_writing(&h, txt, fg);
                            });
                        }
                    } else if event.state() == ShortcutState::Pressed {
                        toggle_spotlight(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            if let Some(win) = app.get_webview_window("main") {
                apply_theme_vibrancy(&win, &cfg.theme);
                position_spotlight(&win, cfg.spotlight_pos);
                if !start_in_background {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            if let Some(twin) = app.get_webview_window("translator") {
                apply_theme_vibrancy(&twin, &cfg.theme);
            }
            if let Some(rwin) = app.get_webview_window("reverse") {
                apply_theme_vibrancy(&rwin, &cfg.theme);
            }
            if let Some(swin) = app.get_webview_window("settings") {
                apply_theme_vibrancy(&swin, &cfg.theme);
            }

            // Start mouse selection hook (and keyboard hook ONLY if Win-key or double-Ctrl+C is enabled,
            // keeping the keyboard hook chain 100% clean for UniKeyNT/EVKey by default).
            {
                let handle_win = app.handle().clone();
                let handle_sel = app.handle().clone();
                let need_kb_hook =
                    cfg.win_key_enabled || cfg.selection_trigger == "double_ctrl_c";
                win_hook::start_hooks(
                    need_kb_hook,
                    move || toggle_spotlight(&handle_win),
                    move |cx, cy, already_copied| {
                        let h = handle_sel.clone();
                        std::thread::spawn(move || {
                            if let Some(txt) = win_hook::capture_selected_text(already_copied) {
                                show_translator_selection(&h, txt, cx, cy);
                            }
                        });
                    },
                );
            }

            // Listen for wake events from second-instance launches
            if wake_event_raw != 0 {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let ev = wake_event_raw as *mut core::ffi::c_void;
                    loop {
                        let wait = unsafe { WaitForSingleObject(ev, INFINITE) };
                        if wait == WAIT_OBJECT_0 {
                            show_spotlight(&handle);
                        } else {
                            break;
                        }
                    }
                });
            }

            // Register global shortcuts: Alt+Space (Spotlight), Alt+R (Reverse), Alt+W (Writing Tools)
            let reg_sp = app.global_shortcut().register(shortcut_spotlight);
            let reg_rev = app.global_shortcut().register(shortcut_reverse);
            let reg_wr = app.global_shortcut().register(shortcut_writing);
            if reg_sp.is_err() || reg_rev.is_err() || reg_wr.is_err() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    for _ in 0..8 {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        let _ = handle.global_shortcut().register(shortcut_spotlight);
                        let _ = handle.global_shortcut().register(shortcut_reverse);
                        let _ = handle.global_shortcut().register(shortcut_writing);
                    }
                });
            }

            // System Tray menu
            let open_i = MenuItem::with_id(app, "open", "Mở Lumina (Alt+Space)", true, None::<&str>)?;
            let rev_i = MenuItem::with_id(app, "reverse", "Dịch ngược Việt → Anh (Alt+R)", true, None::<&str>)?;
            let wr_i = MenuItem::with_id(app, "writing", "AI Writing Tools (Alt+W)", true, None::<&str>)?;
            let settings_i = MenuItem::with_id(app, "open_settings", "Cài đặt Lumina...", true, None::<&str>)?;
            let sel_i = MenuItem::with_id(
                app,
                "cycle_sel",
                selection_mode_label(&cfg.selection_trigger),
                true,
                None::<&str>,
            )?;
            let dom_i = MenuItem::with_id(
                app,
                "cycle_domain",
                domain_label(&cfg.translate_domain),
                true,
                None::<&str>,
            )?;
            let arke_i = MenuItem::with_id(app, "arke", "Mở Arke", true, None::<&str>)?;
            let theme_i = MenuItem::with_id(
                app,
                "toggle_theme",
                if cfg.theme == "light" {
                    "Chuyển sang giao diện Tối (Dark)"
                } else {
                    "Chuyển sang giao diện Sáng (Light)"
                },
                true,
                None::<&str>,
            )?;
            let winkey_i = MenuItem::with_id(
                app,
                "toggle_winkey",
                if cfg.win_key_enabled {
                    "Phím Win mở Lumina: Đang BẬT"
                } else {
                    "Phím Win mở Lumina: Đang TẮT"
                },
                true,
                None::<&str>,
            )?;
            let reset_pos_i = MenuItem::with_id(app, "reset_pos", "Đặt lại vị trí cửa sổ", true, None::<&str>)?;
            let reindex_i = MenuItem::with_id(app, "reindex", "Quét lại tệp (Re-index)", true, None::<&str>)?;
            let about_i = MenuItem::with_id(app, "about", "Lumin v0.1 · Crafted by Edwin", false, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Thoát Lumin", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &open_i,
                    &rev_i,
                    &wr_i,
                    &settings_i,
                    &sel_i,
                    &dom_i,
                    &arke_i,
                    &theme_i,
                    &winkey_i,
                    &reset_pos_i,
                    &reindex_i,
                    &about_i,
                    &quit_i,
                ],
            )?;

            let theme_item_clone = theme_i.clone();
            let winkey_item_clone = winkey_i.clone();
            let sel_item_clone = sel_i.clone();
            let dom_item_clone = dom_i.clone();

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Lumin by Edwin — Spotlight & Dịch nhanh (Alt+Space / Alt+R / Alt+W)")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => show_spotlight(app),
                    "reverse" => show_translator_reverse(app),
                    "writing" => show_translator_writing(app, String::new(), 0),
                    "open_settings" => show_settings_window(app),
                    "cycle_sel" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let next = if let Ok(mut c) = state.config.write() {
                                c.selection_trigger = match c.selection_trigger.as_str() {
                                    "alt_drag" => "ctrl_drag".into(),
                                    "ctrl_drag" => "double_ctrl_c".into(),
                                    "double_ctrl_c" => "off".into(),
                                    _ => "alt_drag".into(),
                                };
                                config::save_config(&c);
                                c.selection_trigger.clone()
                            } else {
                                "alt_drag".into()
                            };
                            win_hook::set_selection_mode(&next);
                            let _ = sel_item_clone.set_text(selection_mode_label(&next));
                        }
                    }
                    "cycle_domain" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let next = if let Ok(mut c) = state.config.write() {
                                c.translate_domain = match c.translate_domain.as_str() {
                                    "it" => "general".into(),
                                    "general" => "academic".into(),
                                    "academic" => "business".into(),
                                    _ => "it".into(),
                                };
                                config::save_config(&c);
                                c.translate_domain.clone()
                            } else {
                                "it".into()
                            };
                            let _ = dom_item_clone.set_text(domain_label(&next));
                        }
                    }
                    "open_config" => open_config_file_in_editor(),
                    "arke" => {
                        let _ = sys_cmd::run_system_command("cmd:arke");
                    }
                    "toggle_theme" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let new_theme = if let Ok(mut c) = state.config.write() {
                                c.theme = if c.theme == "light" {
                                    "dark".into()
                                } else {
                                    "light".into()
                                };
                                config::save_config(&c);
                                c.theme.clone()
                            } else {
                                "dark".into()
                            };
                            let _ = theme_item_clone.set_text(if new_theme == "light" {
                                "Chuyển sang giao diện Tối (Dark)"
                            } else {
                                "Chuyển sang giao diện Sáng (Light)"
                            });
                            for label in ["main", "translator", "reverse", "settings"] {
                                if let Some(win) = app.get_webview_window(label) {
                                    apply_theme_vibrancy(&win, &new_theme);
                                    let _ = win.emit("lumina:theme", new_theme.clone());
                                }
                            }
                        }
                    }
                    "toggle_winkey" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let enabled = if let Ok(mut c) = state.config.write() {
                                c.win_key_enabled = !c.win_key_enabled;
                                config::save_config(&c);
                                c.win_key_enabled
                            } else {
                                false
                            };
                            win_hook::set_enabled(enabled);
                            let _ = winkey_item_clone.set_text(if enabled {
                                "Phím Win mở Lumin: Đang BẬT"
                            } else {
                                "Phím Win mở Lumin: Đang TẮT"
                            });
                        }
                    }
                    "reset_pos" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            if let Ok(mut c) = state.config.write() {
                                c.spotlight_pos = None;
                                c.reverse_pos = None;
                                config::save_config(&c);
                            }
                        }
                    }
                    "reindex" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            state.engine.start_indexing(Some(Arc::clone(&state.icons)));
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_spotlight(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app);

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // Force WebView2 + DWM Acrylic surface to re-sync cleanly when dragged across
                // monitors with different DPI scaling (prevents right-edge dark strip artifact).
                let app = window.app_handle().clone();
                let lbl = window.label().to_string();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let app_ui = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(w) = app_ui.get_webview_window(&lbl) {
                            if let Ok(sz) = w.inner_size() {
                                let _ = w.set_size(Size::Physical(tauri::PhysicalSize::new(
                                    sz.width.saturating_add(1),
                                    sz.height,
                                )));
                                let _ = w.set_size(Size::Physical(sz));
                            }
                            let theme = app_ui
                                .try_state::<AppState>()
                                .and_then(|s| s.config.read().ok().map(|c| c.theme.clone()))
                                .unwrap_or_else(|| "dark".into());
                            apply_theme_vibrancy(&w, &theme);
                        }
                    });
                });
            }
            WindowEvent::Moved(pos) => {
                let lbl = window.label();
                if (lbl == "main" || lbl == "reverse") && window.is_visible().unwrap_or(false) {
                    let app = window.app_handle();
                    if let Some(state) = app.try_state::<AppState>() {
                        let elapsed = if lbl == "main" {
                            now_ms().saturating_sub(state.last_shown_ms.load(Ordering::SeqCst))
                        } else {
                            now_ms().saturating_sub(state.last_reverse_shown_ms.load(Ordering::SeqCst))
                        };
                        // Save only user drags (ignore initial programmatic positioning right on open)
                        if elapsed > 300 && pos.x > -10000 && pos.y > -10000 {
                            if let Ok(mut c) = state.config.write() {
                                if lbl == "main" {
                                    c.spotlight_pos = Some((pos.x, pos.y));
                                } else {
                                    c.reverse_pos = Some((pos.x, pos.y));
                                }
                                config::save_config(&c);
                            }
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => {
                if window.label() == "settings" {
                    return;
                }
                let app = window.app_handle();
                if let Some(state) = app.try_state::<AppState>() {
                    // Track the external window user just clicked into so pinned Reverse Translate
                    // always pastes into the latest active chat/editor window!
                    let fg_hwnd = win_hook::get_foreground_hwnd();
                    if fg_hwnd != 0 && !is_own_lumina_hwnd(app, fg_hwnd) {
                        state.reverse_target_hwnd.store(fg_hwnd, Ordering::SeqCst);
                        win_hook::record_external_hwnd(fg_hwnd);
                    }
                    if window.label() == "translator" {
                        if state.translator_pinned.load(Ordering::Relaxed) {
                            return;
                        }
                        // Keep the reading popup open if user just opened Reverse Translate (Alt+R)
                        let rev_visible = app
                            .get_webview_window("reverse")
                            .and_then(|w| w.is_visible().ok())
                            .unwrap_or(false);
                        let rev_just_opened = now_ms()
                            .saturating_sub(state.last_reverse_shown_ms.load(Ordering::SeqCst))
                            < 1200;
                        if rev_visible || rev_just_opened {
                            return;
                        }
                        let elapsed = now_ms()
                            .saturating_sub(state.last_translator_shown_ms.load(Ordering::SeqCst));
                        if elapsed > 450 {
                            let _ = window.hide();
                        }
                    } else if window.label() == "reverse" {
                        if state.reverse_pinned.load(Ordering::Relaxed) {
                            return;
                        }
                        let elapsed = now_ms()
                            .saturating_sub(state.last_reverse_shown_ms.load(Ordering::SeqCst));
                        if elapsed > 450 {
                            let _ = window.hide();
                        }
                    } else {
                        let elapsed =
                            now_ms().saturating_sub(state.last_shown_ms.load(Ordering::SeqCst));
                        if elapsed > 450 {
                            let _ = window.hide();
                        }
                    }
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            search,
            get_preview,
            get_icons_batch,
            fast_translate,
            reverse_translate_ai,
            deep_ai_translate,
            writing_tool_ai,
            list_ai_models,
            insert_reverse_translation,
            hide_translator,
            set_translator_pinned,
            set_translator_size,
            open_settings_window,
            hide_settings_window,
            open_config_file,
            open_external_url,
            get_autostart,
            set_autostart,
            execute_item,
            copy_to_clipboard,
            get_index_stats,
            trigger_reindex,
            hide_window,
            set_window_expanded,
            get_config,
            update_config
        ])
        .run(tauri::generate_context!())
        .expect("error while running Lumina");
}
