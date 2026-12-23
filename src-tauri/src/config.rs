use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_theme")]
    pub theme: String, // "dark" | "light"
    #[serde(default)]
    pub win_key_enabled: bool,
    #[serde(default = "default_domain")]
    pub translate_domain: String, // "it" | "general" | "academic" | "business"
    #[serde(default = "default_selection_trigger")]
    pub selection_trigger: String, // "alt_drag" | "ctrl_drag" | "double_ctrl_c" | "off"
    #[serde(default = "default_ai_provider")]
    pub ai_provider: String, // "none" | "gemini" | "groq" | "openrouter"
    #[serde(default)]
    pub ai_api_key: String, // Gemini (or primary) API key
    #[serde(default)]
    pub groq_api_key: String, // Optional Groq API key for ultra-fast ~300ms translation
    #[serde(default)]
    pub openrouter_api_key: String, // Optional OpenRouter API key (sk-or-...)
    #[serde(default = "default_ai_model")]
    pub ai_model: String,
    #[serde(default)]
    pub spotlight_pos: Option<(i32, i32)>,
    #[serde(default)]
    pub reverse_pos: Option<(i32, i32)>,
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_domain() -> String {
    "it".to_string()
}

fn default_selection_trigger() -> String {
    "alt_drag".to_string()
}

fn default_ai_provider() -> String {
    "none".to_string()
}

fn default_ai_model() -> String {
    "gemini-2.5-flash-lite".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            win_key_enabled: false,
            translate_domain: default_domain(),
            selection_trigger: default_selection_trigger(),
            ai_provider: default_ai_provider(),
            ai_api_key: String::new(),
            groq_api_key: String::new(),
            openrouter_api_key: String::new(),
            ai_model: default_ai_model(),
            spotlight_pos: None,
            reverse_pos: None,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Lumin").join("config.json"))
}

fn legacy_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Lumina").join("config.json"))
}

pub fn load_config() -> AppConfig {
    let Some(path) = config_path() else {
        return AppConfig::default();
    };
    // Auto-migrate legacy Lumina config once so existing users keep their API keys
    if !path.exists() {
        if let Some(legacy) = legacy_config_path() {
            if legacy.exists() {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::copy(&legacy, &path);
            }
        }
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}
