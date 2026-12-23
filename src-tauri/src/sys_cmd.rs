use crate::models::{ItemKind, SearchItem};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct SysCommandDef {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub keywords: &'static str,
    pub icon: &'static str,
    pub confirm: bool,
}

pub const SYS_COMMANDS: &[SysCommandDef] = &[
    SysCommandDef {
        id: "cmd:arke",
        title: "Open Arke",
        subtitle: "Mở trình quản lý file Arke",
        keywords: "arke explorer files thu muc file manager",
        icon: "folder",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:reverse_tr",
        title: "Dịch ngược Việt → Anh (Alt+R)",
        subtitle: "Gõ tiếng Việt để tự chèn tiếng Anh vào chỗ đang gõ",
        keywords: "dich nguoc translate reverse tieng anh vietnamese english",
        icon: "cmd",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:lumina_settings",
        title: "Cài đặt Lumina (Settings)",
        subtitle: "Cấu hình API Key (Groq/Gemini), Model, Phím tắt & Giao diện",
        keywords: "lumina settings cai dat api key groq gemini model theme",
        icon: "settings",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:lock",
        title: "Lock PC",
        subtitle: "Khóa màn hình Windows ngay lập tức",
        keywords: "lock khoa man hinh screen",
        icon: "lock",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:sleep",
        title: "Sleep",
        subtitle: "Đưa máy vào chế độ ngủ (Sleep)",
        keywords: "sleep ngu tam nghi suspend",
        icon: "moon",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:restart",
        title: "Restart PC",
        subtitle: "Khởi động lại Windows (nhấn Enter lần nữa để xác nhận)",
        keywords: "restart reboot khoi dong lai",
        icon: "refresh",
        confirm: true,
    },
    SysCommandDef {
        id: "cmd:shutdown",
        title: "Shut Down PC",
        subtitle: "Tắt máy tính (nhấn Enter lần nữa để xác nhận)",
        keywords: "shutdown tat may power off",
        icon: "power",
        confirm: true,
    },
    SysCommandDef {
        id: "cmd:empty_bin",
        title: "Empty Recycle Bin",
        subtitle: "Dọn sạch Thùng rác (nhấn Enter lần nữa để xác nhận)",
        keywords: "empty recycle bin trash don thung rac xoa rac",
        icon: "trash",
        confirm: true,
    },
    SysCommandDef {
        id: "cmd:settings",
        title: "Windows Settings",
        subtitle: "Mở cài đặt hệ thống Windows",
        keywords: "settings cai dat windows config",
        icon: "settings",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:wifi",
        title: "Wi-Fi Settings",
        subtitle: "Mở cài đặt mạng Wi-Fi",
        keywords: "wifi network mang internet",
        icon: "wifi",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:bluetooth",
        title: "Bluetooth & Devices",
        subtitle: "Mở cài đặt Bluetooth và thiết bị",
        keywords: "bluetooth devices thiet bi tai nghe",
        icon: "bluetooth",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:display",
        title: "Display Settings",
        subtitle: "Mở cài đặt màn hình & độ phân giải",
        keywords: "display monitor man hinh brightness do sang",
        icon: "monitor",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:sound",
        title: "Sound Settings",
        subtitle: "Mở cài đặt âm thanh & loa",
        keywords: "sound audio volume am thanh loa mic",
        icon: "volume",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:taskmgr",
        title: "Task Manager",
        subtitle: "Mở trình quản lý tác vụ Windows",
        keywords: "task manager taskmgr cpu ram process",
        icon: "cpu",
        confirm: false,
    },
    SysCommandDef {
        id: "cmd:reindex",
        title: "Re-index Files",
        subtitle: "Quét lại danh sách ứng dụng và file cho Lumina",
        keywords: "reindex refresh cap nhat quet lai index",
        icon: "refresh",
        confirm: false,
    },
];

pub fn find_arke_exe() -> Option<PathBuf> {
    if let Some(local_app) = dirs::data_local_dir() {
        let p = local_app.join("Programs").join("Arke").join("arke.exe");
        if p.exists() {
            return Some(p);
        }
    }
    let pf = PathBuf::from(r"C:\Program Files\Arke\arke.exe");
    if pf.exists() {
        return Some(pf);
    }
    None
}

pub fn open_folder_smart(path: &str) -> Result<(), String> {
    if let Some(arke) = find_arke_exe() {
        Command::new(arke)
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch Arke: {}", e))?;
        return Ok(());
    }
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map_err(|e| format!("Failed to launch Explorer: {}", e))?;
    Ok(())
}

pub fn reveal_in_file_manager(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if let Some(arke) = find_arke_exe() {
        // Arke accepts a file or folder path; for a file, open its parent folder or pass directly
        let target = if p.is_file() {
            p.parent()
                .map(|parent| parent.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string())
        } else {
            path.to_string()
        };
        Command::new(arke)
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to reveal in Arke: {}", e))?;
        return Ok(());
    }
    Command::new("explorer.exe")
        .arg(format!("/select,{}", path))
        .spawn()
        .map_err(|e| format!("Failed to reveal in Explorer: {}", e))?;
    Ok(())
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn shell_execute(path: &str, verb: Option<&str>) -> Result<(), String> {
    let path_w = to_wide(path);
    let verb_w = verb.map(to_wide);
    let verb_ptr = verb_w.as_ref().map(|v| v.as_ptr()).unwrap_or(null());
    let ret = unsafe {
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        ShellExecuteW(
            null_mut(),
            verb_ptr,
            path_w.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
    };
    if ret > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed (code {}) for {}", ret, path))
    }
}

pub fn open_file_or_app(path: &str) -> Result<(), String> {
    if let Some(app_id) = path.strip_prefix("uwp:") {
        Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{}", app_id))
            .spawn()
            .map_err(|e| format!("Failed to launch Windows App {}: {}", app_id, e))?;
        return Ok(());
    }
    let p = Path::new(path);
    if p.is_dir() {
        return open_folder_smart(path);
    }
    // Use Win32 ShellExecuteW directly: handles .lnk targets, working dirs, UAC manifests,
    // double spaces in usernames, &, (), and Unicode paths reliably without cmd.exe mangling.
    if shell_execute(path, Some("open")).is_ok() {
        return Ok(());
    }
    shell_execute(path, None)
}

pub fn run_system_command(cmd_id: &str) -> Result<String, String> {
    match cmd_id {
        "cmd:arke" => {
            if let Some(arke) = find_arke_exe() {
                Command::new(arke)
                    .spawn()
                    .map_err(|e| format!("Cannot start Arke: {}", e))?;
                Ok("Đã mở Arke".into())
            } else {
                Command::new("explorer.exe")
                    .spawn()
                    .map_err(|e| format!("Cannot start Explorer: {}", e))?;
                Ok("Đã mở File Explorer".into())
            }
        }
        "cmd:lock" => {
            Command::new("rundll32.exe")
                .args(["user32.dll,LockWorkStation"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đã khóa màn hình".into())
        }
        "cmd:sleep" => {
            Command::new("rundll32.exe")
                .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đang chuyển sang chế độ ngủ...".into())
        }
        "cmd:restart" => {
            Command::new("shutdown")
                .args(["/r", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đang khởi động lại...".into())
        }
        "cmd:shutdown" => {
            Command::new("shutdown")
                .args(["/s", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đang tắt máy...".into())
        }
        "cmd:empty_bin" => {
            Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    "Clear-RecycleBin -Force -ErrorAction SilentlyContinue",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đã dọn sạch Thùng rác".into())
        }
        "cmd:settings" => open_uri("ms-settings:"),
        "cmd:wifi" => open_uri("ms-settings:network-wifi"),
        "cmd:bluetooth" => open_uri("ms-settings:bluetooth"),
        "cmd:display" => open_uri("ms-settings:display"),
        "cmd:sound" => open_uri("ms-settings:sound"),
        "cmd:taskmgr" => {
            Command::new("cmd")
                .args(["/C", "start", "", "taskmgr"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok("Đã mở Task Manager".into())
        }
        _ => Err(format!("Unknown command: {}", cmd_id)),
    }
}

fn open_uri(uri: &str) -> Result<String, String> {
    Command::new("cmd")
        .args(["/C", "start", "", uri])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(format!("Đã mở {}", uri))
}

pub fn match_commands(query: &str) -> Vec<SearchItem> {
    let q = query.trim().trim_start_matches('>').trim().to_lowercase();
    let command_mode = query.trim().starts_with('>');

    let mut out = Vec::new();
    for def in SYS_COMMANDS {
        if q.is_empty() && !command_mode {
            continue;
        }
        let title_low = def.title.to_lowercase();
        let hay = format!("{} {} {}", title_low, def.subtitle.to_lowercase(), def.keywords);

        let score = if q.is_empty() && command_mode {
            50_000
        } else if title_low == q {
            95_000
        } else if title_low.starts_with(&q) {
            85_000
        } else if hay.contains(&q) {
            65_000
        } else {
            continue;
        };

        out.push(SearchItem {
            id: def.id.to_string(),
            title: def.title.to_string(),
            subtitle: def.subtitle.to_string(),
            path: def.id.to_string(),
            kind: ItemKind::Command,
            extension: def.icon.to_string(),
            score: if command_mode { score + 20_000 } else { score },
            confirm: def.confirm,
            calc_expression: String::new(),
            calc_result: String::new(),
        });
    }
    out
}
