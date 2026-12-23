use crate::config::AppConfig;
use crate::glossary;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock, RwLock};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosEntry {
    pub pos: String,
    pub terms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastTranslateResult {
    pub query: String,
    pub source_lang: String,
    pub target_lang: String,
    pub translated: String,
    pub nuance: String,
    pub phonetic_us: String,
    pub phonetic_uk: String,
    pub audio_us: String,
    pub audio_uk: String,
    pub pos_entries: Vec<PosEntry>,
    pub from_glossary: bool,
    pub is_single_word: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToneOption {
    pub label: String,
    pub tag: String,
    pub text: String,
    #[serde(default)]
    pub romanization: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReverseTranslateResult {
    pub query: String,
    pub options: Vec<ToneOption>,
    pub provider: String,
    pub daily_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepAiResult {
    pub query: String,
    pub translated: String,
    pub nuance: String,
    pub examples: Vec<(String, String)>,
    pub provider: String,
    pub daily_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WritingToolResult {
    pub action: String,
    pub result: String,
    pub provider: String,
    pub daily_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DailyUsage {
    date: String,
    count: u32,
}

pub struct TranslatorState {
    fast_cache: Arc<RwLock<HashMap<String, FastTranslateResult>>>,
    reverse_cache: Arc<RwLock<HashMap<String, ReverseTranslateResult>>>,
    usage: Arc<RwLock<DailyUsage>>,
}

impl TranslatorState {
    pub fn new() -> Self {
        let loaded = load_cache_from_disk();
        let usage = load_daily_usage();
        Self {
            fast_cache: Arc::new(RwLock::new(loaded)),
            reverse_cache: Arc::new(RwLock::new(HashMap::new())),
            usage: Arc::new(RwLock::new(usage)),
        }
    }

    fn bump_daily_usage(&self) -> u32 {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let count = if let Ok(mut w) = self.usage.write() {
            if w.date != today {
                w.date = today;
                w.count = 1;
            } else {
                w.count += 1;
            }
            let snap = w.clone();
            std::thread::spawn(move || save_daily_usage(&snap));
            w.count
        } else {
            0
        };
        count
    }

    pub fn current_daily_usage(&self) -> u32 {
        let today = Local::now().format("%Y-%m-%d").to_string();
        if let Ok(r) = self.usage.read() {
            if r.date == today {
                return r.count;
            }
        }
        0
    }

    pub fn fast_translate(
        &self,
        raw_text: &str,
        domain: &str,
        override_target: Option<&str>,
    ) -> Result<FastTranslateResult, String> {
        let text = raw_text.trim();
        if text.is_empty() {
            return Err("Empty text".into());
        }

        let is_ru = looks_russian(text);
        let is_vi = !is_ru && looks_vietnamese(text);
        let (sl, tl) = if let Some(t) = override_target {
            let src = if is_ru {
                "ru"
            } else if is_vi {
                "vi"
            } else {
                "auto"
            };
            (src.to_string(), t.to_string())
        } else if is_ru {
            ("ru".to_string(), "vi".to_string())
        } else if is_vi {
            ("vi".to_string(), "en".to_string())
        } else {
            ("en".to_string(), "vi".to_string())
        };

        let cache_key = format!("{}|{}|{}|{}", text.to_lowercase(), sl, tl, domain);
        if let Ok(r) = self.fast_cache.read() {
            if let Some(hit) = r.get(&cache_key) {
                return Ok(hit.clone());
            }
        }

        let word_count = text.split_whitespace().count();
        let is_single = word_count <= 3
            && !text.ends_with('.')
            && !text.ends_with('?')
            && !text.ends_with('!');

        let glossary_hit = if is_single && tl == "vi" {
            glossary::lookup(text, domain)
        } else {
            None
        };

        // Run Google GTX and (for single English words) Free Dictionary in parallel
        let text_owned = text.to_string();
        let sl_clone = sl.clone();
        let tl_clone = tl.clone();
        let gtx_handle = std::thread::spawn(move || fetch_google_gtx(&text_owned, &sl_clone, &tl_clone));

        let dict_handle = if is_single && word_count == 1 && sl == "en" {
            let w = text.to_string();
            Some(std::thread::spawn(move || fetch_free_dictionary(&w)))
        } else {
            None
        };

        let gtx = gtx_handle.join().ok().and_then(|r| r.ok());
        let dict = dict_handle.and_then(|h| h.join().ok().flatten());

        let (mut translated, gtx_phonetic, pos_entries) = match gtx {
            Some(g) => (g.translated, g.phonetic, g.pos_entries),
            None => {
                if let Some(ref gh) = glossary_hit {
                    (gh.meaning_vi.to_string(), String::new(), Vec::new())
                } else {
                    return Err("Không kết nối được dịch vụ dịch (kiểm tra mạng)".into());
                }
            }
        };

        let mut nuance = String::new();
        let mut from_glossary = false;
        if let Some(gh) = glossary_hit {
            translated = gh.meaning_vi.to_string();
            nuance = gh.nuance_vi.to_string();
            from_glossary = true;
        }

        let (phonetic_us, phonetic_uk, audio_us, audio_uk) = if let Some(d) = dict {
            (d.phonetic_us, d.phonetic_uk, d.audio_us, d.audio_uk)
        } else {
            (gtx_phonetic, String::new(), String::new(), String::new())
        };

        let res = FastTranslateResult {
            query: text.to_string(),
            source_lang: sl,
            target_lang: tl,
            translated,
            nuance,
            phonetic_us,
            phonetic_uk,
            audio_us,
            audio_uk,
            pos_entries,
            from_glossary,
            is_single_word: is_single,
        };

        if let Ok(mut w) = self.fast_cache.write() {
            if w.len() > 500 {
                w.clear();
            }
            w.insert(cache_key, res.clone());
            let snap = w.clone();
            std::thread::spawn(move || save_cache_to_disk(&snap));
        }

        Ok(res)
    }

    pub fn reverse_translate_ai(
        &self,
        raw_text: &str,
        target_lang: &str,
        cfg: &AppConfig,
    ) -> Result<ReverseTranslateResult, String> {
        let text = raw_text.trim();
        if text.is_empty() {
            return Err("Empty text".into());
        }

        let tl = if target_lang == "ru" { "ru" } else { "en" };
        let rev_key = format!(
            "{}|{}|{}|{}",
            text.to_lowercase(),
            tl,
            cfg.ai_provider,
            cfg.ai_model
        );
        if let Ok(r) = self.reverse_cache.read() {
            if let Some(hit) = r.get(&rev_key) {
                return Ok(hit.clone());
            }
        }

        // Route automatically based on selected model / available key
        let has_key = resolve_provider_and_key(cfg).is_some();
        let mut ai_err_note = String::new();
        if has_key {
            let system = if tl == "ru" {
                "Translate Vietnamese into 3 natural Russian versions with Latin transliteration. Reply ONLY valid compact JSON: {\"casual\":\"informal Russian using ты\",\"casual_rom\":\"Latin transliteration\",\"professional\":\"polite formal Russian using вы\",\"professional_rom\":\"Latin transliteration\",\"concise\":\"short natural Russian\",\"concise_rom\":\"Latin transliteration\"}."
            } else {
                "Translate Vietnamese to 3 natural English tones. Reply ONLY valid compact JSON: {\"casual\":\"...\",\"professional\":\"...\",\"concise\":\"...\"}."
            };
            let user = text;
            match call_ai_json(cfg, system, user) {
                Ok((raw, provider_label)) => match extract_json_value(&raw) {
                    Ok(v) => {
                        let mut opts = Vec::new();
                        if let Some(s) = v.get("casual").and_then(|x| x.as_str()) {
                            opts.push(ToneOption {
                                label: if tl == "ru" { "Thân mật (Ты)".into() } else { "Tự nhiên".into() },
                                tag: "Casual".into(),
                                text: s.trim().to_string(),
                                romanization: v
                                    .get("casual_rom")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                            });
                        }
                        if let Some(s) = v.get("professional").and_then(|x| x.as_str()) {
                            opts.push(ToneOption {
                                label: if tl == "ru" { "Lịch sự (Вы)".into() } else { "Chuyên nghiệp".into() },
                                tag: if tl == "ru" { "Formal".into() } else { "Professional".into() },
                                text: s.trim().to_string(),
                                romanization: v
                                    .get("professional_rom")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                            });
                        }
                        if let Some(s) = v.get("concise").and_then(|x| x.as_str()) {
                            opts.push(ToneOption {
                                label: "Ngắn gọn".into(),
                                tag: "Concise".into(),
                                text: s.trim().to_string(),
                                romanization: v
                                    .get("concise_rom")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                            });
                        }
                        if !opts.is_empty() {
                            let daily_count = self.bump_daily_usage();
                            let res = ReverseTranslateResult {
                                query: text.to_string(),
                                options: opts,
                                provider: provider_label,
                                daily_count,
                            };
                            if let Ok(mut w) = self.reverse_cache.write() {
                                if w.len() > 200 {
                                    w.clear();
                                }
                                w.insert(rev_key, res.clone());
                            }
                            return Ok(res);
                        }
                        ai_err_note = "AI trả về rỗng".into();
                    }
                    Err(_) => ai_err_note = "AI JSON không hợp lệ".into(),
                },
                Err(e) => ai_err_note = e,
            }
        }

        // Zero-key or transient error fallback via Google GTX (VI -> EN / RU)
        let fast = fetch_google_gtx(text, "vi", tl)?;
        let provider_msg = if ai_err_note.is_empty() {
            "Google GTX (thêm AI key để có 3 giọng văn)".into()
        } else {
            format!("Google GTX · AI tạm lỗi ({})", ai_err_note)
        };
        Ok(ReverseTranslateResult {
            query: text.to_string(),
            options: vec![ToneOption {
                label: "Bản dịch nhanh".into(),
                tag: "GTX".into(),
                text: fast.translated,
                romanization: if tl == "ru" { fast.phonetic } else { String::new() },
            }],
            provider: provider_msg,
            daily_count: self.current_daily_usage(),
        })
    }

    pub fn deep_ai_translate(
        &self,
        raw_text: &str,
        cfg: &AppConfig,
    ) -> Result<DeepAiResult, String> {
        let text = raw_text.trim();
        if text.is_empty() {
            return Err("Empty text".into());
        }
        if resolve_provider_and_key(cfg).is_none() {
            return Err("Chưa cấu hình AI API Key (mở config.json để thêm Gemini/Groq key)".into());
        }
        let domain_label = match cfg.translate_domain.as_str() {
            "it" => "Công nghệ thông tin & Lập trình",
            "academic" => "Học thuật / IELTS",
            "business" => "Kinh doanh & Tài chính",
            _ => "Tiếng Anh tổng quát",
        };
        let src_lang_desc = if looks_russian(text) {
            "Nga-Việt"
        } else {
            "Anh-Việt"
        };
        let system = format!(
            "Bạn là chuyên gia dịch {} lĩnh vực {}. Trả về DUY NHẤT JSON hợp lệ: {{\"translated\":\"bản dịch tự nhiên chuẩn chuyên ngành\",\"nuance\":\"giải thích ngắn 1-2 câu về sắc thái/cách dùng\",\"examples\":[[\"Example sentence in source language\",\"Bản dịch tiếng Việt\"]]}}.",
            src_lang_desc, domain_label
        );
        let user = format!("Dịch và giải thích: \"{}\"", text);
        let (raw, provider) = call_ai_json(cfg, &system, &user)?;
        let daily_count = self.bump_daily_usage();
        let v = extract_json_value(&raw)?;
        let translated = v
            .get("translated")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let nuance = v
            .get("nuance")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut examples = Vec::new();
        if let Some(arr) = v.get("examples").and_then(|x| x.as_array()) {
            for pair in arr.iter().take(2) {
                if let Some(p) = pair.as_array() {
                    if p.len() >= 2 {
                        if let (Some(e), Some(vi)) = (p[0].as_str(), p[1].as_str()) {
                            examples.push((e.to_string(), vi.to_string()));
                        }
                    }
                }
            }
        }
        Ok(DeepAiResult {
            query: text.to_string(),
            translated,
            nuance,
            examples,
            provider,
            daily_count,
        })
    }

    pub fn writing_tool_ai(
        &self,
        raw_text: &str,
        action: &str,
        cfg: &AppConfig,
    ) -> Result<WritingToolResult, String> {
        let text = raw_text.trim();
        if text.is_empty() {
            return Err("Chưa có văn bản để xử lý".into());
        }
        if resolve_provider_and_key(cfg).is_none() {
            return Err("Chưa cấu hình AI API Key (mở Cài đặt để thêm Groq hoặc Gemini key)".into());
        }

        let instruction = match action {
            "grammar" => "Fix all grammar, spelling, and phrasing errors while preserving the original language, meaning, and tone. Reply ONLY valid JSON: {\"result\":\"corrected text\"}.",
            "professional" => "Rewrite the text to sound polite, clear, and professional (keep the same language as input). Reply ONLY valid JSON: {\"result\":\"rewritten text\"}.",
            "concise" => "Rewrite the text to be much more concise, clear, and punchy while keeping all key points (keep the same language as input). Reply ONLY valid JSON: {\"result\":\"concise text\"}.",
            "summarize" => "Summarize the text into 2-3 short, clear bullet points starting with '- ' (keep the same language as input). Reply ONLY valid JSON: {\"result\":\"summary text\"}.",
            _ => "Improve clarity and flow of this text while keeping the same language. Reply ONLY valid JSON: {\"result\":\"improved text\"}.",
        };

        let (raw, provider) = call_ai_json(cfg, instruction, text)?;
        let daily_count = self.bump_daily_usage();
        let v = extract_json_value(&raw)?;
        let result = v
            .get("result")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if result.is_empty() {
            return Err("AI không trả về nội dung".into());
        }

        Ok(WritingToolResult {
            action: action.to_string(),
            result,
            provider,
            daily_count,
        })
    }
}

pub fn looks_russian(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

pub fn looks_vietnamese(s: &str) -> bool {
    const VI_CHARS: &str = "ăâđêôơưĂÂĐÊÔƠƯáàảãạấầẩẫậắằẳẵặéèẻẽẹếềểễệíìỉĩịóòỏõọốồổỗộớờởỡợúùủũụứừửữựýỳỷỹỵ";
    s.chars().any(|c| VI_CHARS.contains(c))
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

struct GtxOut {
    translated: String,
    phonetic: String,
    pos_entries: Vec<PosEntry>,
}

fn fetch_google_gtx(text: &str, sl: &str, tl: &str) -> Result<GtxOut, String> {
    // Primary: translate.googleapis.com (GTX)
    let path = format!(
        "/translate_a/single?client=gtx&sl={}&tl={}&dt=t&dt=bd&dt=rm&q={}",
        sl,
        tl,
        url_encode(text)
    );
    if let Ok(body) = winhttp_request("GET", "translate.googleapis.com", &path, None, None) {
        if let Ok(parsed) = parse_gtx_json(&body) {
            if !parsed.translated.is_empty() {
                return Ok(parsed);
            }
        }
    }

    // Fallback 1: clients5.google.com (Chrome extension endpoint)
    let path2 = format!(
        "/translate_a/t?client=dict-chrome-ex&sl={}&tl={}&q={}",
        sl,
        tl,
        url_encode(text)
    );
    if let Ok(body) = winhttp_request("GET", "clients5.google.com", &path2, None, None) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            let txt = v
                .as_array()
                .and_then(|a| a.first())
                .and_then(|x| x.as_str().or_else(|| x.as_array()?.first()?.as_str()))
                .unwrap_or("")
                .trim()
                .to_string();
            if !txt.is_empty() {
                return Ok(GtxOut {
                    translated: txt,
                    phonetic: String::new(),
                    pos_entries: Vec::new(),
                });
            }
        }
    }

    // Fallback 2: MyMemory free translation API
    let src_mm = if sl == "auto" { "en" } else { sl };
    let mm_path = format!(
        "/get?q={}&langpair={}|{}",
        url_encode(text),
        src_mm,
        tl
    );
    if let Ok(body) = winhttp_request("GET", "api.mymemory.translated.net", &mm_path, None, None) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(txt) = v["responseData"]["translatedText"].as_str() {
                let clean = txt.trim().to_string();
                if !clean.is_empty() {
                    return Ok(GtxOut {
                        translated: clean,
                        phonetic: String::new(),
                        pos_entries: Vec::new(),
                    });
                }
            }
        }
    }

    Err("Dịch vụ dịch tạm bận (429), thử lại sau vài giây".into())
}

fn parse_gtx_json(body: &str) -> Result<GtxOut, String> {
    let data: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid GTX JSON: {}", e))?;

    let mut translated = String::new();
    let mut phonetic = String::new();
    if let Some(arr) = data.get(0).and_then(|v| v.as_array()) {
        for part in arr {
            if let Some(t) = part.get(0).and_then(|v| v.as_str()) {
                translated.push_str(t);
            }
            if phonetic.is_empty() {
                if let Some(ph) = part.get(3).and_then(|v| v.as_str()) {
                    phonetic = ph.to_string();
                }
            }
        }
    }

    let mut pos_entries = Vec::new();
    if let Some(dict_arr) = data.get(1).and_then(|v| v.as_array()) {
        for item in dict_arr.iter().take(4) {
            if let (Some(pos), Some(terms)) = (
                item.get(0).and_then(|v| v.as_str()),
                item.get(1).and_then(|v| v.as_array()),
            ) {
                let list: Vec<String> = terms
                    .iter()
                    .filter_map(|t| t.as_str().map(|s| s.to_string()))
                    .take(5)
                    .collect();
                if !list.is_empty() {
                    pos_entries.push(PosEntry {
                        pos: pos.to_string(),
                        terms: list,
                    });
                }
            }
        }
    }

    Ok(GtxOut {
        translated: translated.trim().to_string(),
        phonetic,
        pos_entries,
    })
}

struct DictOut {
    phonetic_us: String,
    phonetic_uk: String,
    audio_us: String,
    audio_uk: String,
}

fn fetch_free_dictionary(word: &str) -> Option<DictOut> {
    let clean: String = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == '-')
        .collect::<String>()
        .to_lowercase();
    if clean.is_empty() {
        return None;
    }
    let path = format!("/api/v2/entries/en/{}", url_encode(&clean));
    let body = winhttp_request("GET", "api.dictionaryapi.dev", &path, None, None).ok()?;
    let data: serde_json::Value = serde_json::from_str(&body).ok()?;
    let entry = data.as_array()?.first()?;

    let mut fallback_ph = entry
        .get("phonetic")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut ph_us = String::new();
    let mut ph_uk = String::new();
    let mut au_us = String::new();
    let mut au_uk = String::new();

    if let Some(phonetics) = entry.get("phonetics").and_then(|v| v.as_array()) {
        for p in phonetics {
            let txt = p.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let aud = p.get("audio").and_then(|v| v.as_str()).unwrap_or("");
            if !txt.is_empty() && fallback_ph.is_empty() {
                fallback_ph = txt.to_string();
            }
            if !aud.is_empty() {
                if aud.contains("-us") || aud.contains("_us") {
                    au_us = aud.to_string();
                    if !txt.is_empty() {
                        ph_us = txt.to_string();
                    }
                } else if aud.contains("-uk") || aud.contains("_gb") || aud.contains("-gb") {
                    au_uk = aud.to_string();
                    if !txt.is_empty() {
                        ph_uk = txt.to_string();
                    }
                } else if au_us.is_empty() {
                    au_us = aud.to_string();
                }
            }
        }
    }

    Some(DictOut {
        phonetic_us: if ph_us.is_empty() { fallback_ph.clone() } else { ph_us },
        phonetic_uk: if ph_uk.is_empty() { fallback_ph } else { ph_uk },
        audio_us: au_us.clone(),
        audio_uk: if au_uk.is_empty() { au_us } else { au_uk },
    })
}

pub fn list_gemini_text_models(api_key: &str) -> Vec<String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Vec::new();
    }
    let path = format!("/v1beta/models?key={}", url_encode(key));
    let Ok(body) = winhttp_request("GET", "generativelanguage.googleapis.com", &path, None, None)
    else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(arr) = v.get("models").and_then(|m| m.as_array()) {
        for item in arr {
            let supports_gen = item
                .get("supportedGenerationMethods")
                .and_then(|s| s.as_array())
                .map(|a| a.iter().any(|x| x.as_str() == Some("generateContent")))
                .unwrap_or(false);
            if !supports_gen {
                continue;
            }
            if let Some(name) = item.get("name").and_then(|n| n.as_str()) {
                let short = name.strip_prefix("models/").unwrap_or(name);
                let low = short.to_lowercase();
                // Keep only text/chat models suitable for fast translation
                if low.contains("tts")
                    || low.contains("image")
                    || low.contains("banana")
                    || low.contains("lyria")
                    || low.contains("transcribe")
                    || low.contains("robotics")
                    || low.contains("computer-use")
                    || low.contains("antigravity")
                    || low.contains("customtools")
                {
                    continue;
                }
                out.push(short.to_string());
            }
        }
    }
    out
}

fn detect_key_provider(key: &str) -> Option<&'static str> {
    let k = key.trim();
    if k.starts_with("gsk_") {
        Some("groq")
    } else if k.starts_with("sk-or-") {
        Some("openrouter")
    } else if k.starts_with("AIza") || k.starts_with("AQ.") {
        Some("gemini")
    } else {
        None
    }
}

fn find_key_for_provider(cfg: &AppConfig, target: &str) -> Option<String> {
    // 1. Direct dedicated slot first
    match target {
        "groq" if !cfg.groq_api_key.trim().is_empty() && detect_key_provider(&cfg.groq_api_key) != Some("openrouter") => {
            return Some(cfg.groq_api_key.trim().to_string());
        }
        "openrouter" if !cfg.openrouter_api_key.trim().is_empty() => {
            return Some(cfg.openrouter_api_key.trim().to_string());
        }
        "gemini" if !cfg.ai_api_key.trim().is_empty() && detect_key_provider(&cfg.ai_api_key) != Some("openrouter") && detect_key_provider(&cfg.ai_api_key) != Some("groq") => {
            return Some(cfg.ai_api_key.trim().to_string());
        }
        _ => {}
    }
    // 2. Smart auto-detect across all key fields (in case user pasted a key into another box)
    for k in [&cfg.groq_api_key, &cfg.openrouter_api_key, &cfg.ai_api_key] {
        let trimmed = k.trim();
        if !trimmed.is_empty() && detect_key_provider(trimmed) == Some(target) {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn resolve_provider_and_key(cfg: &AppConfig) -> Option<(&'static str, String, String)> {
    let model = cfg.ai_model.trim();
    let is_or_model = model.starts_with("openrouter:");
    let is_groq_model = model.starts_with("groq:")
        || (!is_or_model && (model.starts_with("openai/") || model.starts_with("qwen/") || model.starts_with("llama-")));
    let clean_model = model
        .strip_prefix("openrouter:")
        .or_else(|| model.strip_prefix("groq:"))
        .unwrap_or(model)
        .to_string();

    if is_or_model {
        if let Some(k) = find_key_for_provider(cfg, "openrouter") {
            return Some(("openrouter", k, clean_model));
        }
    }

    if is_groq_model {
        if let Some(k) = find_key_for_provider(cfg, "groq") {
            return Some(("groq", k, clean_model));
        }
    }

    if !is_or_model && !is_groq_model && !clean_model.is_empty() {
        if let Some(k) = find_key_for_provider(cfg, "gemini") {
            return Some(("gemini", k, clean_model));
        }
    }

    // Fallback order across any available valid key
    if let Some(k) = find_key_for_provider(cfg, "groq") {
        return Some(("groq", k, "qwen/qwen3.8-27b".into()));
    }
    if let Some(k) = find_key_for_provider(cfg, "openrouter") {
        return Some(("openrouter", k, "openrouter/auto".into()));
    }
    if let Some(k) = find_key_for_provider(cfg, "gemini") {
        return Some(("gemini", k, "gemini-3.5-flash-lite".into()));
    }

    None
}

pub fn list_openrouter_text_models(api_key: &str) -> Vec<String> {
    if api_key.trim().is_empty() {
        return Vec::new();
    }
    vec![
        "openrouter:openrouter/auto".into(),
        "openrouter:google/gemini-2.5-flash".into(),
        "openrouter:openai/gpt-4o-mini".into(),
        "openrouter:anthropic/claude-3.5-haiku".into(),
        "openrouter:deepseek/deepseek-chat-v3-0324:free".into(),
        "openrouter:meta-llama/llama-3.3-70b-instruct:free".into(),
    ]
}

pub fn list_groq_text_models(api_key: &str) -> Vec<String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Vec::new();
    }
    let Ok(body) = winhttp_request("GET", "api.groq.com", "/openai/v1/models", Some(key), None)
    else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|x| x.as_str()) {
                let low = id.to_lowercase();
                if low.contains("whisper")
                    || low.contains("orpheus")
                    || low.contains("guard")
                    || low.contains("safeguard")
                    || low.contains("allam")
                {
                    continue;
                }
                out.push(format!("groq:{}", id));
            }
        }
    }
    out
}

fn call_ai_json(cfg: &AppConfig, system: &str, user: &str) -> Result<(String, String), String> {
    let Some((provider, key, selected_model)) = resolve_provider_and_key(cfg) else {
        return Err("AI provider not configured".into());
    };
    match provider {
        "gemini" => {
            let model = if selected_model.is_empty() {
                "gemini-3.5-flash-lite"
            } else {
                selected_model.as_str()
            };
            let path = format!(
                "/v1beta/models/{}:generateContent?key={}",
                model,
                url_encode(&key)
            );
            let payload = serde_json::json!({
                "systemInstruction": { "parts": [{ "text": system }] },
                "contents": [{ "role": "user", "parts": [{ "text": user }] }],
                "generationConfig": {
                    "temperature": 0.2,
                    "maxOutputTokens": 1024,
                    "responseMimeType": "application/json"
                }
            });
            let resp = winhttp_request(
                "POST",
                "generativelanguage.googleapis.com",
                &path,
                None,
                Some(&payload.to_string()),
            )?;
            let v: serde_json::Value = serde_json::from_str(&resp).map_err(|e| e.to_string())?;
            let txt = v["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok((txt, format!("Gemini ({})", model)))
        }
        "groq" => {
            let model = if selected_model.is_empty() || selected_model.starts_with("gemini") {
                "qwen/qwen3.8-27b"
            } else {
                selected_model.as_str()
            };
            // Keep max_tokens <= 380 so Groq Free Tier OTPM (1000) never rejects the request
            let payload = serde_json::json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user }
                ],
                "temperature": 0.2,
                "max_tokens": 380,
                "response_format": { "type": "json_object" }
            });
            match winhttp_request(
                "POST",
                "api.groq.com",
                "/openai/v1/chat/completions",
                Some(&key),
                Some(&payload.to_string()),
            ) {
                Ok(resp) => {
                    let v: serde_json::Value =
                        serde_json::from_str(&resp).map_err(|e| e.to_string())?;
                    let txt = v["choices"][0]["message"]["content"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    Ok((txt, format!("Groq ({})", model)))
                }
                Err(groq_err) => {
                    // Seamless failover to Gemini if Groq hits 429 and user has a Gemini key
                    if !cfg.ai_api_key.trim().is_empty() {
                        let fallback_model = "gemini-3.5-flash-lite";
                        let path = format!(
                            "/v1beta/models/{}:generateContent?key={}",
                            fallback_model,
                            url_encode(cfg.ai_api_key.trim())
                        );
                        let g_payload = serde_json::json!({
                            "systemInstruction": { "parts": [{ "text": system }] },
                            "contents": [{ "role": "user", "parts": [{ "text": user }] }],
                            "generationConfig": {
                                "temperature": 0.2,
                                "maxOutputTokens": 1024,
                                "responseMimeType": "application/json"
                            }
                        });
                        if let Ok(g_resp) = winhttp_request(
                            "POST",
                            "generativelanguage.googleapis.com",
                            &path,
                            None,
                            Some(&g_payload.to_string()),
                        ) {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&g_resp) {
                                let txt = v["candidates"][0]["content"]["parts"][0]["text"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string();
                                if !txt.is_empty() {
                                    return Ok((txt, format!("Gemini failover ({})", fallback_model)));
                                }
                            }
                        }
                    }
                    Err(groq_err)
                }
            }
        }
        "openrouter" => {
            let model = if selected_model.is_empty() || selected_model.starts_with("gemini-") {
                "openrouter/auto"
            } else {
                selected_model.as_str()
            };
            let payload = serde_json::json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user }
                ],
                "temperature": 0.2,
                "max_tokens": 512
            });
            let resp = winhttp_request(
                "POST",
                "openrouter.ai",
                "/api/v1/chat/completions",
                Some(&key),
                Some(&payload.to_string()),
            )?;
            let v: serde_json::Value = serde_json::from_str(&resp).map_err(|e| e.to_string())?;
            let txt = v["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok((txt, format!("OpenRouter ({})", model)))
        }
        _ => Err("AI provider not configured".into()),
    }
}

fn extract_json_value(raw: &str) -> Result<serde_json::Value, String> {
    let cleaned = raw
        .replace("```json", "")
        .replace("```", "")
        .trim()
        .to_string();
    if let (Some(a), Some(b)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if b > a {
            return serde_json::from_str(&cleaned[a..=b]).map_err(|e| e.to_string());
        }
    }
    serde_json::from_str(&cleaned).map_err(|e| e.to_string())
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

static SHARED_SESSION: OnceLock<usize> = OnceLock::new();

fn get_shared_session() -> Option<*mut core::ffi::c_void> {
    let raw = *SHARED_SESSION.get_or_init(|| unsafe {
        let ua = to_wide("Lumina/1.0");
        let h = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if !h.is_null() {
            WinHttpSetTimeouts(h, 4000, 4000, 8000, 14000);
        }
        h as usize
    });
    if raw == 0 {
        None
    } else {
        Some(raw as *mut core::ffi::c_void)
    }
}

fn winhttp_request(
    method: &str,
    host: &str,
    path: &str,
    bearer_token: Option<&str>,
    json_body: Option<&str>,
) -> Result<String, String> {
    let host_w = to_wide(host);
    let method_w = to_wide(method);
    let path_w = to_wide(path);

    unsafe {
        // Reuse persistent WinHTTP session for automatic TCP/TLS Keep-Alive pooling (~200-400ms faster)
        let Some(session) = get_shared_session() else {
            return Err("WinHttpOpen failed".into());
        };

        let conn = WinHttpConnect(session, host_w.as_ptr(), 443, 0);
        if conn.is_null() {
            return Err("WinHttpConnect failed".into());
        }

        let req = WinHttpOpenRequest(
            conn,
            method_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            WinHttpCloseHandle(conn);
            return Err("WinHttpOpenRequest failed".into());
        }

        let mut headers = String::new();
        if json_body.is_some() {
            headers.push_str("Content-Type: application/json\r\n");
        }
        if let Some(tok) = bearer_token {
            headers.push_str(&format!("Authorization: Bearer {}\r\n", tok));
        }
        let headers_w = if headers.is_empty() {
            None
        } else {
            Some(to_wide(&headers))
        };

        let body_bytes = json_body.map(|b| b.as_bytes()).unwrap_or(&[]);
        let sent = WinHttpSendRequest(
            req,
            headers_w.as_ref().map(|w| w.as_ptr()).unwrap_or(null()),
            if headers_w.is_some() { u32::MAX } else { 0 },
            if body_bytes.is_empty() {
                null()
            } else {
                body_bytes.as_ptr() as *const core::ffi::c_void
            },
            body_bytes.len() as u32,
            body_bytes.len() as u32,
            0,
        );

        if sent == 0 || WinHttpReceiveResponse(req, null_mut()) == 0 {
            WinHttpCloseHandle(req);
            WinHttpCloseHandle(conn);
            return Err("HTTP request failed".into());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut core::ffi::c_void,
            &mut status_len,
            null_mut(),
        );

        let mut out = Vec::with_capacity(4096);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(
                req,
                chunk.as_mut_ptr() as *mut core::ffi::c_void,
                avail,
                &mut read,
            ) == 0
                || read == 0
            {
                break;
            }
            out.extend_from_slice(&chunk[..read as usize]);
        }

        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);

        let text = String::from_utf8_lossy(&out).to_string();
        if status >= 400 {
            return Err(format!("HTTP {} error", status));
        }
        Ok(text)
    }
}

fn usage_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Lumina").join("ai_usage.json"))
}

fn load_daily_usage() -> DailyUsage {
    let Some(path) = usage_file_path() else {
        return DailyUsage::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_daily_usage(u: &DailyUsage) {
    let Some(path) = usage_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(u) {
        let _ = fs::write(path, json);
    }
}

fn cache_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Lumina").join("translate_cache.json"))
}

fn load_cache_from_disk() -> HashMap<String, FastTranslateResult> {
    let Some(path) = cache_file_path() else {
        return HashMap::new();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_cache_to_disk(map: &HashMap<String, FastTranslateResult>) {
    let Some(path) = cache_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = fs::write(path, json);
    }
}
