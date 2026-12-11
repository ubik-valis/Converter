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
  const review = el.querySelector(".review");
  notes.hidden = true;
  reveal.hidden = true;
  review.hidden = true;
  if (item.state === "waiting") status.textContent = t.waiting;
  if (item.state === "working") status.textContent = item.reading ? t.reading(item.reading.page, item.reading.pages) : t.working;
  if (item.state === "failed") status.textContent = item.error;
  delete el.dataset.quality;
  el.toggleAttribute("data-problem", item.state === "failed" || (item.state === "done" && item.result.quality !== "good"));
  if (item.state === "done") {
    const r = item.result;
    el.dataset.quality = r.quality;
    const verdict = { good: t.done, check: t.doneCheck, poor: t.donePoor }[r.quality] || t.done;
    const title = r.title && r.title + ".pdf" !== item.name ? r.title : "";
    status.textContent = [verdict, title, t.doneDetail(r.chapters, r.images)].filter(Boolean).join(" · ");
    notes.open = r.quality === "poor";
    reveal.hidden = false;
    review.hidden = false;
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
  const count = (f) => items.filter(f).length;
  const s = {
    total: items.length,
    done: count((i) => i.state === "done"),
    check: count((i) => i.state === "done" && i.result.quality !== "good"),
    failed: count((i) => i.state === "failed"),
  };
  $("summary").textContent = items.length > 1 ? t.summary(s) : "";
  const open = count((i) => i.state === "waiting" || i.state === "working");
  $("progress").hidden = open === 0 || items.length < 2;
  $("progress").value = items.length ? (s.done + s.failed) / items.length : 0;
  const problems = s.check + s.failed;
  if (!problems) setProblemsOnly(false);
  $("problems").hidden = problems === 0 || problems === items.length;
}

function setProblemsOnly(on) {
  $("problems").setAttribute("aria-pressed", String(on));
  $("list").classList.toggle("only-problems", on);
}

function add(found) {
  const { path, root } = found;
  if (items.some((i) => i.path === path && (i.state === "waiting" || i.state === "working"))) return;
  const el = $("row").content.firstElementChild.cloneNode(true);
  const item = { id: nextId++, path, root, name: found.name || baseName(path), state: "waiting", el };
  el.querySelector(".name").title = path;
  el.querySelector(".reveal").textContent = t.reveal;
  el.querySelector(".reveal").addEventListener("click", () => tauri.opener.revealItemInDir(item.result.output));
  el.querySelector(".review").textContent = t.review;
  el.querySelector(".review").addEventListener("click", () => openReview(item));
  const remove = el.querySelector(".remove");
  remove.setAttribute("aria-label", t.remove(item.name));
  remove.addEventListener("click", () => {
    if (item.state === "working") {
      // Stop it; the row goes when the conversion has let go.
      item.cancelled = true;
      tauri.core.invoke("cancel");
      return;
    }
    forget(item);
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

function notice(text) {
  $("notice").textContent = text;
  $("notice").hidden = !text;
  if (text) announce(text);
}

/** Files are taken as they are; folders are searched for PDFs by the backend. */
async function addAll(paths) {
  if (!paths || !paths.length) return;
  notice(t.searching);
  let dropped;
  try {
    dropped = await tauri.core.invoke("dropped", { paths });
  } catch {
    dropped = { found: paths.map((path) => ({ path, name: baseName(path), root: null })), empty: [] };
  }
  notice(dropped.empty.map(t.emptyFolder).join(" "));
  for (const f of dropped.found) add(f);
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
      item.result = await tauri.core.invoke("convert", { input: item.path, outDir, root: item.root });
      item.state = "done";
      announce(t.announceDone(item.name));
    } catch (e) {
      if (item.cancelled) {
        items.splice(items.indexOf(item), 1);
        item.el.remove();
        announce(t.announceStopped(item.name));
        refresh();
        continue;
      }
      item.state = "failed";
      item.error = t.err[e && e.code] || t.err.internal;
      announce(t.announceFail(item.name));
    }
    render(item);
    refresh();
  }
  busy = false;
}

// While the pages of a scan are read, say which one.
if (tauri) {
  tauri.event.listen("reading", (e) => {
    const item = items.find((i) => i.state === "working");
    if (!item) return;
    item.reading = e.payload;
    render(item);
  });
}

// --- review and fix ----------------------------------------------------------------

/** The book being reviewed: its list item, pending kind changes, chosen cover. */
let reviewing = null;

function forget(item) {
  if (item.result && tauri) tauri.core.invoke("forget", { id: item.result.id });
}

const kindOf = (el) => (el.dataset.kind === "p" ? 0 : Number(el.dataset.kind.slice(1)));

function showView(review) {
  $("review").hidden = !review;
  $("files").hidden = review;
  document.querySelector("body > .bar").hidden = review;
  document.querySelector(".foot").hidden = review;
}

function select(el) {
  const book = $("book");
  book.querySelector(".selected")?.classList.remove("selected");
  reviewing.selected = el;
  el?.classList.add("selected");
  for (const chip of document.querySelectorAll(".chip")) {
    chip.disabled = !el;
    chip.setAttribute("aria-pressed", String(!!el && kindOf(el) === Number(chip.dataset.kind)));
  }
}

function setKind(el, kind) {
  if (kindOf(el) === kind) return el;
  const tag = kind === 0 ? "p" : `h${kind}`;
  const next = document.createElement(tag);
  next.append(...el.childNodes);
  next.dataset.b = el.dataset.b;
  next.dataset.kind = tag;
  el.replaceWith(next);
  reviewing.kinds.set(Number(next.dataset.b), kind);
  reviewing.dirty = true;
  buildOutline();
  return next;
}

function buildOutline() {
  const heads = [...$("book").querySelectorAll("[data-kind^='h']")];
  $("outline-empty").hidden = heads.length > 0;
  $("outline").replaceChildren(
    ...heads.map((h) => {
      const li = document.createElement("li");
      const level = kindOf(h);
      li.className = `lvl${Math.min(level, 4)}`;
      const jump = Object.assign(document.createElement("button"), { type: "button", className: "jump", textContent: h.textContent });
      jump.addEventListener("click", () => {
        h.scrollIntoView({ block: "center" });
        select(h);
      });
      const pick = document.createElement("select");
      pick.setAttribute("aria-label", t.kindFor(h.textContent));
      const levels = level > 3 ? [0, 1, 2, 3, level] : [0, 1, 2, 3];
      for (const k of levels) pick.append(new Option(k <= 3 ? t.kindNames[k] : `${t.kindNames[1].replace("1", "")}${k}`, k, false, k === level));
      pick.addEventListener("change", () => select(setKind(h, Number(pick.value))));
      li.append(jump, pick);
      return li;
    }),
  );
}

function buildCovers(review) {
  const choice = (asset, label, src) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "cover" });
    b.setAttribute("aria-label", label);
    b.setAttribute("aria-pressed", String(reviewing.cover === asset));
    if (src) b.append(Object.assign(document.createElement("img"), { src, alt: "" }));
    else b.textContent = label;
    b.addEventListener("click", () => {
      reviewing.cover = asset;
      reviewing.dirty = true;
      for (const o of $("covers").children) o.setAttribute("aria-pressed", String(o === b));
    });
    return b;
  };
  $("cover-set").hidden = review.covers.length === 0;
  $("covers").replaceChildren(choice(null, t.noCover), ...review.covers.map((c, n) => choice(c.asset, t.coverN(n + 1), c.src)));
}

async function openReview(item) {
  const review = await tauri.core.invoke("review", { id: item.result.id });
  reviewing = { item, kinds: new Map(), cover: review.cover, dirty: false, selected: null };
  $("f-title").value = review.title;
  $("f-author").value = review.author;
  $("f-language").value = review.language;
  // The fragment comes from the app's own backend, which escapes all text.
  $("book").innerHTML = review.html;
  $("book").scrollTop = 0;
  buildCovers(review);
  buildOutline();
  select(null);
  showView(true);
  $("review-back").focus();
}

function closeReview() {
  showView(false);
  $("book").replaceChildren();
  $("covers").replaceChildren();
  reviewing?.item.el.querySelector(".review").focus();
  reviewing = null;
}

$("book").addEventListener("click", (event) => {
  const el = event.target.closest("[data-kind]");
  if (el && reviewing) select(el);
});

for (const chip of document.querySelectorAll(".chip")) {
  chip.textContent = t.kindNames[Number(chip.dataset.kind)];
  chip.addEventListener("click", () => reviewing?.selected && select(setKind(reviewing.selected, Number(chip.dataset.kind))));
}

$("details").addEventListener("input", () => { if (reviewing) reviewing.dirty = true; });
$("details").addEventListener("submit", (event) => event.preventDefault());

$("review-back").addEventListener("click", () => {
  if (reviewing?.dirty) $("discard").showModal();
  else closeReview();
});
$("discard").addEventListener("close", () => {
  if ($("discard").returnValue === "discard") closeReview();
});

$("review-save").addEventListener("click", async () => {
  if (!$("details").reportValidity()) return;
  const { item } = reviewing;
  const changes = {
    title: $("f-title").value,
    author: $("f-author").value,
    language: $("f-language").value,
    cover: reviewing.cover,
    kinds: [...reviewing.kinds.entries()],
  };
  try {
    item.result = await tauri.core.invoke("save_review", { id: item.result.id, changes });
    render(item);
    closeReview();
    announce(t.saved(item.name));
  } catch {
    announce(t.saveFailed);
    $("review-save").textContent = t.saveFailed;
    setTimeout(() => { $("review-save").textContent = t.save; }, 4000);
  }
});

// --- controls ------------------------------------------------------------------

function showDest() {
  $("dest-label").textContent = outDir ? baseName(outDir) : t.destSame;
  $("dest").title = outDir || "";
}

$("drop").addEventListener("click", async () => {
  const picked = await tauri.dialog.open({ multiple: true, filters: [{ name: "PDF", extensions: ["pdf"] }] });
  addAll(Array.isArray(picked) ? picked : picked ? [picked] : []);
});

$("pick-folder").addEventListener("click", async () => {
  const dir = await tauri.dialog.open({ directory: true, recursive: true });
  if (typeof dir === "string") addAll([dir]);
});

$("problems").addEventListener("click", () => setProblemsOnly($("problems").getAttribute("aria-pressed") !== "true"));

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
    forget(item);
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
