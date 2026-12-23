const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const IS_REVERSE_WINDOW = new URLSearchParams(window.location.search).get("role") === "reverse";

const langBadge = document.getElementById("lang-badge");
const revLangSwitch = document.getElementById("rev-lang-switch");
const domainPill = document.getElementById("domain-pill");
const modelSelect = document.getElementById("model-select");
const audioBtn = document.getElementById("audio-btn");
const settingsBtn = document.getElementById("settings-btn");
const pinBtn = document.getElementById("pin-btn");
const closeBtn = document.getElementById("close-btn");

const selectionView = document.getElementById("selection-view");
const selQuery = document.getElementById("sel-query");
const selPhonetic = document.getElementById("sel-phonetic");
const selMeaning = document.getElementById("sel-meaning");
const selNuance = document.getElementById("sel-nuance");
const selPosList = document.getElementById("sel-pos-list");
const selAiBox = document.getElementById("sel-ai-box");
const deepAiBtn = document.getElementById("deep-ai-btn");
const toWritingBtn = document.getElementById("to-writing-btn");

const reverseView = document.getElementById("reverse-view");
const revInput = document.getElementById("rev-input");
const revOptions = document.getElementById("rev-options");
const revProvider = document.getElementById("rev-provider");

const writingView = document.getElementById("writing-view");
const wrInput = document.getElementById("wr-input");
const wrActions = document.getElementById("wr-actions");
const wrResult = document.getElementById("wr-result");
const wrProvider = document.getElementById("wr-provider");

const toastEl = document.getElementById("tr-toast");

let mode = "selection"; // "selection" | "reverse" | "writing"
let pinned = true;
let currentSelectionText = "";
let currentTranslatedText = "";
let currentAudioUrl = "";
let revItems = [];
let revActive = 0;
let revTargetLang = "en"; // "en" | "ru"
let revFastTimer = null;
let revAiTimer = null;
let revSeq = 0;
let wrAction = "grammar";
let wrOutputText = "";
let wrSeq = 0;
let wrTimer = null;
let toastTimer = null;
let currentConfig = null;
let modelsLoaded = false;

const DOMAINS = ["it", "general", "academic", "business"];
const DOMAIN_SHORT = { it: "IT", general: "General", academic: "Academic", business: "Business" };

async function syncConfigUi() {
  try {
    currentConfig = await invoke("get_config");
    applyTheme(currentConfig.theme);
    domainPill.textContent = DOMAIN_SHORT[currentConfig.translate_domain] || "IT";
    if (currentConfig.ai_model) {
      if (!Array.from(modelSelect.options).some((o) => o.value === currentConfig.ai_model)) {
        const opt = document.createElement("option");
        opt.value = currentConfig.ai_model;
        opt.textContent = currentConfig.ai_model;
        modelSelect.prepend(opt);
      }
      modelSelect.value = currentConfig.ai_model;
    }
    if (!modelsLoaded && (currentConfig.ai_api_key || currentConfig.groq_api_key || currentConfig.openrouter_api_key)) {
      modelsLoaded = true;
      invoke("list_ai_models")
        .then((list) => {
          if (!list || !list.length) return;
          const active = currentConfig?.ai_model || modelSelect.value;
          const preferred = [
            "groq:qwen/qwen3.8-27b",
            "groq:openai/gpt-oss-20b",
            "groq:openai/gpt-oss-120b",
            "gemini-3.5-flash-lite",
            "gemini-3.5-flash",
            "gemini-3.8-flash",
            "gemini-flash-lite-latest",
            "gemini-flash-latest",
            "gemini-pro-latest",
            "gemma-4-26b-a4b-it",
            "gemma-4-31b-it",
          ];
          const ordered = [
            ...preferred.filter((m) => list.includes(m)),
            ...list.filter((m) => !preferred.includes(m)),
          ];
          modelSelect.innerHTML = ordered
            .map((m) => {
              const label = m.startsWith("groq:")
                ? `Groq · ${m.slice(5).replace(/^[^/]+\//, "")}`
                : m.startsWith("openrouter:")
                ? `OpenRouter · ${m.slice(11)}`
                : m;
              return `<option value="${escapeHtml(m)}">${escapeHtml(label)}</option>`;
            })
            .join("");
          if (ordered.includes(active)) modelSelect.value = active;
        })
        .catch(() => {});
    }
  } catch {}
}

function escapeHtml(s) {
  return String(s || "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function showToast(msg) {
  toastEl.textContent = msg;
  toastEl.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.add("hidden"), 1400);
}

function applyTheme(theme) {
  document.body.classList.toggle("light", theme === "light");
}

async function openSelectionMode(text, isPinned = true) {
  mode = "selection";
  pinned = !!isPinned;
  pinBtn.classList.toggle("pinned", pinned);
  currentSelectionText = text;
  currentTranslatedText = "";
  currentAudioUrl = "";

  reverseView.classList.add("hidden");
  writingView.classList.add("hidden");
  revLangSwitch.classList.add("hidden");
  selectionView.classList.remove("hidden");
  audioBtn.classList.add("hidden");
  selAiBox.classList.add("hidden");
  selNuance.classList.add("hidden");
  selPosList.innerHTML = "";
  selQuery.textContent = text;
  selPhonetic.textContent = "";
  selMeaning.textContent = "Đang dịch...";

  try {
    const cfg = await invoke("get_config");
    domainPill.textContent = (cfg.translate_domain || "it").toUpperCase();
    const res = await invoke("fast_translate", { text, domain: null, targetLang: null });
    langBadge.textContent = `${res.source_lang.toUpperCase()} → ${res.target_lang.toUpperCase()}`;
    currentTranslatedText = res.translated;
    selMeaning.textContent = res.translated;

    if (res.phonetic_us || res.phonetic_uk) {
      selPhonetic.textContent = res.phonetic_us || res.phonetic_uk;
    }
    if (res.audio_us || res.audio_uk) {
      currentAudioUrl = res.audio_us || res.audio_uk;
      audioBtn.classList.remove("hidden");
    }
    if (res.nuance) {
      selNuance.textContent = res.nuance;
      selNuance.classList.remove("hidden");
    }
    if (res.pos_entries && res.pos_entries.length) {
      selPosList.innerHTML = res.pos_entries
        .map(
          (p) => `
        <div class="pos-row">
          <span class="pos-tag">${escapeHtml(p.pos)}</span>
          <span class="pos-terms">${escapeHtml(p.terms.join(", "))}</span>
        </div>`
        )
        .join("");
    }
  } catch (e) {
    selMeaning.textContent = `Lỗi dịch: ${e}`;
  }
}

async function runDeepAi() {
  if (!currentSelectionText) return;
  selAiBox.classList.remove("hidden");
  selAiBox.textContent = "Đang phân tích...";
  try {
    const res = await invoke("deep_ai_translate", { text: currentSelectionText });
    let html = `<strong>${escapeHtml(res.translated)}</strong>`;
    if (res.nuance) html += `<div style="margin-top:4px;opacity:0.85">${escapeHtml(res.nuance)}</div>`;
    if (res.examples && res.examples.length) {
      html += res.examples
        .map(
          ([en, vi]) =>
            `<div style="margin-top:5px;font-size:11.5px;opacity:0.8">• ${escapeHtml(en)}<br/>&nbsp;&nbsp;${escapeHtml(vi)}</div>`
        )
        .join("");
    }
    html += `<div style="margin-top:4px;font-size:10px;opacity:0.55">${escapeHtml(res.provider)}${res.daily_count ? ` · ${res.daily_count} lượt hôm nay` : ""}</div>`;
    selAiBox.innerHTML = html;
    if (res.translated) currentTranslatedText = res.translated;
    invoke("set_translator_size", { width: 440, height: 370 }).catch(() => {});
  } catch (e) {
    selAiBox.textContent = String(e);
  }
}

function setRevTargetLang(lang) {
  revTargetLang = lang === "ru" ? "ru" : "en";
  langBadge.textContent = revTargetLang === "ru" ? "VI → RU · Dịch ngược" : "VI → EN · Dịch ngược";
  revInput.placeholder =
    revTargetLang === "ru"
      ? "Gõ tiếng Việt cần chuyển sang tiếng Nga..."
      : "Gõ tiếng Việt cần chuyển sang tiếng Anh...";
  revLangSwitch.querySelectorAll(".lang-btn").forEach((b) => {
    b.classList.toggle("active", b.dataset.lang === revTargetLang);
  });
}

function openReverseMode(targetLang = "en", keepPinned = false) {
  mode = "reverse";
  pinned = !!keepPinned;
  pinBtn.classList.toggle("pinned", pinned);
  selectionView.classList.add("hidden");
  writingView.classList.add("hidden");
  reverseView.classList.remove("hidden");
  revLangSwitch.classList.remove("hidden");
  audioBtn.classList.add("hidden");
  setRevTargetLang(targetLang);
  revItems = [];
  revActive = 0;
  revInput.value = "";
  revProvider.textContent = "";
  revOptions.innerHTML = `<div class="rev-empty">Gõ câu tiếng Việt → chọn giọng văn → nhấn <strong>Enter</strong> để tự chèn vào chỗ đang gõ</div>`;
  setTimeout(() => revInput.focus(), 30);
  setTimeout(() => revInput.focus(), 120);
}

function renderReverseOptions() {
  if (!revItems.length) return;
  revOptions.innerHTML = revItems
    .map(
      (opt, idx) => `
    <div class="tone-card ${idx === revActive ? "active" : ""}" data-idx="${idx}">
      <div class="tone-num">${idx + 1}</div>
      <div class="tone-content">
        <div class="tone-label">${escapeHtml(opt.label)} · ${escapeHtml(opt.tag)}</div>
        <div class="tone-text">${escapeHtml(opt.text)}</div>
        ${opt.romanization ? `<div class="tone-rom">${escapeHtml(opt.romanization)}</div>` : ""}
      </div>
    </div>`
    )
    .join("");
  updateReverseActive(false);
}

function updateReverseActive(scroll = true) {
  const cards = revOptions.querySelectorAll(".tone-card");
  cards.forEach((el) => {
    const isAct = Number(el.dataset.idx) === revActive;
    el.classList.toggle("active", isAct);
    if (isAct && scroll) {
      el.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
  });
}

function triggerReverseFast(text, seq) {
  const trimmed = text.trim();
  if (!trimmed) {
    revItems = [];
    revProvider.textContent = "";
    revOptions.innerHTML = `<div class="rev-empty">Gõ câu tiếng Việt → chọn giọng văn → nhấn <strong>Enter</strong> để tự chèn tiếng Anh vào chỗ đang gõ</div>`;
    return;
  }

  revProvider.textContent = "Đang dịch nhanh...";
  invoke("fast_translate", { text: trimmed, domain: null, targetLang: revTargetLang })
    .then((fast) => {
      if (seq !== revSeq) return;
      // Only show fast result if AI hasn't already populated 3 tones for this exact seq
      if (revItems.length <= 1 || revItems[0]?.tag === "GTX") {
        revItems = [
          {
            label: "Dịch nhanh (Enter chèn ngay)",
            tag: "GTX",
            text: fast.translated,
            romanization: revTargetLang === "ru" ? fast.phonetic_us || "" : "",
          },
        ];
        revActive = 0;
        revProvider.textContent = "Đang tạo 3 giọng văn...";
        renderReverseOptions();
      }
    })
    .catch(() => {});
}

function triggerReverseAi(text, seq) {
  const trimmed = text.trim();
  if (!trimmed) return;

  invoke("reverse_translate_ai", { text: trimmed, targetLang: revTargetLang })
    .then((aiRes) => {
      if (seq !== revSeq) return;
      if (aiRes.options && aiRes.options.length) {
        revItems = aiRes.options;
        revActive = 0;
        const cnt = aiRes.daily_count ? ` · ${aiRes.daily_count} lượt hôm nay` : "";
        revProvider.textContent = `${aiRes.provider}${cnt}`;
        renderReverseOptions();
      }
    })
    .catch((err) => {
      if (seq === revSeq) revProvider.textContent = `Google GTX · ${err}`;
    });
}

function triggerReverseTranslate(text) {
  const seq = ++revSeq;
  triggerReverseFast(text, seq);
  triggerReverseAi(text, seq);
}

async function confirmReverseInsert(onlyCopy = false) {
  const picked = revItems[revActive];
  if (!picked || !picked.text) return;
  if (onlyCopy) {
    await invoke("copy_to_clipboard", { text: picked.text });
    showToast("Đã copy!");
    return;
  }
  try {
    const status = await invoke("insert_reverse_translation", { text: picked.text });
    if (pinned && status) {
      showToast(status);
    }
  } catch (e) {
    showToast(`Lỗi chèn: ${e}`);
  }
}

revInput.addEventListener("input", () => {
  clearTimeout(revFastTimer);
  clearTimeout(revAiTimer);
  const val = revInput.value;
  if (!val.trim()) {
    revSeq++;
    revItems = [];
    revProvider.textContent = "";
    revOptions.innerHTML = `<div class="rev-empty">Gõ câu tiếng Việt → chọn giọng văn → nhấn <strong>Enter</strong> để tự chèn tiếng Anh vào chỗ đang gõ</div>`;
    return;
  }
  const seq = ++revSeq;
  // Fast Tier 1 after 280ms; AI Tier 2 (3 tones) after 520ms to avoid triggering rate limits
  revFastTimer = setTimeout(() => triggerReverseFast(val, seq), 280);
  revAiTimer = setTimeout(() => triggerReverseAi(val, seq), 520);
});

revOptions.addEventListener("click", (ev) => {
  const card = ev.target.closest(".tone-card");
  if (!card) return;
  revActive = Number(card.dataset.idx);
  renderReverseOptions();
  confirmReverseInsert(false);
});

audioBtn.addEventListener("click", () => {
  if (currentAudioUrl) {
    new Audio(currentAudioUrl).play().catch(() => {});
  }
});

pinBtn.addEventListener("click", () => {
  pinned = !pinned;
  pinBtn.classList.toggle("pinned", pinned);
  invoke("set_translator_pinned", { pinned }).catch(() => {});
});

function openWritingMode(text, isPinned = true) {
  mode = "writing";
  pinned = !!isPinned;
  pinBtn.classList.toggle("pinned", pinned);
  selectionView.classList.add("hidden");
  reverseView.classList.add("hidden");
  revLangSwitch.classList.add("hidden");
  writingView.classList.remove("hidden");
  audioBtn.classList.add("hidden");
  langBadge.textContent = "Chỉnh văn";
  wrAction = "grammar";
  wrOutputText = "";
  wrInput.value = text || "";
  updateWritingPills();
  if (wrInput.value.trim()) {
    runWritingTool();
  } else {
    wrResult.textContent = "Nhập hoặc dán văn bản vào ô trên rồi chọn kiểu viết lại...";
    wrProvider.textContent = "";
    setTimeout(() => wrInput.focus(), 30);
  }
}

function updateWritingPills() {
  wrActions.querySelectorAll(".wr-pill").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.action === wrAction);
  });
}

async function runWritingTool() {
  const txt = wrInput.value.trim();
  if (!txt) {
    wrOutputText = "";
    wrResult.textContent = "Nhập hoặc dán văn bản vào ô trên...";
    wrProvider.textContent = "";
    return;
  }
  const seq = ++wrSeq;
  wrOutputText = "";
  wrResult.textContent = "Đang chỉnh văn...";
  wrProvider.textContent = "";
  try {
    const res = await invoke("writing_tool_ai", { text: txt, action: wrAction });
    if (seq !== wrSeq) return;
    wrOutputText = res.result;
    wrResult.textContent = res.result;
    const cnt = res.daily_count ? ` · ${res.daily_count} lượt hôm nay` : "";
    wrProvider.textContent = `${res.provider}${cnt}`;
  } catch (e) {
    if (seq !== wrSeq) return;
    wrResult.textContent = `Lỗi: ${e}`;
  }
}

async function confirmWritingReplace(onlyCopy = false) {
  if (!wrOutputText) return;
  if (onlyCopy) {
    await invoke("copy_to_clipboard", { text: wrOutputText });
    showToast("Đã sao chép!");
    return;
  }
  await invoke("insert_reverse_translation", { text: wrOutputText });
}

revLangSwitch.addEventListener("click", (ev) => {
  const btn = ev.target.closest(".lang-btn");
  if (!btn) return;
  const next = btn.dataset.lang;
  if (next === revTargetLang) return;
  setRevTargetLang(next);
  if (revInput.value.trim()) {
    triggerReverseTranslate(revInput.value);
  }
  revInput.focus();
});

closeBtn.addEventListener("click", () => invoke("hide_translator"));
settingsBtn.addEventListener("click", () => invoke("open_settings_window"));
deepAiBtn.addEventListener("click", runDeepAi);
toWritingBtn.addEventListener("click", () => {
  invoke("set_translator_size", { width: 560, height: 345 }).catch(() => {});
  openWritingMode(currentSelectionText);
});

wrActions.addEventListener("click", (ev) => {
  const btn = ev.target.closest(".wr-pill");
  if (!btn) return;
  wrAction = btn.dataset.action;
  updateWritingPills();
  runWritingTool();
});

wrInput.addEventListener("input", () => {
  clearTimeout(wrTimer);
  wrTimer = setTimeout(runWritingTool, 500);
});

modelSelect.addEventListener("change", async () => {
  if (!currentConfig) currentConfig = await invoke("get_config");
  currentConfig.ai_model = modelSelect.value;
  await invoke("update_config", { newCfg: currentConfig });
  showToast(`Model: ${modelSelect.value}`);
  if (mode === "reverse" && revInput.value.trim()) {
    triggerReverseTranslate(revInput.value);
  } else if (mode === "writing" && wrInput.value.trim()) {
    runWritingTool();
  }
});

domainPill.addEventListener("click", async () => {
  if (!currentConfig) currentConfig = await invoke("get_config");
  const idx = DOMAINS.indexOf(currentConfig.translate_domain || "it");
  const next = DOMAINS[(idx + 1) % DOMAINS.length];
  currentConfig.translate_domain = next;
  domainPill.textContent = DOMAIN_SHORT[next] || next.toUpperCase();
  await invoke("update_config", { newCfg: currentConfig });
  showToast(`Chuyên ngành: ${DOMAIN_SHORT[next]}`);
  if (mode === "selection" && currentSelectionText) {
    openSelectionMode(currentSelectionText);
  }
});

document.addEventListener("keydown", async (e) => {
  if (e.isComposing) return;
  // Prevent lone Alt from trapping WebView2 menu focus while typing with UniKey
  if (e.key === "Alt") {
    e.preventDefault();
    return;
  }
  if (e.key === "Escape") {
    e.preventDefault();
    invoke("hide_translator");
    return;
  }

  if (mode === "selection") {
    if (e.key === "Enter" && currentTranslatedText) {
      e.preventDefault();
      await invoke("copy_to_clipboard", { text: currentTranslatedText });
      showToast("Đã sao chép bản dịch");
      setTimeout(() => invoke("hide_translator"), 350);
    } else if (e.ctrlKey && e.key.toLowerCase() === "d") {
      e.preventDefault();
      runDeepAi();
    } else if (e.key === "ArrowDown") {
      selPosList.scrollBy({ top: 44, behavior: "smooth" });
    } else if (e.key === "ArrowUp") {
      selPosList.scrollBy({ top: -44, behavior: "smooth" });
    }
  } else if (mode === "reverse") {
    if (e.key === "ArrowDown" && revItems.length) {
      e.preventDefault();
      revActive = (revActive + 1) % revItems.length;
      updateReverseActive(true);
    } else if (e.key === "ArrowUp" && revItems.length) {
      e.preventDefault();
      revActive = (revActive - 1 + revItems.length) % revItems.length;
      updateReverseActive(true);
    } else if (e.ctrlKey && ["1", "2", "3"].includes(e.key)) {
      const idx = Number(e.key) - 1;
      if (idx < revItems.length) {
        e.preventDefault();
        revActive = idx;
        updateReverseActive(true);
      }
    } else if (e.key === "Tab" && revItems.length) {
      e.preventDefault();
      confirmReverseInsert(true);
    } else if (e.key === "Enter" && revItems.length) {
      e.preventDefault();
      confirmReverseInsert(false);
    }
  } else if (mode === "writing") {
    const actions = ["grammar", "professional", "concise", "summarize"];
    if (e.ctrlKey && ["1", "2", "3", "4"].includes(e.key)) {
      e.preventDefault();
      wrAction = actions[Number(e.key) - 1];
      updateWritingPills();
      runWritingTool();
    } else if (e.key === "Tab" && wrOutputText) {
      e.preventDefault();
      confirmWritingReplace(true);
    } else if (e.key === "Enter" && !e.shiftKey && wrOutputText) {
      e.preventDefault();
      confirmWritingReplace(false);
    }
  }
});

listen("translator:open", (ev) => {
  const payload = ev.payload || {};
  const isRevEvent = payload.mode === "reverse";
  // Strictly isolate events between the reading popup and the reverse-translate window
  if (IS_REVERSE_WINDOW && !isRevEvent) return;
  if (!IS_REVERSE_WINDOW && isRevEvent) return;

  syncConfigUi();
  const isPinned = payload.pinned !== undefined ? !!payload.pinned : true;
  if (payload.mode === "reverse") {
    openReverseMode(payload.target_lang || "en", isPinned);
  } else if (payload.mode === "writing") {
    openWritingMode(payload.text || "", isPinned);
  } else {
    openSelectionMode(payload.text || "", isPinned);
  }
});

listen("lumina:theme", (ev) => applyTheme(ev.payload));

syncConfigUi();
