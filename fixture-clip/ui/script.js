"use strict";

const $ = id => document.getElementById(id);
const viewport = $("viewport");
const entries = $("entries");
const rail = $("rail");
const thumb = $("thumb");
const query = $("query");
const filter = $("filter");
const types = $("types");
const options = $("options");
const settingsMenu = $("settingsMenu");
const clearDialog = $("clearDialog");
const updateOption = $("updateOption");
const updateBadge = $("updateBadge");
const filterLabels = { all: "Все записи", text: "Текст", image: "Картинки", file: "Файлы", queue: "Очередь" };
const kindLabels = { text: "Текст", image: "Изображение", file: "Файл" };
const dateFormat = new Intl.DateTimeFormat("ru", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
const countRules = new Intl.PluralRules("ru");
const plural = {one:"запись",few:"записи",many:"записей",other:"записей"};
const noMotion = matchMedia("(prefers-reduced-motion: reduce)");
const send = data => window.ipc?.postMessage(JSON.stringify(data));
let rows = [];
let selected = 0;
let listNodes = new Map();
let visibleSignature = "";
let previewFrame = 0;
let searchTimer = 0;
let frame = 0;
let target = 0;
let previous = 0;
let dragOffset = null;
let view = "all";
let queueSize = 0;

function icon(className, label) {
  const button = document.createElement("button");
  button.className = className;
  button.setAttribute("aria-label", label);
  const mark = document.createElement("i");
  mark.setAttribute("aria-hidden", "true");
  button.append(mark);
  return button;
}

function rowNode(row) {
  const cell = document.createElement("article");
  cell.className = "entry";
  cell.dataset.id = row.id;
  const pick = document.createElement("button");
  pick.className = "pick";
  const copy = document.createElement("span");
  copy.className = "row-copy";
  const title = document.createElement("span");
  title.className = "row-title";
  title.textContent = row.title;
  const meta = document.createElement("span");
  meta.className = "row-meta";
  const when = row.time > 0 ? dateFormat.format(new Date(row.time * 1000)) : "";
  const type = row.kind === "image" ? "" : kindLabels[row.kind];
  meta.textContent = [type, when, row.pinned ? "Закреплено" : ""].filter(Boolean).join("  ·  ");
  copy.append(title, meta);
  pick.append(copy);
  if (row.kind === "image") {
    const asset = document.createElement("span");
    asset.className = "asset";
    asset.setAttribute("aria-hidden", "true");
    pick.append(asset);
  }
  pick.addEventListener("click", () => send({action:"copy",id:row.id}));
  const more = icon("icon options row-more", "Действия с записью");
  const openMenu = point => send({action:"entry_menu",id:row.id,x:Math.round(point.x),y:Math.round(point.y)});
  more.addEventListener("click", () => {
    const box = more.getBoundingClientRect();
    openMenu({x:box.right,y:box.bottom});
  });
  cell.addEventListener("contextmenu", event => {
    event.preventDefault();
    openMenu({x:event.clientX,y:event.clientY});
  });
  cell.append(pick, more);
  return cell;
}

function meter() {
  const max = viewport.scrollHeight - viewport.clientHeight;
  const track = rail.clientHeight || viewport.clientHeight - 8;
  const size = Math.min(track, Math.max(27, track * viewport.clientHeight / Math.max(1, viewport.scrollHeight)));
  return { max, track, size };
}

function updateThumb() {
  const { max, track, size } = meter();
  rail.hidden = max < 1;
  if (max < 1) return;
  thumb.style.height = size + "px";
  thumb.style.transform = "translateY(" + ((track - size) * viewport.scrollTop / max) + "px)";
}

function queuePreviews() {
  if (previewFrame) return;
  previewFrame = requestAnimationFrame(() => {
    previewFrame = 0;
    const stride = entries.children[1]?.offsetTop - entries.children[0]?.offsetTop || 58;
    const first = Math.max(0, Math.floor(viewport.scrollTop / stride) - 1);
    const wanted = rows.slice(first, first + Math.ceil(viewport.clientHeight / stride) + 3).filter(row => row.kind === "image").map(row => row.id);
    const signature = wanted.join(",");
    if (signature !== visibleSignature) {
      visibleSignature = signature;
      send({action:"previews", ids:wanted});
    }
  });
}

function stopMotion() {
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
  target = viewport.scrollTop;
}

function step(now) {
  const value = viewport.scrollTop;
  const delta = target - value;
  const dt = Math.min(0.06, Math.max(0.008, (now - previous) / 1000));
  previous = now;
  const movement = delta * (1 - Math.exp(-dt * 24));
  if (Math.abs(delta) <= 1.0) {
    viewport.scrollTop = target;
    frame = 0;
    return;
  }
  viewport.scrollTop = value + Math.sign(movement) * Math.max(1, Math.abs(movement));
  frame = requestAnimationFrame(step);
}

viewport.addEventListener("wheel", event => {
  const {max} = meter();
  if (max <= 0 || !event.deltaY || event.ctrlKey) return;
  event.preventDefault();
  const amount = event.deltaMode === 1 ? event.deltaY * 19
    : event.deltaMode === 2 ? event.deltaY * viewport.clientHeight : event.deltaY;
  if (!frame) target = viewport.scrollTop;
  target = Math.min(max, Math.max(0, target + amount));
  if (noMotion.matches) {
    viewport.scrollTop = target;
  } else if (!frame) {
    previous = performance.now() - 15;
    frame = requestAnimationFrame(step);
  }
}, {passive:false});

viewport.addEventListener("scroll", () => { updateThumb(); queuePreviews(); }, {passive:true});
new ResizeObserver(() => { updateThumb(); queuePreviews(); }).observe(viewport);

rail.addEventListener("pointerdown", event => {
  if (event.button !== 0) return;
  stopMotion();
  const {max, track, size} = meter();
  const y = event.clientY - rail.getBoundingClientRect().top;
  const offset = y - (track - size) * viewport.scrollTop / Math.max(max, 1);
  dragOffset = offset >= 0 && offset <= size ? offset : size / 2;
  rail.setPointerCapture(event.pointerId);
  rail.dataset.drag = "";
  dragTo(event.clientY);
});

function dragTo(y) {
  if (dragOffset === null) return;
  const {max, track, size} = meter();
  const p = y - rail.getBoundingClientRect().top - dragOffset;
  viewport.scrollTop = Math.max(0, Math.min(1, p / Math.max(track - size, 1))) * max;
}
rail.addEventListener("pointermove", e => dragTo(e.clientY));
rail.addEventListener("lostpointercapture", () => { dragOffset = null; delete rail.dataset.drag; });

function markSelected(next, reveal) {
  const old = rows[selected];
  if (old) listNodes.get(old.id)?.removeAttribute("data-selected");
  selected = Math.min(Math.max(0, next), Math.max(0, rows.length - 1));
  const row = rows[selected];
  if (!row) return;
  const node = listNodes.get(row.id);
  if (!node) return;
  node.dataset.selected = "";
  if (reveal) {
    stopMotion();
    node.scrollIntoView({block:"nearest"});
  }
}

function toggleTypes(open) {
  types.hidden = !open;
  filter.setAttribute("aria-expanded", String(open));
  if (open) (types.querySelector('[aria-checked="true"]') || types.firstElementChild)?.focus();
}
function toggleSettings(open) {
  settingsMenu.hidden = !open;
  options.setAttribute("aria-expanded", String(open));
  if (open) {
    toggleTypes(false);
    send({action:"settings"});
    settingsMenu.querySelector("button").focus();
  }
}
function updateFilters() {
  $("filterLabel").textContent = view === "queue" && queueSize ? "Очередь " + queueSize : filterLabels[view];
  const frag = document.createDocumentFragment();
  for (const [value, name] of Object.entries(filterLabels)) {
    const b = document.createElement("button");
    b.type = "button";
    b.role = "menuitemradio";
    b.setAttribute("aria-checked", String(value === view));
    b.textContent = name + (value === "queue" && queueSize ? " · " + queueSize : "");
    b.addEventListener("click", () => {
      toggleTypes(false);
      filter.focus();
      send({action:"filter",view:value});
    });
    frag.append(b);
  }
  types.replaceChildren(frag);
}

for (const [trigger, menu, toggle] of [[filter, types, toggleTypes], [options, settingsMenu, toggleSettings]]) {
  trigger.setAttribute("aria-controls", menu.id);
  trigger.addEventListener("click", () => toggle(menu.hidden));
  trigger.addEventListener("keydown", event => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      toggle(true);
    }
  });
  menu.addEventListener("keydown", event => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const buttons = Array.from(menu.querySelectorAll("button"));
      const next = buttons.indexOf(document.activeElement) + (event.key === "ArrowDown" ? 1 : -1);
      buttons[(next + buttons.length) % buttons.length]?.focus();
    } else if (event.key === "Tab") {
      trigger.focus();
      toggle(false);
    }
  });
}
document.addEventListener("pointerdown", event => {
  if (!types.hidden && !event.target.closest(".filter")) toggleTypes(false);
  if (!settingsMenu.hidden && !settingsMenu.contains(event.target) && !options.contains(event.target)) toggleSettings(false);
});
$("titlebar").addEventListener("pointerdown", event => {
  if (event.button === 0 && !event.target.closest(".title-actions")) send({action:"drag"});
});
settingsMenu.addEventListener("click", event => {
  const setting = event.target.closest("[data-setting]")?.dataset.setting;
  if (!setting) return;
  if (setting === "clear") {
    toggleSettings(false);
    options.focus();
    clearDialog.returnValue = "";
    clearDialog.showModal();
  } else {
    send({action:"change_setting",setting});
  }
});
clearDialog.addEventListener("close", () => {
  if (clearDialog.returnValue === "clear") send({action:"change_setting",setting:"clear"});
});
for (const button of [updateOption, updateBadge]) {
  button.addEventListener("click", () => {
    if (updateOption.getAttribute("aria-disabled") !== "true") send({action:"update"});
  });
}
$("close").addEventListener("click", () => send({action:"close"}));
document.addEventListener("contextmenu", event => event.preventDefault());
query.addEventListener("input", () => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => send({action:"search",query:query.value}), 35);
});
document.addEventListener("keydown", event => {
  if (clearDialog.open) return;
  if (event.key === "Escape") {
    event.preventDefault();
    if (!settingsMenu.hidden) {
      toggleSettings(false);
      options.focus();
    } else if (!types.hidden) {
      toggleTypes(false);
      filter.focus();
    } else send({action:"close"});
  } else if (event.ctrlKey && event.key.toLowerCase() === "f") {
    event.preventDefault();
    query.focus();
    query.select();
  } else if (types.hidden && (document.activeElement === query || event.target.classList.contains("pick"))) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "PageDown" || event.key === "PageUp") {
      event.preventDefault();
      markSelected(selected + ({ArrowDown:1,ArrowUp:-1,PageDown:5,PageUp:-5}[event.key]),true);
      if (event.target.classList.contains("pick")) listNodes.get(rows[selected]?.id)?.querySelector(".pick").focus({preventScroll:true});
    } else if (event.key === "Enter" && event.target === query && rows[selected]) {
      event.preventDefault();
      send({action:"copy",id:rows[selected].id});
    }
  }
});

window.buffer = {
  update(state) {
    updateOption.querySelector("span").textContent = state.label;
    updateOption.querySelector("small").textContent = state.version;
    updateOption.setAttribute("aria-disabled", String(state.busy));
    const show = state.ready || (state.busy && !updateBadge.hidden);
    updateBadge.hidden = !show;
    updateBadge.textContent = state.label;
    updateBadge.disabled = state.busy;
    $("hint").hidden = show;
  },
  settings(state) {
    for (const [setting, checked] of Object.entries({win_v:state.win_v,startup:state.startup,pause:state.paused})) {
      settingsMenu.querySelector(`[data-setting="${setting}"]`).setAttribute("aria-checked", String(checked));
    }
  },
  status(message, queueShortcut) {
    const hint = $("hint");
    if (message) hint.textContent = message;
    else if (view === "queue" && queueShortcut) hint.textContent = "Ctrl+Alt+B · следующая запись";
    else {
      const shortcut = document.createElement("kbd");
      shortcut.textContent = "Enter";
      hint.replaceChildren(shortcut, document.createTextNode(" скопировать"));
    }
  },
  paint(state) {
    const old = rows[selected]?.id;
    const offset = state.reset ? 0 : viewport.scrollTop;
    rows = state.rows;
    view = state.view;
    queueSize = state.queue;
    if (state.open) {
      clearTimeout(searchTimer);
      query.value = "";
      toggleTypes(false);
      toggleSettings(false);
      if (clearDialog.open) clearDialog.close("cancel");
      query.focus({preventScroll:true});
    }
    updateFilters();
    const frag = document.createDocumentFragment();
    listNodes = new Map();
    for (const row of rows) {
      const node = rowNode(row);
      listNodes.set(row.id,node);
      frag.append(node);
    }
    entries.replaceChildren(frag);
    $("empty").hidden = rows.length > 0;
    $("emptyTitle").textContent = query.value ? "Совпадений нет" : view === "queue" ? "Очередь пуста" : "Нет записей";
    $("emptyHint").textContent = query.value ? "Попробуй другой запрос." : view === "queue" ? "Добавляй записи через меню строки." : "Скопируй текст, изображение или файл.";
    $("count").textContent = rows.length ? rows.length + " " + plural[countRules.select(rows.length)] : "";
    stopMotion();
    viewport.scrollTop = offset;
    markSelected(state.reset ? 0 : Math.max(0, rows.findIndex(row => row.id === old)),false);
    this.status(state.status,state.queueKey);
    visibleSignature = "reset";
    updateThumb();
    queuePreviews();
  },
  previews(results) {
    for (const [id, data] of results) {
      const asset = listNodes.get(id)?.querySelector(".asset");
      if (!asset || asset.firstChild || !data) continue;
      const image = document.createElement("img");
      image.alt = "";
      image.src = data;
      asset.append(image);
    }
  }
};
send({action:"ready"});
