use crate::models::{FolderChild, PreviewData};
use base64::Engine;
use chrono::{DateTime, Local};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024; // 4 MB
const MAX_TEXT_BYTES: usize = 8 * 1024; // 8 KB

pub fn build_preview(path_str: &str, kind: &str) -> PreviewData {
    let path = Path::new(path_str);
    let title = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path_str)
        .to_string();

    if kind == "command" || kind == "calculator" || kind == "web" {
        return PreviewData {
            preview_type: "meta".into(),
            title,
            path: path_str.into(),
            size_text: String::new(),
            modified_text: String::new(),
            file_type: kind.into(),
            content: String::new(),
            children: Vec::new(),
            child_count: 0,
        };
    }

    if let Some(app_id) = path_str.strip_prefix("uwp:") {
        return PreviewData {
            preview_type: "meta".into(),
            title: app_id.to_string(),
            path: format!("shell:AppsFolder\\{}", app_id),
            size_text: "Windows App".into(),
            modified_text: "—".into(),
            file_type: "Ứng dụng Windows (Store / UWP)".into(),
            content: String::new(),
            children: Vec::new(),
            child_count: 0,
        };
    }

    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => {
            return PreviewData {
                preview_type: "error".into(),
                title,
                path: path_str.into(),
                size_text: "—".into(),
                modified_text: "—".into(),
                file_type: "Unavailable".into(),
                content: "Không thể đọc thông tin tệp.".into(),
                children: Vec::new(),
                child_count: 0,
            };
        }
    };

    let modified_text = meta
        .modified()
        .ok()
        .map(|t| {
            let dt: DateTime<Local> = t.into();
            dt.format("%d/%m/%Y %H:%M").to_string()
        })
        .unwrap_or_else(|| "—".into());

    if meta.is_dir() {
        let mut children: Vec<FolderChild> = Vec::new();
        let mut total = 0usize;
        if let Ok(rd) = fs::read_dir(path) {
            let mut entries: Vec<FolderChild> = Vec::new();
            for item in rd.flatten() {
                total += 1;
                if entries.len() < 80 {
                    let is_dir = item.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                    let name = item.file_name().to_string_lossy().to_string();
                    entries.push(FolderChild { name, is_dir });
                }
            }
            entries.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            entries.truncate(18);
            children = entries;
        }

        return PreviewData {
            preview_type: "folder".into(),
            title,
            path: path_str.into(),
            size_text: format!("{} mục", total),
            modified_text,
            file_type: "Thư mục".into(),
            content: String::new(),
            children,
            child_count: total,
        };
    }

    let size = meta.len();
    let size_text = format_bytes(size);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    // Image preview
    if let Some(mime) = image_mime(&ext) {
        if size <= MAX_IMAGE_BYTES {
            if let Ok(bytes) = fs::read(path) {
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                return PreviewData {
                    preview_type: "image".into(),
                    title,
                    path: path_str.into(),
                    size_text,
                    modified_text,
                    file_type: format!("Ảnh {}", ext.to_uppercase()),
                    content: format!("data:{};base64,{}", mime, b64),
                    children: Vec::new(),
                    child_count: 0,
                };
            }
        }
    }

    // Text / Code preview
    if is_text_ext(&ext) {
        if let Ok(mut f) = File::open(path) {
            let mut buf = vec![0u8; MAX_TEXT_BYTES.min(size as usize)];
            if let Ok(n) = f.read(&mut buf) {
                buf.truncate(n);
                let text = String::from_utf8_lossy(&buf).to_string();
                let suffix = if size as usize > MAX_TEXT_BYTES {
                    "\n… (đã rút gọn)"
                } else {
                    ""
                };
                return PreviewData {
                    preview_type: "text".into(),
                    title,
                    path: path_str.into(),
                    size_text,
                    modified_text,
                    file_type: if ext.is_empty() {
                        "Văn bản".into()
                    } else {
                        format!("Tệp .{}", ext.to_uppercase())
                    },
                    content: format!("{}{}", text, suffix),
                    children: Vec::new(),
                    child_count: 0,
                };
            }
        }
    }

    let file_type = match ext.as_str() {
        "lnk" | "appref-ms" | "exe" => "Ứng dụng".into(),
        "pdf" => "Tài liệu PDF".into(),
        "doc" | "docx" => "Tài liệu Word".into(),
        "xls" | "xlsx" => "Bảng tính Excel".into(),
        "ppt" | "pptx" => "Trình chiếu PowerPoint".into(),
        "zip" | "rar" | "7z" | "tar" | "gz" => "Tệp nén".into(),
        "mp4" | "mkv" | "mov" | "avi" | "webm" => "Video".into(),
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => "Âm thanh".into(),
        "" => "Tệp".into(),
        _ => format!("Tệp .{}", ext.to_uppercase()),
    };

    PreviewData {
        preview_type: "meta".into(),
        title,
        path: path_str.into(),
        size_text,
        modified_text,
        file_type,
        content: String::new(),
        children: Vec::new(),
        child_count: 0,
    }
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        "ico" => Some("image/x-icon"),
        _ => None,
    }
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "js"
            | "jsx"
            | "ts"
            | "tsx"
            | "py"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "xml"
            | "csv"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "sh"
            | "bat"
            | "cmd"
            | "ps1"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "java"
            | "go"
            | "sql"
            | "php"
            | "rb"
            | "lua"
            | "gitignore"
    )
}

fn format_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let bf = b as f64;
    if bf >= GB {
        format!("{:.2} GB", bf / GB)
    } else if bf >= MB {
        format!("{:.1} MB", bf / MB)
    } else if bf >= KB {
        format!("{:.1} KB", bf / KB)
    } else {
        format!("{} B", b)
    }
}
