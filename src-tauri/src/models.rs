use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Calculator,
    Command,
    App,
    Folder,
    File,
    Web,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub path: String,
    pub kind: ItemKind,
    pub extension: String,
    pub score: u32,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub calc_expression: String,
    #[serde(default)]
    pub calc_result: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderChild {
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewData {
    pub preview_type: String, // "image" | "text" | "folder" | "meta" | "error"
    pub title: String,
    pub path: String,
    pub size_text: String,
    pub modified_text: String,
    pub file_type: String,
    pub content: String, // base64 data URI for image, text snippet for text
    pub children: Vec<FolderChild>,
    pub child_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    pub apps_count: usize,
    pub files_count: usize,
    pub indexing: bool,
    pub arke_available: bool,
}
