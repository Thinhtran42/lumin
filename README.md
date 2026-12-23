# Lumin

> **Fast Quiet Glass launcher, instant translator & writing companion for Windows — crafted by Edwin.**

Built with **Rust + Tauri v2** (zero Node.js runtime, ~25 MB RAM idle, 0% idle CPU) with a native Windows 11 **Quiet Glass** aesthetic and warm coral LED accents.

---

## Features

- **Spotlight Launcher (`Alt + Space`)** — Sub-millisecond fuzzy search across installed desktop & Microsoft Store (UWP) apps, files, math expressions (`24*60`), unit/currency conversions (`100usd to vnd`, `5km to m`), and system commands, with native app icons and an Inspector preview pane.
- **Instant Selection Translate (`Alt + Drag` / `Ctrl + Drag`)** — Highlight any English or Russian text in any app to translate into Vietnamese immediately, with IPA phonetics, audio pronunciation, IT/domain glossary, and optional deep context analysis.
- **Reverse Translate (`Alt + R`)** — Type in Vietnamese, choose from 3 natural tones in **English** or **Russian** (casual / formal / concise, with Latin transliteration for Russian), and press `Enter` to insert directly into your active chat or editor window.
- **Writing Companion (`Alt + W`)** — Fix grammar, make text more professional, concise, or summarize in-place while preserving source language.
- **BYOK (Bring Your Own Key)** — Works out of the box with zero configuration for Spotlight & fast translation. Add your own free **Groq** (~0.4s) or **Gemini** API key in Settings for 3-tone Reverse Translate, Deep Analysis, and Writing Companion.
- **Multi-Monitor & Pin-First** — Draggable windows with saved positions, per-monitor DPI surface sync, and pinned-by-default reading + reverse translate side-by-side workflow.

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Alt + Space` | Open / toggle **Lumin** Spotlight |
| `Alt + Drag` *(configurable)* | Translate selected text in any app |
| `Alt + R` | Open **Reverse Translate** (`VI → EN / RU`) |
| `Alt + W` | Open **Writing Companion** |
| `Enter` / `Tab` | Insert / Copy result |
| `Esc` | Close active popup |

---

## Setup API Key (BYOK — Free in 30 Seconds)

**Spotlight (`Alt + Space`)** and **Fast Selection Translate** work immediately with **zero API key required**.  
To unlock **3-tone Reverse Translate (`Alt + R`)**, **Deep Context Analysis**, and **Writing Companion (`Alt + W`)**, add your own free API key:

1. Open **Lumin Settings** (click the gear icon ⚙ on the translate popup, right-click the tray icon, or type `Settings` in Spotlight).
2. Get a free API key from any supported provider (Lumin auto-detects key prefixes):
   - **Groq (Recommended — ~0.4s ultra-fast):** Sign in at [console.groq.com/keys](https://console.groq.com/keys) → click **Create API Key** → copy the `gsk_...` key.
   - **Google Gemini:** Sign in at [aistudio.google.com/apikey](https://aistudio.google.com/apikey) → click **Create API Key** → copy the key.
   - **OpenRouter (100+ free & paid models):** Sign in at [openrouter.ai/keys](https://openrouter.ai/keys) → create a `sk-or-v1-...` key.
3. Paste your key into **Lumin Settings** and click **Lưu cài đặt** (Save).

> **Privacy:** Your API keys are stored **100% locally** on your machine at `%APPDATA%\Lumin\config.json` and are sent directly from your PC to Groq/Google — never to any third-party server.

---

## Installation

### Download Installer (Recommended)
Download the latest `Lumin_*_x64-setup.exe` from [GitHub Releases](https://github.com/Thinhtran42/lumin/releases).

### Build from Source
Requirements: **Rust (MSVC toolchain)** on Windows 10/11.

```powershell
cd src-tauri
cargo build --release
```

Binary output: `src-tauri/target/release/lumin.exe`.

---

## Author

Crafted by **Edwin** ([@Thinhtran42](https://github.com/Thinhtran42)).  
Licensed under the [MIT License](LICENSE).
