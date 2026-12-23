const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const groqInput = document.getElementById("groq-key");
const geminiInput = document.getElementById("gemini-key");
const openrouterInput = document.getElementById("openrouter-key");
const modelSelect = document.getElementById("model-select");
const domainSelect = document.getElementById("domain-select");
const selSelect = document.getElementById("sel-select");
const winkeyToggle = document.getElementById("winkey-toggle");
const autostartToggle = document.getElementById("autostart-toggle");
const themeSeg = document.getElementById("theme-seg");
const saveBtn = document.getElementById("save-btn");
const saveStatus = document.getElementById("save-status");
const openJsonBtn = document.getElementById("open-json-btn");
const closeBtn = document.getElementById("close-btn");

let cfg = null;
let selectedTheme = "dark";

function applyTheme(theme) {
  selectedTheme = theme === "light" ? "light" : "dark";
  document.body.classList.toggle("light", selectedTheme === "light");
  themeSeg.querySelectorAll(".seg-btn").forEach((b) => {
    b.classList.toggle("active", b.dataset.theme === selectedTheme);
  });
}

async function loadAll() {
  saveStatus.textContent = "";
  try {
    cfg = await invoke("get_config");
    applyTheme(cfg.theme);
    groqInput.value = cfg.groq_api_key || "";
    geminiInput.value = cfg.ai_api_key || "";
    openrouterInput.value = cfg.openrouter_api_key || "";
    domainSelect.value = cfg.translate_domain || "it";
    selSelect.value = cfg.selection_trigger || "alt_drag";
    winkeyToggle.checked = !!cfg.win_key_enabled;

    const autoOn = await invoke("get_autostart");
    autostartToggle.checked = !!autoOn;

    const models = await invoke("list_ai_models");
    if (models && models.length) {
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
      ];
      const ordered = [
        ...preferred.filter((m) => models.includes(m)),
        ...models.filter((m) => !preferred.includes(m)),
      ];
      modelSelect.innerHTML = ordered
        .map((m) => {
          const label = m.startsWith("groq:")
            ? `Groq · ${m.slice(5).replace(/^[^/]+\//, "")}`
            : m.startsWith("openrouter:")
            ? `OpenRouter · ${m.slice(11)}`
            : m;
          return `<option value="${m}">${label}</option>`;
        })
        .join("");
    }
    if (cfg.ai_model) {
      if (!Array.from(modelSelect.options).some((o) => o.value === cfg.ai_model)) {
        const opt = document.createElement("option");
        opt.value = cfg.ai_model;
        opt.textContent = cfg.ai_model;
        modelSelect.prepend(opt);
      }
      modelSelect.value = cfg.ai_model;
    }
  } catch (e) {
    saveStatus.textContent = `Lỗi tải cấu hình: ${e}`;
  }
}

document.querySelectorAll("[data-toggle-vis]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const inp = document.getElementById(btn.dataset.toggleVis);
    if (!inp) return;
    const show = inp.type === "password";
    inp.type = show ? "text" : "password";
    btn.textContent = show ? "Ẩn" : "Hiện";
  });
});

document.querySelectorAll("[data-open-url]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const url = btn.dataset.openUrl;
    if (url) invoke("open_external_url", { url }).catch(() => {});
  });
});

themeSeg.addEventListener("click", (ev) => {
  const btn = ev.target.closest(".seg-btn");
  if (!btn) return;
  applyTheme(btn.dataset.theme);
});

saveBtn.addEventListener("click", async () => {
  let gKey = groqInput.value.trim();
  let gemKey = geminiInput.value.trim();
  let orKey = openrouterInput.value.trim();

  // Smart key auto-routing if user pasted a key into a different box
  const allPasted = [gKey, gemKey, orKey];
  for (const k of allPasted) {
    if (k.startsWith("sk-or-") && !orKey) {
      orKey = k;
      if (gKey === k) gKey = "";
      if (gemKey === k) gemKey = "";
    } else if (k.startsWith("gsk_") && !gKey) {
      gKey = k;
      if (gemKey === k) gemKey = "";
      if (orKey === k) orKey = "";
    } else if ((k.startsWith("AIza") || k.startsWith("AQ.")) && !gemKey) {
      gemKey = k;
      if (gKey === k) gKey = "";
      if (orKey === k) orKey = "";
    }
  }
  groqInput.value = gKey;
  geminiInput.value = gemKey;
  openrouterInput.value = orKey;

  let model = modelSelect.value;
  // Auto-select sensible default model if user only entered an OpenRouter key
  if (orKey && !gKey && !gemKey && !model.startsWith("openrouter:")) {
    model = "openrouter:openrouter/auto";
  }

  const newCfg = {
    theme: selectedTheme,
    win_key_enabled: winkeyToggle.checked,
    translate_domain: domainSelect.value,
    selection_trigger: selSelect.value,
    ai_provider: gemKey ? "gemini" : gKey ? "groq" : orKey ? "openrouter" : "none",
    ai_api_key: gemKey,
    groq_api_key: gKey,
    openrouter_api_key: orKey,
    ai_model: model,
  };

  try {
    await invoke("update_config", { newCfg });
    await invoke("set_autostart", { enabled: autostartToggle.checked });
    await loadAll();
    saveStatus.textContent = "Đã lưu!";
    setTimeout(() => (saveStatus.textContent = ""), 2000);
  } catch (e) {
    saveStatus.textContent = `Lỗi: ${e}`;
  }
});

openJsonBtn.addEventListener("click", () => invoke("open_config_file"));
closeBtn.addEventListener("click", () => invoke("hide_settings_window"));

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    invoke("hide_settings_window");
  }
});

listen("settings:refresh", loadAll);
listen("lumina:theme", (ev) => applyTheme(ev.payload));

loadAll();
