use crate::calc;
use crate::models::{IndexStats, ItemKind, SearchItem};
use crate::sys_cmd;
use jwalk::WalkDir;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME,
};
use windows_sys::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const MAX_FILES: usize = 200_000;

#[derive(Deserialize)]
struct StartAppEntry {
    #[serde(rename = "Name")]
    name: Option<String>,
    #[serde(rename = "AppID")]
    app_id: Option<String>,
}

#[derive(Clone)]
struct IndexedEntry {
    name: String,
    name_lower: String,
    char_mask: u64,
    path: String,
    parent_short: String,
    extension: String,
    kind: ItemKind,
    depth: u16,
}

#[inline]
fn ascii_mask(s: &str) -> u64 {
    let mut mask: u64 = 0;
    for b in s.bytes() {
        let c = b.to_ascii_lowercase();
        let bit = match c {
            b'a'..=b'z' => (c - b'a') as u32,
            b'0'..=b'9' => 26 + (c - b'0') as u32,
            b'.' => 36,
            b'-' => 37,
            b'_' => 38,
            b' ' => 39,
            _ => continue,
        };
        mask |= 1u64 << bit;
    }
    mask
}

pub struct SearchEngine {
    apps: Arc<RwLock<Vec<IndexedEntry>>>,
    files: Arc<RwLock<Vec<IndexedEntry>>>,
    usage: Arc<RwLock<HashMap<String, u32>>>,
    indexing: Arc<AtomicBool>,
}

impl SearchEngine {
    pub fn new() -> Self {
        let initial_usage = load_usage_from_disk();
        let cached_apps = load_apps_cache();
        Self {
            apps: Arc::new(RwLock::new(cached_apps)),
            files: Arc::new(RwLock::new(Vec::new())),
            usage: Arc::new(RwLock::new(initial_usage)),
            indexing: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start_watcher(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        std::thread::spawn(move || {
            // Watch ONLY top-level Downloads & Desktop (non-recursive!) to avoid
            // triggering on IDE/build/browser temp files inside nested folders.
            let watch_dirs: Vec<PathBuf> = [dirs::download_dir(), dirs::desktop_dir()]
                .into_iter()
                .flatten()
                .filter(|p| p.exists())
                .collect();

            if watch_dirs.is_empty() {
                return;
            }

            let mut handles = Vec::new();
            for dir in &watch_dirs {
                let wide: Vec<u16> = OsStr::new(dir.as_os_str())
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let h = unsafe {
                    FindFirstChangeNotificationW(
                        wide.as_ptr(),
                        0, // top-level only (0% idle CPU, no nested build/temp churn)
                        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                    )
                };
                if !h.is_null() && h != INVALID_HANDLE_VALUE {
                    handles.push(h);
                }
            }

            if handles.is_empty() {
                return;
            }

            loop {
                let res = unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                let idx = res.wrapping_sub(WAIT_OBJECT_0) as usize;
                if idx < handles.len() {
                    // Cooldown 15s to batch rapid download/rename bursts and keep CPU ~0%
                    std::thread::sleep(Duration::from_secs(15));
                    unsafe {
                        FindNextChangeNotification(handles[idx]);
                    }
                    engine.refresh_files_only();
                } else {
                    break;
                }
            }
        });
    }

    pub fn start_indexing(&self, icons: Option<Arc<crate::icons::IconCache>>) {
        self.start_indexing_inner(true, icons);
    }

    pub fn refresh_files_only(&self) {
        self.start_indexing_inner(false, None);
    }

    fn start_indexing_inner(&self, rescan_apps: bool, icons: Option<Arc<crate::icons::IconCache>>) {
        if self
            .indexing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let apps_ref = Arc::clone(&self.apps);
        let files_ref = Arc::clone(&self.files);
        let indexing_ref = Arc::clone(&self.indexing);

        std::thread::spawn(move || {
            // Stage 1: Installed Apps (only on startup or explicit manual re-index)
            if rescan_apps {
                let scanned_apps = scan_apps();
                save_apps_cache(&scanned_apps);
                if let Ok(mut w) = apps_ref.write() {
                    *w = scanned_apps;
                }
            }
            let _ = icons;

            // Stage 2: User Files & Folders (gentle background crawl: max 2 threads)
            let mut scanned_files = scan_user_files();
            scanned_files.sort_by_key(|e| e.depth);
            if let Ok(mut w) = files_ref.write() {
                *w = scanned_files;
            }

            indexing_ref.store(false, Ordering::SeqCst);
        });
    }

    pub fn record_usage(&self, path: &str) {
        let snapshot = if let Ok(mut map) = self.usage.write() {
            *map.entry(path.to_string()).or_insert(0) += 1;
            Some(map.clone())
        } else {
            None
        };
        if let Some(snap) = snapshot {
            std::thread::spawn(move || save_usage_to_disk(&snap));
        }
    }

    pub fn stats(&self) -> IndexStats {
        let apps_count = self.apps.read().map(|v| v.len()).unwrap_or(0);
        let files_count = self.files.read().map(|v| v.len()).unwrap_or(0);
        IndexStats {
            apps_count,
            files_count,
            indexing: self.indexing.load(Ordering::Relaxed),
            arke_available: sys_cmd::find_arke_exe().is_some(),
        }
    }

    pub fn search(&self, raw_query: &str) -> Vec<SearchItem> {
        let q = raw_query.trim();
        if q.is_empty() {
            return Vec::new();
        }

        let mut results: Vec<SearchItem> = Vec::new();

        // 1. Calculator / unit & currency converter
        if let Some(calc_item) = calc::try_evaluate(q) {
            results.push(calc_item);
        }

        // 1b. Explicit Web search (`g <query>`, `yt <query>`) or direct URL / domain
        if let Some(web_item) = match_explicit_web(q) {
            results.push(web_item);
            if q.to_lowercase().starts_with("g ") || q.to_lowercase().starts_with("yt ") {
                return results;
            }
        }

        // 2. System commands (always checked; prioritized when starting with `>`)
        let cmd_matches = sys_cmd::match_commands(q);
        results.extend(cmd_matches);

        if q.starts_with('>') {
            results.sort_by(|a, b| b.score.cmp(&a.score));
            results.truncate(16);
            return results;
        }

        let file_only = q.starts_with('/') || q.starts_with('~');
        let search_term = if file_only {
            q.trim_start_matches(['/', '~']).trim()
        } else {
            q
        };

        if search_term.is_empty() {
            return results;
        }

        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        let pattern = Pattern::parse(search_term, CaseMatching::Ignore, Normalization::Smart);
        let q_lower = search_term.to_lowercase();
        let q_mask = ascii_mask(&q_lower);
        let mut buf = Vec::new();
        let usage_snap = self.usage.read().ok();

        // 3. Search Apps
        if !file_only {
            if let Ok(apps) = self.apps.read() {
                for entry in apps.iter() {
                    if (entry.char_mask & q_mask) != q_mask {
                        continue;
                    }
                    if let Some(mut score) =
                        pattern.score(Utf32Str::new(&entry.name, &mut buf), &mut matcher)
                    {
                        if entry.name_lower == q_lower {
                            score = score.saturating_add(50_000);
                        } else if entry.name_lower.starts_with(&q_lower) {
                            score = score.saturating_add(25_000);
                        }
                        // Apps get a strong priority boost like macOS Spotlight
                        score = score.saturating_add(40_000);
                        if let Some(ref map) = usage_snap {
                            if let Some(&cnt) = map.get(&entry.path) {
                                score = score.saturating_add(cnt.min(50) * 1_500);
                            }
                        }

                        results.push(SearchItem {
                            id: format!("app:{}", entry.path),
                            title: entry.name.clone(),
                            subtitle: entry.parent_short.clone(),
                            path: entry.path.clone(),
                            kind: ItemKind::App,
                            extension: entry.extension.clone(),
                            score,
                            confirm: false,
                            calc_expression: String::new(),
                            calc_result: String::new(),
                        });
                    }
                }
            }
        }

        // 4. Search Folders & Files (fast bitmask pre-filter skips ~98% of non-matching files in ns)
        if let Ok(files) = self.files.read() {
            let mut file_hits: Vec<SearchItem> = Vec::with_capacity(64);
            for entry in files.iter() {
                if (entry.char_mask & q_mask) != q_mask {
                    continue;
                }
                if let Some(mut score) =
                    pattern.score(Utf32Str::new(&entry.name, &mut buf), &mut matcher)
                {
                    if entry.name_lower == q_lower {
                        score = score.saturating_add(30_000);
                    } else if entry.name_lower.starts_with(&q_lower) {
                        score = score.saturating_add(12_000);
                    }
                    if entry.kind == ItemKind::Folder {
                        score = score.saturating_add(5_000);
                    }
                    let depth_penalty = (entry.depth as u32).saturating_mul(250);
                    score = score.saturating_sub(depth_penalty);

                    if let Some(ref map) = usage_snap {
                        if let Some(&cnt) = map.get(&entry.path) {
                            score = score.saturating_add(cnt.min(50) * 1_200);
                        }
                    }

                    file_hits.push(SearchItem {
                        id: format!("file:{}", entry.path),
                        title: entry.name.clone(),
                        subtitle: entry.parent_short.clone(),
                        path: entry.path.clone(),
                        kind: entry.kind.clone(),
                        extension: entry.extension.clone(),
                        score,
                        confirm: false,
                        calc_expression: String::new(),
                        calc_result: String::new(),
                    });
                }
            }
            file_hits.sort_by(|a, b| b.score.cmp(&a.score));
            file_hits.truncate(20);
            results.extend(file_hits);
        }

        results.sort_by(|a, b| b.score.cmp(&a.score));
        results.truncate(30);

        // Fallback: offer Google Search at bottom if few/no local results (just like macOS Spotlight)
        let has_web = results.iter().any(|r| r.kind == ItemKind::Web);
        if !has_web && results.len() < 4 && search_term.len() >= 2 {
            let encoded = url_encode(search_term);
            results.push(SearchItem {
                id: format!("web:google:{}", search_term),
                title: format!("Tìm trên Google: {}", search_term),
                subtitle: format!("https://www.google.com/search?q={}", search_term),
                path: format!("https://www.google.com/search?q={}", encoded),
                kind: ItemKind::Web,
                extension: "google".into(),
                score: 1,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }

        results
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn match_explicit_web(q: &str) -> Option<SearchItem> {
    let low = q.to_lowercase();
    if let Some(rest) = low.strip_prefix("g ") {
        let term = q[2..].trim();
        if !term.is_empty() {
            let url = format!("https://www.google.com/search?q={}", url_encode(term));
            return Some(SearchItem {
                id: format!("web:g:{}", term),
                title: format!("Tìm Google: {}", term),
                subtitle: "Mở tìm kiếm Google trên trình duyệt".into(),
                path: url,
                kind: ItemKind::Web,
                extension: "google".into(),
                score: 950_000,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }
        let _ = rest;
    }
    if low.starts_with("yt ") {
        let term = q[3..].trim();
        if !term.is_empty() {
            let url = format!(
                "https://www.youtube.com/results?search_query={}",
                url_encode(term)
            );
            return Some(SearchItem {
                id: format!("web:yt:{}", term),
                title: format!("Tìm YouTube: {}", term),
                subtitle: "Mở tìm kiếm YouTube trên trình duyệt".into(),
                path: url,
                kind: ItemKind::Web,
                extension: "youtube".into(),
                score: 950_000,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }
    }
    // Direct URL or domain (no spaces)
    if !q.contains(' ') {
        if low.starts_with("http://") || low.starts_with("https://") {
            return Some(SearchItem {
                id: format!("web:url:{}", q),
                title: format!("Mở {}", q),
                subtitle: "Mở liên kết trên trình duyệt mặc định".into(),
                path: q.to_string(),
                kind: ItemKind::Web,
                extension: "web".into(),
                score: 920_000,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }
        if low.starts_with("localhost:") {
            let url = format!("http://{}", q);
            return Some(SearchItem {
                id: format!("web:url:{}", url),
                title: format!("Mở {}", url),
                subtitle: "Mở máy chủ local trên trình duyệt".into(),
                path: url,
                kind: ItemKind::Web,
                extension: "web".into(),
                score: 920_000,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }
        let known_tlds = [
            ".com", ".vn", ".net", ".org", ".io", ".dev", ".app", ".ai", ".edu", ".gov", ".co",
        ];
        if known_tlds
            .iter()
            .any(|tld| low.ends_with(tld) || low.contains(&format!("{}/", tld)))
            && !q.contains('\\')
        {
            let url = format!("https://{}", q);
            return Some(SearchItem {
                id: format!("web:domain:{}", q),
                title: format!("Mở {}", q),
                subtitle: url.clone(),
                path: url,
                kind: ItemKind::Web,
                extension: "web".into(),
                score: 900_000,
                confirm: false,
                calc_expression: String::new(),
                calc_result: String::new(),
            });
        }
    }
    None
}

fn scan_apps() -> Vec<IndexedEntry> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(desktop) = dirs::desktop_dir() {
        roots.push(desktop);
    }
    roots.push(PathBuf::from(r"C:\Users\Public\Desktop"));

    let mut seen_names: HashSet<String> = HashSet::new();
    let mut apps: Vec<IndexedEntry> = Vec::new();

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root).max_depth(5).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !matches!(ext.as_str(), "lnk" | "appref-ms" | "url") {
                continue;
            }
            let stem = match path.file_stem().and_then(|s| s.to_str()) {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => continue,
            };
            let stem_low = stem.to_lowercase();
            // Skip uninstallers / help shortcuts to keep app list clean like Spotlight
            if stem_low.starts_with("uninstall")
                || stem_low.contains("uninstall ")
                || stem_low.starts_with("readme")
            {
                continue;
            }
            if !seen_names.insert(stem_low) {
                continue;
            }

            let name_lower = stem.to_lowercase();
            let char_mask = ascii_mask(&name_lower);
            apps.push(IndexedEntry {
                name: stem,
                name_lower,
                char_mask,
                path: path.to_string_lossy().to_string(),
                parent_short: "Application".to_string(),
                extension: ext,
                kind: ItemKind::App,
                depth: 0,
            });
        }
    }

    // Also index Windows Store / UWP / Windows 11 inbox apps (Terminal, Calculator, Notepad, Paint, Store, etc.)
    if let Ok(output) = Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let parsed: Vec<StartAppEntry> = serde_json::from_str(stdout.trim())
                .or_else(|_| {
                    serde_json::from_str::<StartAppEntry>(stdout.trim()).map(|one| vec![one])
                })
                .unwrap_or_default();

            for item in parsed {
                let (Some(name), Some(app_id)) = (item.name, item.app_id) else {
                    continue;
                };
                let name_trimmed = name.trim().to_string();
                let id_trimmed = app_id.trim().to_string();
                if name_trimmed.is_empty() || id_trimmed.is_empty() {
                    continue;
                }
                let name_low = name_trimmed.to_lowercase();
                if name_low.starts_with("uninstall") || name_low.contains("uninstall ") {
                    continue;
                }
                if !seen_names.insert(name_low) {
                    continue;
                }

                let name_lower = name_trimmed.to_lowercase();
                let char_mask = ascii_mask(&name_lower);
                apps.push(IndexedEntry {
                    name: name_trimmed,
                    name_lower,
                    char_mask,
                    path: format!("uwp:{}", id_trimmed),
                    parent_short: "Windows App".to_string(),
                    extension: "uwp".to_string(),
                    kind: ItemKind::App,
                    depth: 0,
                });
            }
        }
    }

    apps
}

fn should_skip_dir(name: &str) -> bool {
    let low = name.to_lowercase();
    matches!(
        low.as_str(),
        "node_modules"
            | ".git"
            | ".svn"
            | ".hg"
            | "target"
            | "dist"
            | "build"
            | ".next"
            | ".nuxt"
            | "__pycache__"
            | ".venv"
            | "venv"
            | ".cache"
            | ".cargo"
            | ".rustup"
            | "appdata"
            | "$recycle.bin"
            | "system volume information"
            | "windows"
            | "programdata"
            | "program files"
            | "program files (x86)"
            | "msocache"
            | "recovery"
            | "perflogs"
            | ".vs"
            | "obj"
            | "bin"
    )
}

fn scan_user_files() -> Vec<IndexedEntry> {
    let mut roots: Vec<(PathBuf, usize)> = Vec::new();
    let home = dirs::home_dir();

    for opt in [
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
    ] {
        if let Some(p) = opt {
            if p.exists() {
                roots.push((p, 7));
            }
        }
    }

    // Also include top-level project folders on D:\ or E:\ if present (shallow depth)
    for drive in ["D:\\", "E:\\"] {
        let dp = PathBuf::from(drive);
        if dp.exists() {
            roots.push((dp, 5));
        }
    }

    let home_str = home
        .as_ref()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<IndexedEntry> = Vec::with_capacity(16_384);

    for (root, max_depth) in roots {
        let walker = WalkDir::new(&root)
            .parallelism(jwalk::Parallelism::RayonNewPool(2))
            .max_depth(max_depth)
            .skip_hidden(true)
            .process_read_dir(|_depth, _path, _state, children| {
                children.retain(|res| match res {
                    Ok(entry) => {
                        if entry.file_type.is_dir() {
                            if let Some(name) = entry.file_name.to_str() {
                                return !should_skip_dir(name);
                            }
                        }
                        true
                    }
                    Err(_) => false,
                });
            });

        for entry in walker.into_iter().flatten() {
            if out.len() >= MAX_FILES {
                return out;
            }
            if entry.depth == 0 {
                continue;
            }
            let path = entry.path();
            let path_str = path.to_string_lossy().to_string();
            if !seen.insert(path_str.to_lowercase()) {
                continue;
            }

            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => continue,
            };

            let is_dir = entry.file_type().is_dir();
            let extension = if is_dir {
                "folder".to_string()
            } else {
                path.extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase()
            };

            // Skip .lnk files already covered in apps
            if !is_dir && extension == "lnk" {
                continue;
            }

            let parent_short = shorten_parent(&path, &home_str);
            let name_lower = name.to_lowercase();
            let char_mask = ascii_mask(&name_lower);

            out.push(IndexedEntry {
                name,
                name_lower,
                char_mask,
                path: path_str,
                parent_short,
                extension,
                kind: if is_dir {
                    ItemKind::Folder
                } else {
                    ItemKind::File
                },
                depth: entry.depth as u16,
            });
        }
    }

    out
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct CachedApp {
    name: String,
    path: String,
    parent_short: String,
    extension: String,
}

fn apps_cache_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Lumina").join("apps_cache.json"))
}

fn load_apps_cache() -> Vec<IndexedEntry> {
    let Some(path) = apps_cache_path() else {
        return Vec::new();
    };
    let list: Vec<CachedApp> = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.into_iter()
        .map(|a| {
            let name_lower = a.name.to_lowercase();
            let char_mask = ascii_mask(&name_lower);
            IndexedEntry {
                name: a.name,
                name_lower,
                char_mask,
                path: a.path,
                parent_short: a.parent_short,
                extension: a.extension,
                kind: ItemKind::App,
                depth: 0,
            }
        })
        .collect()
}

fn save_apps_cache(apps: &[IndexedEntry]) {
    let Some(path) = apps_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let slim: Vec<CachedApp> = apps
        .iter()
        .map(|a| CachedApp {
            name: a.name.clone(),
            path: a.path.clone(),
            parent_short: a.parent_short.clone(),
            extension: a.extension.clone(),
        })
        .collect();
    if let Ok(json) = serde_json::to_string(&slim) {
        let _ = fs::write(path, json);
    }
}

fn usage_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Lumina").join("usage.json"))
}

fn load_usage_from_disk() -> HashMap<String, u32> {
    let Some(path) = usage_file_path() else {
        return HashMap::new();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_usage_to_disk(map: &HashMap<String, u32>) {
    let Some(path) = usage_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = fs::write(path, json);
    }
}

fn shorten_parent(path: &Path, home_str: &str) -> String {
    let parent = match path.parent() {
        Some(p) => p.to_string_lossy().to_string(),
        None => return String::new(),
    };
    if !home_str.is_empty() && parent.to_lowercase().starts_with(&home_str.to_lowercase()) {
        let rest = &parent[home_str.len()..];
        return format!("~{}", rest);
    }
    parent
}
