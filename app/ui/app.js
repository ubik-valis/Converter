"use strict";

const lang = (navigator.language || "en").toLowerCase().startsWith("de") ? "de" : "en";
const t = window.STRINGS[lang];
const tauri = window.__TAURI__;
const $ = (id) => document.getElementById(id);

document.documentElement.lang = lang;
for (const el of document.querySelectorAll("[data-t]")) el.textContent = t[el.dataset.t];
for (const el of document.querySelectorAll("[data-t-label]")) {
  el.setAttribute("aria-label", t[el.dataset.tLabel]);
  el.title = t[el.dataset.tLabel];
}

// --- state -------------------------------------------------------------------

/** @type {{id:number, path:string, name:string, state:"waiting"|"working"|"done"|"failed", result?:any, error?:string, el:HTMLElement}[]} */
const items = [];
let nextId = 1;
let busy = false;
let outDir = null;

const baseName = (path) => path.split(/[\\/]/).pop();
const announce = (text) => { $("live").textContent = text; };

// --- rendering ---------------------------------------------------------------

function render(item) {
  const el = item.el;
  el.dataset.state = item.state;
  el.querySelector(".name").textContent = item.name;
  const status = el.querySelector(".status");
  const notes = el.querySelector(".notes");
  const reveal = el.querySelector(".reveal");
  notes.hidden = true;
  reveal.hidden = true;
  if (item.state === "waiting") status.textContent = t.waiting;
  if (item.state === "working") status.textContent = t.working;
  if (item.state === "failed") status.textContent = item.error;
  if (item.state === "done") {
    const r = item.result;
    const title = r.title && r.title + ".pdf" !== item.name ? r.title : "";
    status.textContent = [t.done, title, t.doneDetail(r.chapters, r.images)].filter(Boolean).join(" · ");
    reveal.hidden = false;
    if (r.warnings.length) {
      notes.hidden = false;
      notes.querySelector("summary").textContent = t.notes(r.warnings.length);
      const ul = notes.querySelector("ul");
      ul.replaceChildren(...r.warnings.map((w) => Object.assign(document.createElement("li"), { textContent: w })));
    }
  }
}

function refresh() {
  $("list-wrap").hidden = items.length === 0;
  document.body.classList.toggle("has-items", items.length > 0);
  $("clear").hidden = !items.some((i) => i.state === "done" || i.state === "failed");
}

function add(path) {
  if (items.some((i) => i.path === path && (i.state === "waiting" || i.state === "working"))) return;
  const el = $("row").content.firstElementChild.cloneNode(true);
  const item = { id: nextId++, path, name: baseName(path), state: "waiting", el };
  el.querySelector(".reveal").textContent = t.reveal;
  el.querySelector(".reveal").addEventListener("click", () => tauri.opener.revealItemInDir(item.result.output));
  const remove = el.querySelector(".remove");
  remove.setAttribute("aria-label", t.remove(item.name));
  remove.addEventListener("click", () => {
    if (item.state === "working") return;
    items.splice(items.indexOf(item), 1);
    el.remove();
    refresh();
  });
  if (!/\.pdf$/i.test(path)) {
    item.state = "failed";
    item.error = t.err.notpdf;
  }
  items.push(item);
  $("list").append(el);
  render(item);
}

function addAll(paths) {
  for (const p of paths || []) add(p);
  refresh();
  work();
}

// --- converting, one file at a time --------------------------------------------

async function work() {
  if (busy) return;
  busy = true;
  for (let item; (item = items.find((i) => i.state === "waiting")); ) {
    item.state = "working";
    render(item);
    try {
      item.result = await tauri.core.invoke("convert", { input: item.path, outDir });
      item.state = "done";
      announce(t.announceDone(item.name));
    } catch (e) {
      item.state = "failed";
      item.error = t.err[e && e.code] || t.err.internal;
      announce(t.announceFail(item.name));
    }
    render(item);
    refresh();
  }
  busy = false;
}

// --- controls ------------------------------------------------------------------

function showDest() {
  $("dest-label").textContent = outDir ? baseName(outDir) : t.destSame;
  $("dest").title = outDir || "";
}

$("drop").addEventListener("click", async () => {
  const picked = await tauri.dialog.open({ multiple: true, filters: [{ name: "PDF", extensions: ["pdf"] }] });
  addAll(Array.isArray(picked) ? picked : picked ? [picked] : []);
});

$("dest").addEventListener("click", async () => {
  // A second click on a chosen folder goes back to the default.
  if (outDir) {
    outDir = null;
  } else {
    const dir = await tauri.dialog.open({ directory: true });
    if (typeof dir === "string") outDir = dir;
  }
  showDest();
});

$("clear").addEventListener("click", () => {
  for (const item of items.filter((i) => i.state === "done" || i.state === "failed")) {
    items.splice(items.indexOf(item), 1);
    item.el.remove();
  }
  refresh();
});

$("about-open").addEventListener("click", () => $("about").showModal());

const pub = window.PUBLISHER;
if (pub && pub.name) {
  $("publisher").hidden = false;
  $("publisher-text").textContent = [pub.name, pub.address, pub.email, pub.website].filter(Boolean).join("\n");
}

showDest();
refresh();

if (tauri) {
  tauri.core.invoke("version").then((v) => { $("version").textContent = v; });
  tauri.webview.getCurrentWebview().onDragDropEvent((event) => {
    const kind = event.payload.type;
    const over = kind === "enter" || kind === "over";
    document.body.classList.toggle("dragging", over);
    $("drop").querySelector(".drop-title").textContent = over ? t.dropNow : t.dropTitle;
    if (kind === "drop") addAll(event.payload.paths);
  });
}
