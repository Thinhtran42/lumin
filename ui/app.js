const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const shell = document.getElementById("shell");
const input = document.getElementById("search-input");
const clearBtn = document.getElementById("clear-btn");
const resultsBody = document.getElementById("results-body");
const resultsList = document.getElementById("results-list");
const previewPane = document.getElementById("preview-pane");
const statusBar = document.getElementById("status-bar");
const statusStats = document.getElementById("status-stats");
const toastEl = document.getElementById("toast");

let items = [];
let activeIndex = 0;
let searchSeq = 0;
let previewTimer = null;
let pendingConfirmId = null;
let toastTimer = null;
let arkeAvailable = true;
let isExpanded = false;
let currentQuery = "";
let trTimer = null;
const iconCache = new Map();

const CATEGORY_LABELS = {
  calculator: "Tính toán",
  translate: "Dịch nhanh",
  command: "Lệnh hệ thống",
  app: "Ứng dụng",
  folder: "Thư mục",
  file: "Tệp",
  web: "Web",
};

// Minimal SF-Symbols-inspired monochrome SVGs
const SVG = {
  folder: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>`,
  file: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>`,
  app: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="4"/><path d="M9 12h6M12 9v6"/></svg>`,
  calc: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="2" width="16" height="20" rx="3"/><line x1="8" y1="6" x2="16" y2="6"/><line x1="8" y1="12" x2="10" y2="12"/><line x1="14" y1="12" x2="16" y2="12"/><line x1="8" y1="16" x2="10" y2="16"/><line x1="14" y1="16" x2="16" y2="16"/></svg>`,
  web: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><line x1="3" y1="12" x2="21" y2="12"/><path d="M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>`,
  search: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><line x1="20" y1="20" x2="16.2" y2="16.2"/></svg>`,
  cmd: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg>`,
  power: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M18.36 6.64a9 9 0 1 1-12.73 0"/><line x1="12" y1="2" x2="12" y2="12"/></svg>`,
  lock: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>`,
  moon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3a7 7 0 0 0 9.79 9.79z"/></svg>`,
  settings: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`,
  trash: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6M14 11v6"/></svg>`,
};

function svgForItem(item) {
  if (item.kind === "calculator") return SVG.calc;
  if (item.kind === "folder") return SVG.folder;
  if (item.kind === "web") return item.extension === "google" ? SVG.search : SVG.web;
  if (item.kind === "command") {
    if (item.extension === "power" || item.extension === "refresh") return SVG.power;
    if (item.extension === "lock") return SVG.lock;
    if (item.extension === "moon") return SVG.moon;
    if (item.extension === "trash") return SVG.trash;
    if (item.extension === "folder") return SVG.folder;
    if (item.extension === "settings") return SVG.settings;
    return SVG.cmd;
  }
  if (item.kind === "app") return SVG.app;
  return SVG.file;
}

function escapeHtml(str) {
  return String(str || "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function setExpanded(expanded) {
  if (isExpanded === expanded) return;
  isExpanded = expanded;
  shell.classList.toggle("compact", !expanded);
  resultsBody.classList.toggle("hidden", !expanded);
  statusBar.classList.toggle("hidden", !expanded);
  invoke("set_window_expanded", { expanded }).catch(() => {});
}

function applyTheme(theme) {
  document.body.classList.toggle("light", theme === "light");
}

function highlightMatch(text, rawQuery) {
  const str = String(text || "");
  const q = String(rawQuery || "")
    .trim()
    .replace(/^[>\/~]+/, "")
    .trim();
  if (!q) return escapeHtml(str);

  const lower = str.toLowerCase();
  const qLow = q.toLowerCase();

  const subIdx = lower.indexOf(qLow);
  if (subIdx !== -1) {
    return (
      escapeHtml(str.slice(0, subIdx)) +
      `<mark class="hl">${escapeHtml(str.slice(subIdx, subIdx + q.length))}</mark>` +
      escapeHtml(str.slice(subIdx + q.length))
    );
  }

  let qi = 0;
  let out = "";
  for (let i = 0; i < str.length; i++) {
    if (qi < qLow.length && lower[i] === qLow[qi]) {
      out += `<mark class="hl">${escapeHtml(str[i])}</mark>`;
      qi++;
    } else {
      out += escapeHtml(str[i]);
    }
  }
  return qi === qLow.length ? out : escapeHtml(str);
}

function showToast(msg) {
  toastEl.textContent = msg;
  toastEl.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.add("hidden"), 1500);
}

async function refreshStats() {
  try {
    const st = await invoke("get_index_stats");
    arkeAvailable = st.arke_available;
    statusStats.textContent = st.indexing
      ? `Đang lập chỉ mục…`
      : `${st.apps_count} app · ${st.files_count.toLocaleString()} tệp`;
    if (st.indexing) setTimeout(refreshStats, 1500);
  } catch {
    statusStats.textContent = "";
  }
}

async function runSearch(query) {
  const seq = ++searchSeq;
  pendingConfirmId = null;
  currentQuery = query;

  const trimmed = query.trim();
  clearBtn.classList.toggle("hidden", trimmed.length === 0);

  if (!trimmed) {
    items = [];
    activeIndex = 0;
    setExpanded(false);
    return;
  }

  setExpanded(true);

  // Instant inline translation mode: `tr <text>` or `tr ru <text>`
  const trMatch = trimmed.match(/^tr\s+(?:(en|vi|ru|ja|ko|zh|fr|de|es)\s+)?(.+)$/i);
  if (trMatch) {
    const targetLang = trMatch[1] ? trMatch[1].toLowerCase() : null;
    const textToTr = trMatch[2].trim();
    clearTimeout(trTimer);
    items = [
      {
        id: "tr:inline",
        title: "Đang dịch...",
        subtitle: textToTr,
        path: "",
        kind: "translate",
        extension: "tr",
      },
    ];
    activeIndex = 0;
    renderResults();
    previewPane.innerHTML = `<div class="preview-calc"><div class="preview-calc-expr">${escapeHtml(textToTr)}</div><div class="preview-calc-hint">Đang dịch...</div></div>`;
    trTimer = setTimeout(async () => {
      try {
        const res = await invoke("fast_translate", {
          text: textToTr,
          domain: null,
          targetLang,
        });
        if (seq !== searchSeq) return;
        items = [
          {
            id: "tr:inline",
            title: res.translated,
            subtitle: `${res.source_lang.toUpperCase()} → ${res.target_lang.toUpperCase()}`,
            path: res.translated,
            kind: "translate",
            extension: "tr",
            trData: res,
          },
        ];
        activeIndex = 0;
        renderResults();
        renderInlineTranslatePreview(res);
      } catch (err) {
        if (seq !== searchSeq) return;
        previewPane.innerHTML = `<div class="no-results">${escapeHtml(err)}</div>`;
      }
    }, 280);
    return;
  }

  try {
    const res = await invoke("search", { query });
    if (seq !== searchSeq) return;
    items = res;
    activeIndex = 0;
    renderResults();
    schedulePreview();
  } catch (e) {
    console.error("Search error:", e);
  }
}

function renderResults() {
  if (!items.length) {
    resultsList.innerHTML = `<div class="no-results">Không có kết quả</div>`;
    previewPane.innerHTML = "";
    return;
  }

  const order = ["calculator", "translate", "command", "app", "folder", "file", "web"];
  const grouped = new Map();
  for (const k of order) grouped.set(k, []);
  for (const item of items) {
    (grouped.get(item.kind) || grouped.get("file")).push(item);
  }

  const orderedFlat = [];
  let html = "";
  for (const k of order) {
    const list = grouped.get(k);
    if (!list || !list.length) continue;
    html += `<div class="category-header">${CATEGORY_LABELS[k] || k}</div>`;
    for (const item of list) {
      const flatIdx = orderedFlat.length;
      orderedFlat.push(item);
      const isActive = flatIdx === activeIndex;
      const cachedIcon = iconCache.get(item.path);
      const iconInner = cachedIcon
        ? `<img src="${cachedIcon}" alt="" />`
        : svgForItem(item);
      const tag =
        item.kind === "app"
          ? ""
          : item.kind === "folder"
          ? "Thư mục"
          : item.kind === "file" && item.extension
          ? item.extension.toUpperCase()
          : "";

      html += `
        <div class="result-item ${isActive ? "active" : ""}" data-idx="${flatIdx}">
          <div class="item-icon" data-icon-path="${escapeHtml(item.path)}">${iconInner}</div>
          <div class="item-title">${highlightMatch(item.title, currentQuery)}</div>
          ${tag ? `<span class="item-tag">${escapeHtml(tag)}</span>` : ""}
        </div>
      `;
    }
  }
  items = orderedFlat;
  resultsList.innerHTML = html;
  loadMissingIcons(orderedFlat);
}

// Single delegated listeners on resultsList (zero listener churn per keystroke)
resultsList.addEventListener("mousemove", (ev) => {
  const row = ev.target.closest(".result-item");
  if (!row) return;
  const idx = Number(row.dataset.idx);
  if (idx !== activeIndex) {
    activeIndex = idx;
    pendingConfirmId = null;
    updateActiveClass(false);
    schedulePreview();
  }
});

resultsList.addEventListener("click", (ev) => {
  const row = ev.target.closest(".result-item");
  if (!row) return;
  activeIndex = Number(row.dataset.idx);
  activateSelected(ev.ctrlKey);
});

async function loadMissingIcons(flatItems) {
  const pathsToFetch = [];
  for (const it of flatItems) {
    if (it.kind === "app" || it.kind === "file" || it.kind === "folder") {
      if (!iconCache.has(it.path)) {
        pathsToFetch.push(it.path);
      }
    }
  }
  if (!pathsToFetch.length) return;

  try {
    const batch = await invoke("get_icons_batch", { paths: pathsToFetch });
    for (const p of pathsToFetch) {
      iconCache.set(p, batch[p] || null);
    }
    resultsList.querySelectorAll(".item-icon[data-icon-path]").forEach((el) => {
      const uri = iconCache.get(el.dataset.iconPath);
      if (uri) el.innerHTML = `<img src="${uri}" alt="" />`;
    });
    const active = items[activeIndex];
    if (active && batch[active.path]) {
      const bigIcon = previewPane.querySelector(".preview-big-icon[data-icon-path]");
      if (bigIcon && bigIcon.dataset.iconPath === active.path) {
        bigIcon.innerHTML = `<img src="${batch[active.path]}" alt="" />`;
      }
    }
  } catch {}
}

function updateActiveClass(scroll = true) {
  const rows = resultsList.querySelectorAll(".result-item");
  rows.forEach((el) => {
    const isAct = Number(el.dataset.idx) === activeIndex;
    el.classList.toggle("active", isAct);
    if (isAct && scroll) el.scrollIntoView({ block: "nearest" });
  });
}

function renderInlineTranslatePreview(res) {
  const posHtml = (res.pos_entries || [])
    .map(
      (p) =>
        `<div class="meta-row"><span class="meta-label">${escapeHtml(p.pos)}</span><span class="meta-value" style="white-space:normal;text-align:left">${escapeHtml(p.terms.join(", "))}</span></div>`
    )
    .join("");
  previewPane.innerHTML = `
    <div class="preview-hero" style="margin:auto 0; align-items:flex-start; text-align:left; width:100%;">
      <div class="preview-sub">${escapeHtml(res.source_lang.toUpperCase())} → ${escapeHtml(res.target_lang.toUpperCase())} ${res.phonetic_us ? `· ${escapeHtml(res.phonetic_us)}` : ""}</div>
      <div class="preview-title" style="font-size:20px; line-height:1.38; user-select:text;">${escapeHtml(res.translated)}</div>
      ${res.nuance ? `<div class="preview-sub" style="line-height:1.45;">${escapeHtml(res.nuance)}</div>` : ""}
      <div class="preview-calc-hint" style="margin-top:4px;">Nhấn Enter để sao chép bản dịch</div>
    </div>
    ${posHtml ? `<div class="meta-table">${posHtml}</div>` : ""}
  `;
}

function schedulePreview() {
  clearTimeout(previewTimer);
  const item = items[activeIndex];
  if (!item) return;

  if (item.kind === "translate") {
    if (item.trData) renderInlineTranslatePreview(item.trData);
    return;
  }

  if (item.kind === "calculator") {
    previewPane.innerHTML = `
      <div class="preview-calc">
        <div class="preview-calc-expr">${escapeHtml(item.calc_expression)}</div>
        <div class="preview-calc-val">${escapeHtml(item.calc_result)}</div>
        <div class="preview-calc-hint">Nhấn Enter để sao chép</div>
      </div>
    `;
    return;
  }

  if (item.kind === "web") {
    previewPane.innerHTML = `
      <div class="preview-hero" style="margin: auto 0;">
        <div class="preview-big-icon">${svgForItem(item)}</div>
        <div class="preview-title">${escapeHtml(item.title)}</div>
        <div class="preview-sub" style="word-break:break-all;">${escapeHtml(item.path)}</div>
      </div>
    `;
    return;
  }

  if (item.kind === "command") {
    const confirmHtml =
      pendingConfirmId === item.id
        ? `<div class="confirm-banner">Nhấn <strong>Enter</strong> lần nữa để xác nhận</div>`
        : "";
    previewPane.innerHTML = `
      <div class="preview-hero" style="margin: auto 0;">
        <div class="preview-big-icon">${svgForItem(item)}</div>
        <div class="preview-title">${escapeHtml(item.title)}</div>
        <div class="preview-sub">${escapeHtml(item.subtitle)}</div>
        ${confirmHtml}
      </div>
    `;
    return;
  }

  previewTimer = setTimeout(async () => {
    try {
      const data = await invoke("get_preview", {
        path: item.path,
        kind: item.kind,
      });
      if (items[activeIndex]?.id !== item.id) return;
      renderFilePreview(item, data);
    } catch {}
  }, 65);
}

function renderFilePreview(item, data) {
  let bodyHtml = "";

  if (data.preview_type === "image" && data.content) {
    bodyHtml = `
      <div class="preview-image-box">
        <img src="${data.content}" alt="${escapeHtml(data.title)}" />
      </div>
    `;
  } else if (data.preview_type === "text") {
    bodyHtml = `<pre class="preview-code">${escapeHtml(data.content || "(Tệp trống)")}</pre>`;
  } else if (data.preview_type === "folder") {
    const listHtml = data.children.length
      ? data.children
          .map(
            (c) => `
          <div class="folder-child">
            ${c.is_dir ? SVG.folder : SVG.file}
            <span>${escapeHtml(c.name)}</span>
          </div>`
          )
          .join("")
      : `<div class="folder-child"><span>Thư mục trống</span></div>`;
    bodyHtml = `
      <div class="preview-hero" style="padding:2px 0;">
        <div class="preview-title" style="font-size:15px;">${escapeHtml(data.title)}</div>
        <div class="preview-sub">${escapeHtml(data.size_text)} · Mở bằng ${arkeAvailable ? "Arke" : "Explorer"}</div>
      </div>
      <div class="folder-children">${listHtml}</div>
    `;
  } else {
    const nativeIcon = iconCache.get(item.path);
    const heroIconHtml = nativeIcon ? `<img src="${nativeIcon}" alt="" />` : svgForItem(item);
    bodyHtml = `
      <div class="preview-hero" style="margin: auto 0;">
        <div class="preview-big-icon" data-icon-path="${escapeHtml(item.path)}">${heroIconHtml}</div>
        <div class="preview-title">${escapeHtml(item.title || data.title)}</div>
        <div class="preview-sub">${escapeHtml(data.file_type)}</div>
      </div>
    `;
  }

  previewPane.innerHTML = `
    ${bodyHtml}
    <div class="meta-table">
      <div class="meta-row">
        <span class="meta-label">Loại</span>
        <span class="meta-value">${escapeHtml(data.file_type)}</span>
      </div>
      <div class="meta-row">
        <span class="meta-label">Kích thước</span>
        <span class="meta-value">${escapeHtml(data.size_text)}</span>
      </div>
      <div class="meta-row">
        <span class="meta-label">Sửa đổi</span>
        <span class="meta-value">${escapeHtml(data.modified_text)}</span>
      </div>
      <div class="meta-row">
        <span class="meta-label">Vị trí</span>
        <span class="meta-value" title="${escapeHtml(data.path)}">${escapeHtml(data.path)}</span>
      </div>
    </div>
  `;
}

async function activateSelected(reveal = false) {
  const item = items[activeIndex];
  if (!item) return;

  if (item.kind === "translate") {
    if (item.path) {
      await invoke("copy_to_clipboard", { text: item.path });
      showToast("Đã sao chép bản dịch!");
    }
    return;
  }

  if (item.kind === "command" && item.confirm && pendingConfirmId !== item.id) {
    pendingConfirmId = item.id;
    schedulePreview();
    showToast("Nhấn Enter lần nữa để xác nhận");
    return;
  }

  pendingConfirmId = null;
  try {
    const msg = await invoke("execute_item", {
      id: item.id,
      path: item.path,
      kind: item.kind,
      reveal,
    });
    if (item.kind === "calculator" || item.id === "cmd:reindex") {
      showToast(msg);
      if (item.id === "cmd:reindex") refreshStats();
    }
  } catch (e) {
    showToast(`Lỗi: ${e}`);
  }
}

input.addEventListener("input", () => runSearch(input.value));

clearBtn.addEventListener("click", () => {
  input.value = "";
  runSearch("");
  input.focus();
});

document.addEventListener("keydown", async (e) => {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    if (items.length) {
      activeIndex = (activeIndex + 1) % items.length;
      pendingConfirmId = null;
      updateActiveClass(true);
      schedulePreview();
    }
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    if (items.length) {
      activeIndex = (activeIndex - 1 + items.length) % items.length;
      pendingConfirmId = null;
      updateActiveClass(true);
      schedulePreview();
    }
  } else if (e.key === "Enter") {
    e.preventDefault();
    activateSelected(e.ctrlKey);
  } else if (e.key === "Tab") {
    e.preventDefault();
    const item = items[activeIndex];
    if (item) {
      try {
        await invoke("copy_to_clipboard", { text: item.path });
        showToast("Đã sao chép");
      } catch {}
    }
  } else if (e.key === "Escape") {
    e.preventDefault();
    if (input.value.trim().length > 0) {
      input.value = "";
      runSearch("");
    } else {
      invoke("hide_window");
    }
  }
});

listen("lumina:focus", () => {
  input.focus();
  input.select();
  refreshStats();
});

listen("lumina:theme", (ev) => {
  applyTheme(ev.payload);
});

invoke("get_config")
  .then((cfg) => applyTheme(cfg.theme))
  .catch(() => {});

refreshStats();
