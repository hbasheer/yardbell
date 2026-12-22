import { html, nothing, render } from "/vendor/lit-html/lit-html.js";
import * as steps from "/dispatch-review.js";
import * as noticed from "/followups.js";

const $ = (id) => document.getElementById(id);
const Shell = window.YardbellShell;
const TRASH = html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"/></svg>`;
let proposals = null;
let followUps = { open: [], decided: [] };
let showing = "all";

Shell.column.innerHTML = '<nav class="col-list" aria-label="Proposals"></nav>';
const mark = Shell.spy();
const loadState = () => Shell.loadState().catch(() => {});

function toast(message, kind = "error") {
  const el = $("toast");
  el.textContent = message;
  el.dataset.kind = kind;
  el.classList.add("show");
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => el.classList.remove("show"), 6000);
}

async function api(method, url, body) {
  const res = await fetch(url, {
    method,
    headers: { Accept: "application/json", ...(body ? { "Content-Type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
  if (res.status === 401) { location.href = "/login"; throw new Error("logged out"); }
  const out = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(out.error || `Request failed (${res.status})`);
  return out;
}

async function remove(p) {
  const waiting = p.status === "pending";
  const sure = await Shell.confirm("Delete this proposal?", waiting ? "It has not run, and it will not." : "Its card goes; what it did stays done.", { confirm: "Delete", danger: true });
  if (!sure) return;
  try {
    await api("DELETE", `/api/proposals/${encodeURIComponent(p.id)}`);
    proposals = proposals.filter((x) => x.id !== p.id);
    draw();
    loadState();
  } catch (err) {
    toast(err.message);
  }
}

async function clearDecided() {
  const sure = await Shell.confirm("Clear every decided proposal and follow-up?", "Ones still waiting for you stay, and so do follow-ups of work that is still going.", { confirm: "Clear", danger: true });
  if (!sure) return;
  try {
    await api("POST", "/api/proposals/clear", {});
    await api("POST", "/api/follow-ups/clear", {});
    await load();
    loadState();
  } catch (err) {
    toast(err.message);
  }
}

function item(p) {
  return steps.stepCard(p, html`<button class="btn quiet danger pr-delete" type="button" title="Delete" aria-label=${`Delete the proposal: ${p.tool}`} @click=${() => remove(p)}>${TRASH}</button>`);
}

function section(id, title, list, action = nothing, draws = item) {
  if (!list.length) return nothing;
  return html`<section class="pr-section" id=${id}><div class="pr-section-head"><h2 class="pr-head">${title}</h2>${action}</div><div class="pr-list">${list.map(draws)}</div></section>`;
}

function columnRow(name, count, id) {
  return count
    ? html`<a class="col-row" href=${`#${id}`} @click=${() => { if (showing !== "all") { showing = "all"; draw(); } }}><span class="col-row-name">${name}</span><span class="col-row-meta">${count}</span></a>`
    : html`<span class="col-row" aria-disabled="true"><span class="col-row-name">${name}</span><span class="col-row-meta">0</span></span>`;
}

function tabs(waiting, followed, decided) {
  const tab = (key, label, count) => html`<button type="button" data-show=${key} aria-pressed=${String(showing === key)} @click=${() => { showing = key; draw(); }}>${label}${count ? html`<span class="seg-count">${count}</span>` : nothing}</button>`;
  return html`<div class="segmented pill-tabs" role="group" aria-label="Show proposals">${tab("all", "All")}${tab("waiting", "Waiting", waiting)}${tab("followups", "Follow-ups", followed)}${tab("decided", "Decided", decided)}</div>`;
}

const EMPTY = {
  all: "Nothing waits for you. Changes that MCP clients ask for land here, and work that agents noticed but did not do.",
  waiting: "Nothing waits for you.",
  followups: "No follow-ups. Work that agents noticed but did not do lands here when their own work is over.",
  decided: "Nothing decided yet.",
};

function draw() {
  if (!proposals) return;
  const waiting = proposals.filter((p) => p.status === "pending");
  const decided = proposals.filter((p) => p.status !== "pending");
  const { open, decided: settled } = followUps;
  const items = (groups) => groups.reduce((n, g) => n + g.items.length, 0);
  const counts = { waiting: waiting.length, followups: items(open), decided: decided.length + items(settled) };
  render(html`${columnRow("Waiting", counts.waiting, "pr-waiting")}${columnRow("Follow-ups", counts.followups, "pr-followups")}${columnRow("Decided", counts.decided, decided.length ? "pr-decided" : "pr-settled")}`, Shell.column.firstElementChild);
  render(tabs(counts.waiting, counts.followups, counts.decided), $("pr-tabs"));
  const shown = (key) => counts[key] && (showing === "all" || showing === key);
  const clear = html`<button class="btn quiet small-link" type="button" id="pr-clear" @click=${clearDecided}>Clear decided</button>`;
  render(Object.keys(counts).some(shown)
    ? html`${shown("waiting") ? section("pr-waiting", "Waiting for you", waiting) : nothing}
      ${shown("followups") ? section("pr-followups", "Follow-ups", open, nothing, noticed.card) : nothing}
      ${shown("decided") ? html`${section("pr-decided", "Decided", decided, clear)}${section("pr-settled", "Decided follow-ups", settled, decided.length ? nothing : clear, noticed.card)}` : nothing}`
    : html`<p class="pr-empty">${EMPTY[showing]}</p>`, $("pr-root"));
  steps.afterDraw();
  mark();
}

// Opening the page, or coming back to it, tells the server the person has seen what waits.
async function load(opened = false) {
  const [asked, found] = await Promise.all([api("GET", `/api/proposals${opened ? "?opened=1" : ""}`), api("GET", "/api/follow-ups")]);
  proposals = asked.proposals;
  followUps = found;
  draw();
}

noticed.setup({
  api,
  toast,
  draw,
  confirm: (...asked) => Shell.confirm(...asked),
  reload: () => load().then(loadState, (err) => toast(err.message)),
});

steps.setup({
  api,
  toast,
  draw,
  termUrl: (machine, name) => `/term/${encodeURIComponent(machine)}/${encodeURIComponent(name)}`,
  short: (path) => path,
  folderOf: () => "",
  conversation: () => "",
  state: () => null,
  loadState: async () => {},
  reload: () => load().catch((err) => toast(err.message)),
  decided: loadState,
  replaceStep(step) {
    const i = proposals.findIndex((p) => p.id === step.id);
    if (i >= 0) proposals[i] = step;
  },
  replaceAt() {},
  addStep() {},
  stepUrl: (e) => `/api/proposals/${encodeURIComponent(e.id)}`,
  builderKey: (e) => `inbox.${e.id}`,
});

// A card being edited keeps its draft; the list refreshes around it.
window.YardbellLive.follow(() => { if (!proposals?.some((p) => steps.isEditing(p.id))) load().catch(() => {}); }, 5000);
document.addEventListener("visibilitychange", () => { if (!document.hidden) load(true).catch(() => {}); });
load(true).catch((err) => toast(err.message));
loadState();
window.YardbellLive.follow(loadState, 10000);
