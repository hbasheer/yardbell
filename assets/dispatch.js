import { html, nothing, render } from "/vendor/lit-html/lit-html.js";
import * as steps from "/dispatch-review.js";
import * as pulls from "/dispatch-pull.js";
import * as scans from "/dispatch-scan.js";
import * as groups from "/dispatch-group.js";
import { lineKey, progressBar, progressLine, progressStrip, sessionKey, STANDINGS } from "/dispatch-progress.js";
import * as noticed from "/followups.js";
import { openHistory, proposedPrompt } from "/dispatch-tasks.js";
import { repeat } from "/vendor/lit-html/directives/repeat.js";
import { composer } from "/composer.js";
import { sizeText, toBase64 } from "/attachments.js";
import { markdown } from "/markdown.js";
import { dictation, speaker, spoken } from "/voice.js";

const $ = (id) => document.getElementById(id);
const Nav = window.YardbellShell;
const form = $("dispatch-form");
const input = $("dispatch-input");
const log = $("dispatch-log");
const narrow = window.matchMedia("(max-width: 900px)");
let current = new URLSearchParams(location.search).get("c");
let conversations = [];
let busy = false;
let events = [];
let shownEvents = 0;
let shownUpdated = "";
let tracked = [];
let progress = [];
let allProgress = false;
let followUps = [];
let lastState = null;
let savedTasks = [];
let answers = new Map();
const screens = new Set();
let view = 0;
let trigger = null;
let triggerInfo = null;
let backend = "claude";
let runsOn = null;

const AGENTS = { claude: "Claude Code", codex: "Codex", gemini: "Gemini CLI", opencode: "opencode" };
const MODEL_FIELD = { claude: "model", codex: "codex_model", gemini: "gemini_model", opencode: "opencode_model" };
const CLAUDE_MODELS = { sonnet: "Sonnet", opus: "Opus", haiku: "Haiku" };

let editingTask = null;

const SESSION_STATES = {
  blocked: { badge: "blocked", word: "Waiting for you", hint: "The session is asking something. Pick an answer below or open it." },
  idle: { badge: "", word: "Stopped", hint: "Finished, or waiting for the next step." },
  ended: { badge: "", word: "Ended", hint: "The session is gone." },
};
const PAST = { blocked: "Asked you something", idle: "Stopped", ended: "Closed" };

const intro = () => html`<div class="dispatch-intro">
  <h2>What should your agents work on?</h2>
  <p>Describe a task in plain words. Dispatch finds the machine that has the repository and the most room, and offers to start an agent there. You approve each step before it runs, unless Settings lets Dispatch go ahead on its own.</p>
  <p class="help">Dispatch runs ${runsOnText(backend)} on this machine with Yardbell's own tools. It can start, read and answer sessions, but never edits files itself.</p>
  <p class="help">Type <kbd>/</kbd> to use one of your tasks, or <kbd>@</kbd> to name a machine, session or folder.</p>
</div>`;

const LABELS = {
  list_machines: "Checked machines",
  list_sessions: "Checked sessions",
  list_folders: "Looked for the repository",
  read_session: "Read a session",
  list_integrations: "Checked integrations",
  list_integration_tools: "Looked at an integration's tools",
  read_integration: "Read from an integration",
};

const ICONS = {
  edit: html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13l.6-2.6L10.8 3.2a1.4 1.4 0 0 1 2 2L5.6 12.4z"/></svg>`,
  close: html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8"/></svg>`,
  trigger: html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8.5" r="5"/><path d="M8 6v2.5l1.8 1.2M6.5 2h3"/></svg>`,
  pipeline: html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><circle cx="3.5" cy="8" r="1.5"/><circle cx="8" cy="8" r="1.5"/><circle cx="12.5" cy="8" r="1.5"/><path d="M5 8h1.5M9.5 8H11"/></svg>`,
};

function toast(message, kind = "error") {
  const el = $("toast");
  el.textContent = message;
  el.dataset.kind = kind;
  el.classList.add("show");
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => el.classList.remove("show"), 5000);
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

function ago(stamp) {
  const secs = Math.max(0, (Date.now() - Date.parse(stamp)) / 1000);
  if (secs < 60) return "just now";
  if (secs < 3600) return `${Math.floor(secs / 60)} min ago`;
  if (secs < 86400) return `${Math.floor(secs / 3600)} h ago`;
  return new Date(stamp).toLocaleDateString();
}

function convoItem(c) {
  const selected = c.id === current;
  return html`<li class="convo ${selected ? "selected" : ""}">
    <a href="/dispatch?c=${c.id}" aria-current=${selected ? "true" : nothing} @click=${(e) => switchTo(e, c)}>
      <span class="convo-title">${c.title}</span>
      <span class="convo-meta">${pipelined.has(c.id) ? html`<span class="convo-trigger" title="A pipeline run" aria-label="A pipeline run">${ICONS.pipeline}</span>` : nothing}${c.trigger ? html`<span class="convo-trigger" title="Started by the trigger ${c.trigger}" aria-label="Started by a trigger">${ICONS.trigger}</span>` : nothing}${c.busy ? html`<span class="dot ok"></span>working` : c.waiting ? html`<span class="dot warn"></span>${c.waiting} waiting for you` : ago(c.updated)}</span>
    </a>
    <button class="btn quiet danger delete" type="button" aria-label="Delete ${c.title}" title="Delete" @click=${() => deleteConvo(c)}>${ICONS.close}</button>
  </li>`;
}

function renderList() {
  $("clear-all").hidden = !conversations.length;
  countTab("convos", conversations.length);
  const open = conversations.find((c) => c.id === current);
  render(html`${open?.trigger ? html`<span class="convo-trigger" title="Started by the trigger ${open.trigger}" aria-label="Started by a trigger">${ICONS.trigger}</span>` : nothing}${open?.title || "New conversation"}`, $("chat-title"));
  render(conversations.length
    ? repeat(conversations, (c) => c.id, convoItem)
    : html`<li><p class="convo-empty">No conversations yet.</p></li>`, $("convo-list"));
}

function switchTo(e, c) {
  e.preventDefault();
  if (busy && c.id !== current) {
    toast("This conversation is still working. Stop it or wait, then switch.");
    return;
  }
  open(c.id);
}

async function deleteConvo(c) {
  if (!(await Nav.confirm("Delete this conversation?", c.title, { confirm: "Delete", danger: true }))) return;
  try {
    await api("POST", `/dispatch/conversations/${encodeURIComponent(c.id)}/delete`, {});
    await loadList();
    if (c.id === current) open(null);
  } catch (err) {
    toast(err.message);
  }
}

// Conversations a pipeline run keeps, one per run, get its mark in the list.
let pipelined = new Set();

async function loadList() {
  const [list, pipeline] = await Promise.all([
    api("GET", "/dispatch/conversations"),
    api("GET", "/api/runs").catch(() => ({ runs: [] })),
  ]);
  conversations = list;
  pipelined = new Set(pipeline.runs.map((r) => r.conversation).filter(Boolean));
  compose.keep(conversations.map((c) => c.id));
  renderList();
}

function scrollDown() {
  const s = scroller();
  s.scrollTo({ top: s.scrollHeight });
  window.scrollTo({ top: document.body.scrollHeight });
}

function target(input) {
  const where = [input?.machine, input?.folder || input?.path, input?.branch, input?.server, input?.tool].filter(Boolean);
  return where.length ? ` · ${where.join(" · ")}` : "";
}

function short(path) {
  return String(path ?? "").replace(/^\/(home|Users)\/[^/]+(?=\/|$)/, "~");
}

function folderOf(path) {
  return String(path ?? "").replace(/\/+$/, "").split("/").pop() || path;
}

function termUrl(machine, name) {
  return `/term/${encodeURIComponent(machine)}/${encodeURIComponent(name)}`;
}

// A question with a preview draws the preview box beside the choices. Conversations saved before
// the server cut labels there still carry the box, so it is cut here too.
function optionLabel(label) {
  return String(label).split(/ {3}|[─-╿]/)[0].trim() || label;
}

// Rules drawn across the terminal carry no text and are the widest lines on screen, and the
// agent's own left margin only pushes every line right.
function readable(screen) {
  const lines = String(screen).split("\n")
    .filter((l) => !/^[\s─-╿]+$/.test(l) || !l.trim())
    .map((l) => l.replace(/\s*[│┃]?\s*$/, ""))
    .filter((l, i, all) => l.trim() || (i > 0 && all[i - 1].trim()));
  const indents = lines.filter((l) => l.trim()).map((l) => l.match(/^ */)[0].length);
  const cut = indents.length ? Math.min(...indents) : 0;
  return lines.map((l) => l.slice(cut)).join("\n").replace(/^\n+|\n+$/g, "");
}

// The end of the screen is where an agent says what it did, so a card shows only that until it is
// opened. A question is never cut.
const SCREEN_TAIL = 4;
const LONG_WORDS = 900;

function toggled(index) {
  const key = `${view}:${index}`;
  const open = screens.has(key);
  return { open, toggle: () => { open ? screens.delete(key) : screens.add(key); draw(); } };
}

function screen(e, index, whole) {
  const lines = readable(e.screen).split("\n");
  const { open, toggle } = toggled(index);
  const long = !whole && lines.length > SCREEN_TAIL;
  return html`<div class="session-screen-wrap">${long ? html`<button class="link-btn session-screen-more" type="button" aria-expanded=${open ? "true" : "false"} @click=${toggle}>${open ? "Show the end only" : `Show all ${lines.length} lines`}</button>` : nothing}
    <pre class="session-screen ${whole ? "whole" : ""}">${(long && !open ? lines.slice(-SCREEN_TAIL) : lines).join("\n")}</pre></div>`;
}

function sessionWords(text, index) {
  const { open, toggle } = toggled(index);
  const long = text.length > LONG_WORDS;
  return html`<div class="session-said"><div class="msg md ${long && !open ? "clamped" : ""}">${markdown(text)}</div>${long ? html`<button class="link-btn" type="button" aria-expanded=${open ? "true" : "false"} @click=${toggle}>${open ? "Show less" : "Show all of it"}</button>` : nothing}</div>`;
}

function earlierUpdates(updates) {
  if (!updates?.length) return nothing;
  return html`<details class="session-more"><summary>${updates.length} earlier ${updates.length === 1 ? "update" : "updates"}</summary>
    <ul class="session-earlier">${updates.map((u) => html`<li><span>${[PAST[u.state] || u.state, u.at && ago(u.at)].filter(Boolean).join(" · ")}</span><span class="session-earlier-text">${u.answer ? `You answered ${optionLabel(u.answer.label)}` : u.said || readable(u.screen || "").split("\n").at(-1)}</span></li>`)}</ul>
  </details>`;
}

const alive = (s) => Boolean(lastState?.sessions.some((x) => x.machine === s.machine && x.tmux === s.name && !x.stale));

function lineUrl(l) {
  if (l.run) return `/pipeline?p=${encodeURIComponent(l.pipeline || "")}&tab=runs&run=${encodeURIComponent(l.run)}`;
  return alive(l) ? termUrl(l.machine, l.name) : null;
}

const drawLine = (l, more) => progressLine(l, { ...more, href: lineUrl(l), since: l.since && ago(l.since) });

// What a step started: its runs always, its session only once that is over and left no card.
function startedBy(step) {
  if (!step.result?.ok) return [];
  if (step.tool === "run_pipeline") return progress.filter((l) => l.run && String(step.result.text).includes(`"${l.run}"`));
  const s = step.tool === "start_session" && step.result.session;
  if (!s || events.some((e) => isUpdate(e) && sessionKey(e) === sessionKey(s))) return [];
  return progress.filter((l) => !l.open && lineKey(l) === sessionKey(s));
}

function startedLines(step) {
  const lines = startedBy(step);
  return lines.length ? html`<div class="started-lines">${repeat(lines, lineKey, (l) => drawLine(l, { labels: true }))}</div>` : nothing;
}

const isUpdate = (e) => e.role === "session" || e.role === "review";

// Tool calls in a row share one line of small chips, like an agent's tool calls in a terminal,
// and each result lands on the first chip of its name still waiting for one. Steps that change
// something are cards of their own, also the ones old conversations kept as plain tool calls.
// A session has one card, at its newest update, with the earlier ones inside it.
function blocks(list) {
  const out = [];
  const waiting = [];
  const legacy = [];
  const newest = new Map(list.flatMap((e, i) => (isUpdate(e) ? [[sessionKey(e), i]] : [])));
  const earlier = new Map();
  let group = null;
  list.forEach((e, i) => {
    if ((e.role === "tool" || e.role === "tool_result") && steps.CHANGING.has(e.name)) {
      let step = e.role === "tool_result" ? legacy.find((s) => s.tool === e.name && !s.result) : null;
      if (!step) {
        step = steps.legacyStep(e.name, e.role === "tool" ? e.input : null);
        legacy.push(step);
        out.push({ kind: "action", key: i, event: step });
      }
      if (e.role === "tool_result") steps.legacyResult(step, e);
      group = null;
      return;
    }
    if (e.role === "tool" || e.role === "tool_result") {
      let chip = e.role === "tool_result" ? waiting.find((c) => c.name === e.name && !c.result) : null;
      if (!chip) {
        if (!group) out.push(group = { kind: "tools", key: i, chips: [] });
        chip = { name: e.name, input: e.role === "tool" ? e.input : null, result: null };
        group.chips.push(chip);
        waiting.push(chip);
      }
      if (e.role === "tool_result") chip.result = e;
      return;
    }
    if (e.role === "session" && newest.get(sessionKey(e)) !== i) {
      earlier.set(sessionKey(e), [...(earlier.get(sessionKey(e)) || []), e]);
      return;
    }
    group = null;
    // A group's children are steps of their own, drawn inside the group's card.
    if (e.role === "action" && e.group) return;
    if (!isUpdate(e)) {
      out.push({ kind: e.role, key: i, event: e });
      return;
    }
    out.push({ kind: e.role, key: i, event: e, earlier: earlier.get(sessionKey(e)) });
    earlier.delete(sessionKey(e));
  });
  return out;
}

function chip(c) {
  const tone = c.result ? (c.result.is_error ? "bad" : "ok") : busy ? "running" : "";
  return html`<details class="tool ${tone}"><summary><span class="mark"></span>${LABELS[c.name] || c.name}${target(c.input)}</summary>${c.result ? html`<pre>${c.result.text}</pre>` : nothing}</details>`;
}

function sessionBadge(e, line) {
  if (line && !(e.answer && line.state === "blocked")) {
    const { badge, word } = STANDINGS[line.state];
    return { badge, word: line.open && line.state !== "blocked" ? line.now : word, hint: line.now };
  }
  if (e.answer) return { badge: "", word: "Answered", hint: "You answered its question here." };
  return SESSION_STATES[e.state] || { badge: "", word: e.state, hint: "" };
}

function sessionCard(e, index, earlier = []) {
  const line = progress.find((l) => lineKey(l) === sessionKey(e));
  const asks = e.state === "blocked" && !e.answer && (!line || ["blocked", "offline"].includes(line.state));
  const state = sessionBadge(e, line);
  const said = asks ? "" : [e, ...earlier.slice().reverse()].map((u) => u.said).find(Boolean) || "";
  const answer = e.answer || answers.get(`${view}:${index}`);
  const options = (asks || e.answer ? e.options || [] : []).map((o) => {
    const label = optionLabel(o.label);
    return html`<button class="btn whole ${o.key === "1" ? "primary" : ""} ${answer?.key === o.key ? "picked" : ""}" type="button" ?disabled=${Boolean(answer)} @click=${() => pick(e, index, o.key, label)}>${label}</button>`;
  });
  const reviewable = (e.state === "idle" || e.state === "ended") && !e.review;
  const folder = e.path && !e.name.endsWith(folderOf(e.path)) ? html` · <code>${folderOf(e.path)}</code>` : nothing;
  return html`<div class="session-card ${e.answer ? "answered" : asks ? "blocked" : line?.state === "failed" ? "failed" : ""}" data-session=${sessionKey(e)}>
    <header class="session-card-head">
      <div class="session-card-id">
        <strong>${line?.title || e.name}</strong>
        <span class="session-card-where" title=${e.path ? short(e.path) : nothing}>${line?.title ? `${e.name} ` : ""}on ${e.machine}${folder}</span>
      </div>
      <span class="badge ${state.badge}" title=${state.hint}>${state.word}</span>
    </header>
    ${noticed.onCard(index, e)}
    ${line ? progressBar(line.stages, { standing: line.state, labels: true }) : nothing}
    ${e.lost ? html`<p class="session-lost">It ended without a result.</p>` : nothing}
    ${said ? sessionWords(said, index) : nothing}
    ${e.screen && said ? html`<details class="session-more"><summary>Where its screen ended</summary><pre class="session-screen">${readable(e.screen)}</pre></details>` : nothing}
    ${e.screen && !said ? screen(e, index, asks) : nothing}
    ${earlierUpdates(earlier)}
    <div class="session-card-actions">
      ${options}
      ${reviewable ? html`<button class="btn" type="button" title="Start a reviewer in the same folder that runs the tests and changes nothing" @click=${() => requestReview(index)}>Review branch</button>` : nothing}
      ${reviewable && e.path ? html`<button class="btn scan-btn" type="button" aria-haspopup="menu" aria-expanded="false" title="Start a scanner in the same folder that reads all of its code and changes nothing" @click=${(ev) => scans.toggleMenu(ev.currentTarget, (kind) => requestScan({ card: index, kind }))}>Scan<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="m4.5 6.5 3.5 3.5 3.5-3.5"/></svg></button>` : nothing}
      <button class="btn quiet" type="button" title="What you asked for and how each request ended" @click=${() => insights(e.machine, e.name, true)}>Insights</button>
      ${e.state === "ended" ? nothing : html`<a class="btn quiet" href=${termUrl(e.machine, e.name)} target="_blank" rel="noopener">Open</a>`}
      ${e.answer ? html`<span class="session-card-answer">You answered ${optionLabel(e.answer.label)}${e.answer.at ? ` at ${new Date(e.answer.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : ""}</span>` : nothing}
    </div>
  </div>`;
}

const HANDED = [["changes", "What changed"], ["tested", "Tested"], ["check", "What to check"], ["risk", "Risk"], ["decided", "Decided on the way"]];

const labelled = (lines) => lines.filter(([, text]) => text).map(([label, text]) => html`<div class="msg md">${markdown(label ? `**${label}:** ${text}` : text)}</div>`);

function askCard(e) {
  const said = e.answer?.label || e.answer?.text;
  const status = e.status === "closed" ? e.closed?.why || "Closed"
    : e.status === "dismissed" ? "You asked not to be asked about this."
    : e.status === "answered" && said ? `You answered: ${said}`
    : "Waiting for your answer on Now";
  return html`<div class="session-card ${e.status === "open" || e.status === "joined" ? "blocked" : "answered"}" data-ask=${e.id}>
    <header class="session-card-head">
      <div class="session-card-id">
        ${e.about ? html`<span class="session-card-where">${e.about}</span>` : nothing}
        <strong>${e.question}</strong>
      </div>
      <span class="badge">The AI asks</span>
    </header>
    ${labelled([["", e.found], ["Advice", e.advice], ["Why", e.why]])}
    <span class="session-card-answer">${status}</span>
  </div>`;
}

function readyCard(e) {
  return html`<div class="session-card done" data-ready>
    <header class="session-card-head"><div class="session-card-id"><strong>Handed back</strong></div><span class="badge">The AI</span></header>
    ${labelled(HANDED.map(([field, label]) => [label, e[field]]))}
    ${e.sent_back?.line ? html`<span class="session-card-answer">You sent it back: ${e.sent_back.line}</span>` : nothing}
  </div>`;
}

function block(b) {
  switch (b.kind) {
    case "ask":
      return askCard(b.event);
    case "ready":
      return readyCard(b.event);
    case "tools":
      return html`<div class="tool-group">${b.chips.map(chip)}</div>`;
    case "action":
      return html`${steps.stepCard(b.event)}${startedLines(b.event)}`;
    case "review":
      return html`${steps.reviewCard(b.event, b.key)}${earlierUpdates(b.earlier)}`;
    case "session":
      return sessionCard(b.event, b.key, b.earlier);
    case "pull":
      return pulls.pullCard(b.event, b.key);
    case "group":
      return groups.groupCard(b.event);
    case "results":
      return groups.resultsCard(b.event, b.key);
    case "user":
      if (b.event.by === "yardbell") return html`<div class="msg user by-yardbell"><span class="msg-by">Sent by Yardbell once the results were in</span>${b.event.text}</div>`;
      if (b.event.by === "ai") return html`<div class="msg user by-yardbell"><span class="msg-by">Sent by Yardbell to wake the AI</span>${b.event.text}</div>`;
      if (b.event.improve) return html`<div class="msg user marked"><span class="msg-by">Suggest a better prompt for ${b.event.improve.name} on ${b.event.improve.machine}</span><details class="msg-more"><summary>What Dispatch was asked</summary>${b.event.text}</details></div>`;
      if (b.event.task) return html`<div class="msg user marked"><span class="msg-by">Task ${b.event.task.name} · version ${b.event.task.version}</span>${b.event.text}</div>`;
      if (b.event.attachments?.length) return html`<div class="msg user has-files">${b.event.text ? html`<p class="msg-text">${b.event.text}</p>` : nothing}${sentFiles(b.event.attachments)}</div>`;
      return html`<p class="msg user">${b.event.text}</p>`;
    case "assistant":
      return html`<div class="msg md">${markdown(b.event.text)}${promptActions(b)}</div>`;
    case "error":
      return html`<p class="msg error">${b.event.text}</p>`;
    default:
      return nothing;
  }
}

// The server's wall clock, as written in the stamp, so a trigger's time reads as its schedule does.
function serverTime(stamp) {
  const m = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2})/.exec(stamp || "");
  if (!m) return "";
  const day = new Date(`${m[1]}T12:00:00Z`).toLocaleDateString([], { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" });
  return `${day}, ${m[2]}`;
}

function triggerHead() {
  if (!trigger) return nothing;
  const known = triggerInfo?.triggers.find((v) => v.trigger.name === trigger.name);
  const on = known?.trigger.enabled;
  const late = trigger.slot && Date.parse(trigger.at) - Date.parse(trigger.slot) >= 120000;
  return html`<div class="trigger-head ${known && !on ? "off" : ""}">
    ${ICONS.trigger}
    <div class="trigger-head-text">
      <strong>Started by the trigger ${trigger.name}</strong>
      <span>${trigger.task ? html`Task ${trigger.task}${trigger.version ? `, version ${trigger.version}` : ""} · ` : nothing}${trigger.what} · ${serverTime(trigger.at)}${late ? `, late for ${serverTime(trigger.slot).split(", ")[1]}` : ""}${known && !on ? " · The trigger is off" : ""}${triggerInfo && !known ? " · The trigger was deleted" : ""}</span>
    </div>
    <div class="trigger-head-actions">
      ${trigger.url ? html`<a class="btn quiet" href=${trigger.url} target="_blank" rel="noopener">Open ticket</a>` : nothing}
      <a class="btn quiet" href="/settings#triggers">Triggers</a>
      ${known ? html`<button class="btn" type="button" @click=${() => setTrigger(!on)}>${on ? "Turn off" : "Turn on"}</button>` : nothing}
    </div>
  </div>`;
}

async function loadTriggerInfo() {
  triggerInfo = await api("GET", "/api/triggers").catch(() => triggerInfo);
  draw();
}

async function setTrigger(enabled) {
  try {
    triggerInfo = await api("POST", "/api/triggers/enable", { name: trigger.name, enabled });
    toast(enabled ? `The trigger ${trigger.name} is on.` : `The trigger ${trigger.name} is off. It starts nothing until you turn it on here or in Settings.`, "ok");
  } catch (err) {
    toast(err.message);
  }
  draw();
}

function agentOf(name) {
  const agent = runsOn?.agents?.[name];
  const model = agent?.model || "";
  return { label: agent?.label || AGENTS[name] || name, model: CLAUDE_MODELS[model] || model || "default model" };
}

function runsOnText(name) {
  const { label, model } = agentOf(name);
  return `${label} (${model})`;
}

// A conversation keeps the agent it started on, since one agent cannot pick up the other's.
function backendNote() {
  if (!current || !runsOn || backend === runsOn.runs_on) return nothing;
  return html`<p class="backend-note" role="note">This conversation runs on ${runsOnText(backend)}, so it carries on there. New conversations start on ${runsOnText(runsOn.runs_on)}. To switch, start a new conversation.</p>`;
}

// The model is read again at every turn, so this is what the next reply runs on.
function renderRunsOn() {
  const chip = $("runs-on");
  chip.hidden = !runsOn;
  $("mic").hidden = !runsOn;
  $("mic").classList.toggle("voice-off", !runsOn?.voice_input);
  if (!runsOn) return;
  const { label, model } = agentOf(backend);
  chip.querySelector(".runs-on-label").textContent = `${label} · ${model}`;
  chip.title = `${current ? "This conversation runs" : "New conversations run"} on ${label} with ${model === "default model" ? "its default model" : model}. Click to change.`;
  chip.setAttribute("aria-haspopup", "menu");
}

// The model stays a click away in the message box, so the chip opens a picker instead of Settings.
const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const modelMenu = document.createElement("div");
modelMenu.className = "menu model-menu";
modelMenu.id = "model-menu";
modelMenu.setAttribute("role", "menu");
modelMenu.hidden = true;
document.body.append(modelMenu);
let codexModels = null;
let readyAgents = [];

function modelChoices(agent) {
  if (!MODEL_FIELD[agent]) return [["", `The model set in ${agentOf(agent).label} itself`]];
  if (agent === "claude") return [["", "Claude Code's default"], ...Object.entries(CLAUDE_MODELS)];
  const chosen = runsOn?.agents?.[agent]?.model;
  const listed = agent === "codex" ? codexModels || [] : chosen ? [chosen] : [];
  return [["", `${agentOf(agent).label}'s default`], ...listed.map((m) => [m, m])];
}

function paintModelMenu() {
  const agents = Object.keys(runsOn?.agents || {}).filter((a) => a === backend || readyAgents.includes(a));
  const chosen = runsOn?.agents?.[backend]?.model || "";
  const tick = (on) => (on ? '<svg class="icon menu-tick" viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7"/></svg>' : '<span class="menu-tick"></span>');
  const agentRows = agents.length > 1
    ? `<p class="menu-label">${current ? `This conversation stays on ${esc(agentOf(backend).label)}` : "Agent for new conversations"}</p>
       ${agents.map((a) => `<button type="button" role="menuitemradio" aria-checked="${a === backend}" data-agent="${esc(a)}"${current ? " disabled" : ""}>${tick(a === backend)}<span class="menu-text">${esc(agentOf(a).label)}</span></button>`).join("")}<hr>`
    : "";
  modelMenu.innerHTML = `${agentRows}<p class="menu-label">Model</p>
    ${modelChoices(backend).map(([value, name]) => `<button type="button" role="menuitemradio" aria-checked="${value === chosen}" data-model="${esc(value)}">${tick(value === chosen)}<span class="menu-text">${esc(name)}</span></button>`).join("")}
    <hr><a role="menuitem" href="/settings#dispatch"><span class="menu-tick"></span><span class="menu-text">Dispatch settings</span></a>`;
}

async function openModelMenu() {
  if (backend === "codex" && codexModels === null) {
    codexModels = (await api("GET", "/api/settings").catch(() => ({}))).codex_models || [];
  }
  if (!current) readyAgents = ((await api("GET", "/dispatch/agents").catch(() => ({}))).agents || []).filter((a) => a.ready).map((a) => a.name);
  paintModelMenu();
  modelMenu.hidden = false;
  const r = $("runs-on").getBoundingClientRect();
  modelMenu.style.left = `${Math.max(8, Math.min(r.right - modelMenu.offsetWidth, innerWidth - modelMenu.offsetWidth - 8))}px`;
  modelMenu.style.top = `${Math.max(8, r.top - modelMenu.offsetHeight - 6)}px`;
  modelMenu.querySelector('[aria-checked="true"]:not(:disabled), button:not(:disabled)')?.focus();
}

function closeModelMenu(refocus) {
  if (modelMenu.hidden) return;
  modelMenu.hidden = true;
  if (refocus) $("runs-on").focus();
}

async function saveRunsOn(change) {
  const settings = await api("GET", "/api/settings");
  const d = settings.dispatch || {};
  await api("POST", "/api/settings/dispatch", {
    instructions: d.instructions || "",
    agent: d.agent || "",
    runs_on: d.runs_on || "claude",
    model: d.model || "",
    codex_model: d.codex_model || "",
    gemini_model: d.gemini_model || "",
    opencode_model: d.opencode_model || "",
    ...(d.approval ? { approval: d.approval } : {}),
    rules: d.rules || [],
    ...change,
  });
  await loadRunsOn();
}

$("runs-on").addEventListener("click", (e) => {
  if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey) return;
  e.preventDefault();
  if (modelMenu.hidden) openModelMenu();
  else closeModelMenu(false);
});
modelMenu.addEventListener("click", async (e) => {
  const agent = e.target.closest("[data-agent]");
  const model = e.target.closest("[data-model]");
  if (!agent && !model) return;
  closeModelMenu(true);
  try {
    if (agent) await saveRunsOn({ runs_on: agent.dataset.agent });
    else if (MODEL_FIELD[backend]) await saveRunsOn({ [MODEL_FIELD[backend]]: model.dataset.model });
    toast(agent ? `New conversations start on ${agentOf(agent.dataset.agent).label}` : `Dispatch now uses ${agentOf(backend).model}`, "ok");
  } catch (err) {
    toast(err.message);
  }
});
document.addEventListener("pointerdown", (e) => {
  if (!modelMenu.hidden && !modelMenu.contains(e.target) && !$("runs-on").contains(e.target)) closeModelMenu(false);
}, true);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !modelMenu.hidden) closeModelMenu(true);
});

// With voice input off, the mic offers setup in place, rather than vanishing.
document.addEventListener("keydown", (e) => {
  if (!runsOn || runsOn.voice_input || !window.YardbellVoiceKeys?.matches(e)) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  $("mic").click();
}, true);
for (const type of ["pointerdown", "pointerup", "keydown"]) {
  $("mic").addEventListener(type, (e) => {
    if (runsOn?.voice_input || (type === "keydown" && e.key !== "Enter" && e.key !== " ")) return;
    e.stopImmediatePropagation();
  }, true);
}
$("mic").addEventListener("click", (e) => {
  if (runsOn?.voice_input) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  let pill = $("voice-setup");
  if (!pill) {
    pill = document.createElement("div");
    pill.id = "voice-setup";
    pill.className = "dictation-pill setup";
    pill.setAttribute("role", "group");
    pill.setAttribute("aria-label", "Voice setup");
    pill.innerHTML = `<span class="dictation-setup-text">Voice input is off.</span><a class="btn primary" href="/settings#voice">Set up voice</a><button class="dictation-x" type="button" aria-label="Close" title="Close"><svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8"/></svg></button>`;
    pill.querySelector(".dictation-x").addEventListener("click", () => { pill.hidden = true; });
    $("dictation-pill").after(pill);
  }
  pill.hidden = false;
}, true);

function draw() {
  renderRunsOn();
  render(!current && !events.length
    ? intro()
    : html`${triggerHead()}${backendNote()}${repeat(blocks(events), (b) => `${view}:${b.key}`, block)}${steps.waitingBar(events)}`, log);
  render(progressStrip(progress, { all: allProgress, toggle: toggleProgress, draw: (l, apart) => drawLine(l, { apart }) }), $("dispatch-progress"));
  steps.afterDraw();
}

function toggleProgress() {
  allProgress = !allProgress;
  draw();
}

async function loadRunsOn() {
  runsOn = await api("GET", "/dispatch/runs-on").catch(() => runsOn);
  if (!current) backend = runsOn?.runs_on || backend;
  draw();
}

function sentFiles(list) {
  return html`<div class="msg-files">${list.map((a) => {
    const href = a.url || `/dispatch/conversations/${encodeURIComponent(current)}/attachments/${encodeURIComponent(a.file)}`;
    const open = (ev) => {
      ev.preventDefault();
      openFile(a, href);
    };
    return html`<a class="msg-file ${a.kind}" href=${href} title=${a.name} @click=${open}>${a.kind === "image"
      ? html`<img src=${href} alt="" loading="lazy">`
      : html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 1.5h5l3 3v10H4zM9 1.5v3h3"/></svg>`}<span class="msg-file-name">${a.name}</span></a>`;
  })}</div>`;
}

// The desktop app loads a new-tab link in place of the whole page, with no way back, so a file
// opens over the conversation instead.
function openFile(file, href) {
  const dialog = steps.viewer();
  const zoom = (ev) => ev.currentTarget.closest(".shot-view-body").classList.toggle("actual");
  const body = {
    image: () => html`<img src=${href} alt=${file.name} title="Click to switch between fitting the window and the actual size" @click=${zoom}>`,
    pdf: () => html`<iframe class="file-view-frame" src=${href} title=${file.name}></iframe>`,
    text: () => html`<pre class="file-view-text">Loading…</pre>`,
  }[file.kind];
  render(html`<div class="shot-view-head">
      <strong>${file.name}</strong>
      <span class="muted">${file.size ? sizeText(file.size) : ""}</span>
      <button class="btn" type="button" @click=${() => dialog.close()}>Close</button>
    </div>
    <div class="shot-view-body">${body ? body() : nothing}</div>`, dialog);
  dialog.querySelector(".shot-view-body").classList.remove("actual");
  dialog.showModal();
  if (file.kind !== "text") return;
  const pre = dialog.querySelector(".file-view-text");
  fetch(href)
    .then((r) => (r.ok ? r.text() : Promise.reject(new Error(`could not open ${file.name}`))))
    .then((text) => { pre.textContent = text; })
    .catch((e) => { pre.textContent = e.message; });
}

const voice = speaker();
const SPOKEN_STATES = { ended: "has ended", "needs you": "is waiting for you", working: "is working", idle: "has gone idle" };
const spokenStates = new Map();

function voiceOut(e) {
  if (!voice.on()) return;
  if (e.role === "assistant") voice.speak(spoken(e.text));
  else if (e.role === "error") voice.speak(`Dispatch hit an error. ${e.text}`);
  else if (e.role === "session" && e.state === "blocked") voice.speak(`Session ${e.name} on ${e.machine} is waiting for an answer.`);
}

function paintSpeakToggle() {
  const button = $("speak-toggle");
  button.hidden = !voice.able;
  const on = voice.on();
  button.setAttribute("aria-pressed", String(on));
  button.classList.toggle("on", on);
  button.setAttribute("aria-label", on ? "Stop reading aloud" : "Read replies aloud");
  button.title = on
    ? "Replies and session changes are read aloud. Press to mute at once."
    : "Read replies and session changes aloud. Off until you turn it on.";
}

$("speak-toggle").addEventListener("click", () => {
  voice.set(!voice.on());
  paintSpeakToggle();
  if (voice.on()) voice.speak("Dispatch reads replies aloud.");
});

// The same switch sits in Settings, which may be open in another tab.
window.addEventListener("storage", () => {
  voice.sync();
  paintSpeakToggle();
});
paintSpeakToggle();

// Streamed events count as shown, so the catch-up after a turn never reads them out again.
function show(event) {
  events.push(event);
  shownEvents = Math.max(shownEvents, events.length);
  draw();
  scrollDown();
  voiceOut(event);
}

async function pick(e, index, key, label) {
  const local = `${view}:${index}`;
  answers.set(local, { key: null });
  draw();
  try {
    events[index] = await api("POST", `/dispatch/conversations/${encodeURIComponent(current)}/answers`, { card: index, key });
    toast(`Answered "${label}"`, "ok");
  } catch (err) {
    toast(err.message);
    if (/already/.test(err.message)) catchUp();
  }
  answers.delete(local);
  draw();
}

async function requestReview(index) {
  try {
    const step = await api("POST", `/dispatch/conversations/${encodeURIComponent(current)}/reviews`, { card: index });
    events.push(step);
    shownEvents = Math.max(shownEvents, events.length);
    draw();
    scrollDown();
  } catch (err) {
    toast(err.message);
  }
}

// A scan from a session card goes into this conversation; one of a folder picked in the composer
// goes into the open conversation, or a new one named after it.
async function requestScan(body) {
  try {
    const { conversation, step } = await api("POST", "/dispatch/scans", { conversation: current, ...body });
    if (conversation !== current) {
      await loadList();
      await open(conversation);
      return;
    }
    events.push(step);
    shownEvents = Math.max(shownEvents, events.length);
    draw();
    scrollDown();
  } catch (err) {
    if (body.card !== undefined) toast(err.message);
    else throw err;
  }
}

$("insert-scan").addEventListener("click", async () => {
  const state = lastState || (await loadState());
  scans.openDialog({ state, submit: (body) => requestScan(body) });
});

function setBusy(on) {
  busy = on;
  if (document.activeElement === $(on ? "dispatch-send" : "dispatch-stop")) input.focus();
  $("dispatch-send").hidden = on;
  $("dispatch-stop").hidden = !on;
  $("dispatch-thinking").hidden = !on;
  draw();
  if (on) scrollDown();
}

function setUrl() {
  history.replaceState(null, "", current ? `/dispatch?c=${encodeURIComponent(current)}` : "/dispatch");
  if (window.top !== window.self) window.parent.postMessage({ yardbell: "dispatch", action: "conversation", id: current || "" }, location.origin);
}

async function open(id) {
  current = id;
  view++;
  setUrl();
  events = [];
  tracked = [];
  progress = [];
  allProgress = false;
  trigger = null;
  backend = runsOn?.runs_on || "claude";
  loadRunsOn();
  answers = new Map();
  screens.clear();
  spokenStates.clear();
  steps.reset();
  groups.reset();
  setBusy(false);
  renderList();
  showTab("chat");
  followUps = [];
  shownEvents = 0;
  shownUpdated = "";
  compose.show(id);
  if (!id) {
    if (document.hasFocus()) input.focus();
    return;
  }
  try {
    const convo = await api("GET", `/dispatch/conversations/${encodeURIComponent(id)}`);
    if (current !== id) return;
    events = convo.events.slice();
    shownEvents = convo.events.length;
    shownUpdated = convo.updated;
    backend = convo.backend || "claude";
    trigger = convo.trigger || null;
    if (trigger) loadTriggerInfo();
    follow(convo);
    showFollowUps(convo);
    setBusy(convo.busy);
    scrollDown();
    if (convo.busy) watch(id);
  } catch (err) {
    toast(err.message);
    current = null;
    setUrl();
    events = [];
    draw();
  }
}

async function watch(id) {
  while (current === id && busy) {
    await new Promise((r) => setTimeout(r, 2000));
    const convo = await api("GET", `/dispatch/conversations/${encodeURIComponent(id)}`).catch(() => null);
    if (!convo || current !== id) return;
    if (!convo.busy) {
      await loadList();
      open(id);
      return;
    }
    showFollowUps(convo);
    if (convo.updated !== shownUpdated) {
      const grew = convo.events.length > shownEvents;
      if (grew) convo.events.slice(shownEvents).forEach(voiceOut);
      events = convo.events.slice();
      shownEvents = convo.events.length;
      shownUpdated = convo.updated;
      draw();
      if (grew) scrollDown();
    }
  }
}

async function ask(text, marks = {}, files = []) {
  setBusy(true);
  loadRunsOn();
  const sent = { role: "user", text, ...marks };
  if (files.length) sent.attachments = files.map(({ file, kind }) => ({ name: file.name, kind, size: file.size, url: URL.createObjectURL(file) }));
  show(sent);
  let answering = false;
  try {
    const attachments = await Promise.all(files.map(async ({ file }) => ({ name: file.name, data: await toBase64(file) })));
    const res = await fetch("/dispatch/ask", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ conversation: current, text, ...marks, ...(files.length ? { attachments } : {}) }),
    });
    if (res.status === 401) { location.href = "/login"; return; }
    if (!res.ok) {
      const out = await res.json().catch(() => ({}));
      throw new Error(out.error || `Request failed (${res.status})`);
    }
    answering = true;
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split("\n");
      buffer = lines.pop();
      for (const line of lines) {
        if (!line.trim()) continue;
        const event = JSON.parse(line);
        if (event.role === "conversation") {
          current = event.id;
          compose.adopt(event.id);
          setUrl();
          loadList().catch(() => {});
        } else {
          show(event);
        }
      }
    }
  } catch (err) {
    if (!answering) {
      events = events.filter((e) => e !== sent);
      compose.restore(text, files);
    }
    show({ role: "error", text: err.message });
  } finally {
    setBusy(false);
    loadList().catch(() => {});
    window.YardbellUsage?.load();
    catchUp(false);
  }
}

// Session cards and review results arrive between turns, as the sessions Dispatch started change,
// and a step decided on another device changes in place. What is in progress also moves on while
// Dispatch writes a reply.
async function catchUp(showNew = true) {
  if (!current) return;
  const id = current;
  const convo = await api("GET", `/dispatch/conversations/${encodeURIComponent(id)}`).catch(() => null);
  if (!convo || current !== id) return;
  follow(convo);
  showFollowUps(convo);
  if (busy) return;
  const grew = convo.events.length > shownEvents;
  if (convo.updated !== shownUpdated || grew) {
    if (grew) convo.events.slice(shownEvents).forEach(voiceOut);
    events = convo.events.slice();
    draw();
    if (showNew && grew) scrollDown();
  }
  shownEvents = convo.events.length;
  shownUpdated = convo.updated;
}

function showFollowUps(convo) {
  const now = convo.followups || [];
  if (JSON.stringify(now) === JSON.stringify(followUps)) return;
  followUps = now;
  draw();
}

// Dispatch may be answering when one is decided, and catchUp waits for that.
async function loadFollowUps() {
  const id = current;
  const convo = await api("GET", `/dispatch/conversations/${encodeURIComponent(id)}`).catch(() => null);
  if (convo && current === id) showFollowUps(convo);
}

function sessionWord(t, state) {
  const s = state?.sessions.find((x) => x.machine === t.machine && x.tmux === t.name && !x.stale);
  const word = !s ? "ended" : s.activity === "blocked" ? "needs you" : s.activity === "active" ? "working" : s.stopped ? "stopped on an error" : "idle";
  return { s, word };
}

// A tracked session's first word is only remembered, so opening a conversation says nothing.
function speakTransitions(state) {
  for (const t of tracked) {
    const { word } = sessionWord(t, state);
    const key = `${t.machine}/${t.name}`;
    const before = spokenStates.get(key);
    spokenStates.set(key, word);
    if (before && before !== word && voice.on()) {
      voice.speak(`Session ${t.name} on ${t.machine} ${SPOKEN_STATES[word] || word}.`);
    }
  }
}

async function loadState() {
  lastState = await api("GET", "/state").catch(() => lastState);
  return lastState;
}

async function follow(convo) {
  tracked = convo.sessions || [];
  progress = convo.progress || [];
  draw();
  if (!tracked.length && !progress.length) return;
  const state = await loadState();
  if (!busy) speakTransitions(state);
  draw();
}

noticed.setup({
  api,
  toast,
  draw,
  events: () => events,
  followUps: () => followUps,
  reload: loadFollowUps,
});

pulls.setup({
  api,
  toast,
  draw,
  termUrl,
  confirm: Nav.confirm,
  conversation: () => current,
  events: () => events,
  reload: () => catchUp(false),
  replaceAt(index, event) {
    events[index] = event;
  },
  addStep(step) {
    const i = events.findIndex((e) => e.role === "action" && e.id === step.id);
    if (i >= 0) events[i] = step;
    else events.push(step);
    shownEvents = Math.max(shownEvents, events.length);
  },
});

steps.setup({
  api,
  toast,
  draw,
  termUrl,
  short,
  folderOf,
  conversation: () => current,
  state: () => lastState,
  loadState,
  reload: () => catchUp(false),
  decided: () => {
    loadList().catch(() => {});
    loadTasks();
  },
  addStep(step) {
    events.push(step);
    shownEvents = Math.max(shownEvents, events.length);
    requestAnimationFrame(scrollDown);
  },
  replaceStep(step) {
    const i = events.findIndex((e) => e.role === "action" && e.id === step.id);
    if (i >= 0) events[i] = step;
  },
  replaceAt(index, event) {
    events[index] = event;
  },
});

groups.setup({
  api,
  toast,
  draw,
  termUrl,
  short,
  conversation: () => current,
  events: () => events,
  state: () => lastState,
  reload: () => catchUp(false),
  decided: () => loadList().catch(() => {}),
  addStep(step) {
    events.push(step);
    shownEvents = Math.max(shownEvents, events.length);
    requestAnimationFrame(scrollDown);
  },
  replaceStep(step) {
    const i = events.findIndex((e) => e.role === "action" && e.id === step.id);
    if (i >= 0) events[i] = step;
  },
});

function taskItem(t) {
  return html`<li class="convo task">
    <button type="button" class="task-run" title=${t.text} @click=${() => runTask(t)}>
      <span class="convo-title">${t.name}</span>
      <span class="convo-meta">${t.text}</span>
    </button>
    <button class="btn quiet delete" type="button" aria-label="Edit ${t.name}" title="Edit" @click=${() => editTask(t)}>${ICONS.edit}</button>
    <button class="btn quiet danger delete" type="button" aria-label="Delete ${t.name}" title="Delete" @click=${() => forgetTask(t)}>${ICONS.close}</button>
  </li>`;
}

function renderTasks() {
  const shown = savedTasks.filter((t) => !t.hidden);
  $("task-restore").hidden = !savedTasks.some((t) => t.hidden);
  countTab("tasks", shown.length);
  render(shown.length
    ? repeat(shown, (t) => t.name, taskItem)
    : html`<li><p class="convo-empty">No tasks yet.</p></li>`, $("task-list"));
}

async function loadTasks() {
  savedTasks = await api("GET", "/dispatch/tasks").catch(() => []);
  renderTasks();
}

function runTask(task) {
  if (busy) { toast("Dispatch is still working on the last message."); return; }
  showTab("chat");
  ask(task.text, { task: { name: task.name, version: task.version } });
}

// The reply to "Suggest a better prompt" ends with the proposal in a block marked prompt, which
// can become a task of its own or the next version of the task the session came from.
function promptActions(b) {
  const asked = events.slice(0, b.key).reverse().find((e) => e.role === "user");
  if (!asked?.improve) return nothing;
  const text = proposedPrompt(b.event.text);
  if (!text) return nothing;
  const from = asked.improve.task && savedTasks.find((t) => t.name === asked.improve.task.name && !t.hidden);
  return html`<div class="prompt-actions">
    <button class="btn" type="button" @click=${() => editTask(null, text)}>Save as a new task</button>
    ${from ? html`<button class="btn primary" type="button" @click=${() => saveVersion(from, text)}>Save as version ${from.version + 1} of ${from.name}</button>` : nothing}
  </div>`;
}

async function saveVersion(task, text) {
  try {
    savedTasks = await api("POST", "/dispatch/tasks", { name: task.name, text, replacing: task.name });
    const saved = savedTasks.find((t) => t.name === task.name);
    toast(saved && saved.version !== task.version ? `Saved as version ${saved.version} of "${task.name}"` : `"${task.name}" already has this text`, "ok");
    renderTasks();
    draw();
  } catch (err) {
    toast(err.message);
  }
}

function insights(machine, name, here) {
  window.YardbellInsights.open({ machine, name, onSuggest: (data) => suggest(data, here) });
}

// A normal turn the person starts, in this conversation when asked from one of its cards, or in a
// new one otherwise.
async function suggest(data, here = false) {
  if (busy) { toast("Dispatch is still working on the last message. Stop it or wait, then try again."); return; }
  if (!here && current) await open(null);
  const task = data.from ? { name: data.from.name, version: data.from.version } : undefined;
  ask(data.suggest, { improve: { machine: data.machine, name: data.name, ...(task ? { task } : {}) } });
}

async function suggestFor(machine, name) {
  try {
    suggest(await window.YardbellInsights.load(machine, name));
  } catch (err) {
    toast(err.message);
  }
}

async function forgetTask(task) {
  const note = task.builtin ? "It is a default task, so Restore default tasks brings it back." : "Conversations it started are kept.";
  if (!(await Nav.confirm(`Delete the task "${task.name}"?`, note, { confirm: "Delete", danger: true }))) return;
  savedTasks = await api("POST", "/dispatch/tasks/delete", { name: task.name }).catch((err) => { toast(err.message); return savedTasks; });
  renderTasks();
}

function editTask(task, text = "") {
  editingTask = task?.name || null;
  const f = $("task-form");
  f.hidden = false;
  f.name.value = task?.name || "";
  f.text.value = text || task?.text || "";
  $("task-version").hidden = !task;
  if (task) $("task-version-word").textContent = `Version ${task.version}${task.builtin ? (task.customised ? ", changed from the default" : ", the default") : ""}`;
  $("tasks").open = true;
  showTab("tasks");
  f.name.focus();
}

function closeTaskForm() {
  editingTask = null;
  $("task-form").hidden = true;
}

$("task-new").addEventListener("click", (e) => {
  e.preventDefault();
  editTask(null);
});

$("task-cancel").addEventListener("click", closeTaskForm);

$("task-history").addEventListener("click", () => {
  const task = savedTasks.find((t) => t.name === editingTask);
  if (!task) return;
  openHistory({
    name: task.name,
    customised: task.customised,
    api,
    toast,
    changed(tasks) {
      savedTasks = tasks;
      renderTasks();
      const now = savedTasks.find((t) => t.name === task.name);
      if (now && editingTask === now.name) editTask(now);
    },
  });
});

$("task-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = e.target;
  try {
    savedTasks = await api("POST", "/dispatch/tasks", { name: f.name.value, text: f.text.value, replacing: editingTask });
    toast(`Saved "${f.name.value.trim()}"`, "ok");
    closeTaskForm();
    renderTasks();
  } catch (err) {
    toast(err.message);
  }
});

$("task-restore").addEventListener("click", async () => {
  savedTasks = await api("POST", "/dispatch/tasks/restore", {}).catch((err) => { toast(err.message); return savedTasks; });
  renderTasks();
});

$("save-as-task").addEventListener("click", () => {
  const text = input.value.trim();
  if (!text) { toast("Type the task first, then save it."); input.focus(); return; }
  editTask(null, text);
});

window.YardbellLive.follow(() => {
  catchUp(true);
  if (!busy) {
    loadList().catch(() => {});
    loadRunsOn();
  }
}, 5000);

// Wide, the chat column scrolls on its own; narrow, the page or its main area does.
function scroller() {
  for (const el of [$("dispatch-chat"), document.querySelector(".main")]) {
    if (getComputedStyle(el).overflowY !== "visible") return el;
  }
  return document.scrollingElement;
}

const compose = composer(form, {
  send(text, files) {
    if (busy) {
      toast("Dispatch is still working on the last message. Stop it or wait, then send.");
      return false;
    }
    ask(text, {}, files);
    return true;
  },
  runsOn: () => backend,
  toast,
  sent: () => events.filter((e) => e.role === "user" && e.text).map((e) => e.text),
  tasks: () => savedTasks.filter((t) => !t.hidden),
  state: () => api("GET", "/state"),
  scroller,
  scrollDown,
});

dictation({ button: $("mic"), pill: $("dictation-pill"), insert: (text) => compose.insert(text), toast, mode: () => runsOn?.voice_mode || "auto" });

$("dispatch-stop").addEventListener("click", () => {
  if (!current) return;
  api("POST", `/dispatch/conversations/${encodeURIComponent(current)}/stop`, {}).catch((err) => toast(err.message));
});

$("new-chat").addEventListener("click", () => {
  if (busy) { toast("This conversation is still working. Stop it or wait, then start a new one."); return; }
  open(null);
});

$("clear-all").addEventListener("click", async (e) => {
  e.preventDefault();
  if (!(await Nav.confirm("Delete every conversation?", "Conversations that are still working are kept. Sessions they started keep running.", { confirm: "Delete all", danger: true }))) return;
  try {
    const { kept } = await api("POST", "/dispatch/clear", {});
    await loadList();
    if (!conversations.some((c) => c.id === current)) open(null);
    if (kept) toast(`${kept} conversation${kept === 1 ? " is" : "s are"} still working and ${kept === 1 ? "was" : "were"} kept.`, "ok");
  } catch (err) {
    toast(err.message);
  }
});

// Wide, the conversation and task lists live in the shared sidebar like every other page's list,
// so the sidebar's own resize and collapse apply. Narrow, or with the sidebar folded to the rail,
// they go back into the page under the Chat, Chats and Tasks tabs.
const listParts = [$("dispatch-tabs"), $("dispatch-side")];
const listHome = $("dispatch");
function placeLists() {
  const column = Nav?.column;
  if (!column) return;
  const inColumn = !narrow.matches && !Nav.collapsed();
  column.classList.toggle("dispatch-col", inColumn);
  if (inColumn && listParts[0].parentElement !== column) column.append(...listParts);
  if (!inColumn && listParts[0].parentElement === column) {
    listHome.before(listParts[0]);
    listHome.prepend(listParts[1]);
  }
  document.body.classList.toggle("dispatch-lists-in-col", inColumn);
}

// The tabs pick what shows: narrow, the chat or one list; wide, which list sits beside the chat.
// Either way a list is always open, so its heading does not fold it.
for (const id of ["convos", "tasks"]) {
  $(id).open = true;
  $(id).querySelector("summary").addEventListener("click", (e) => {
    if (!e.target.closest("button")) e.preventDefault();
  });
}

function tabList() {
  return [...document.querySelectorAll("#dispatch-tabs [role=tab]")];
}

function showTab(name, focus = false) {
  const d = $("dispatch");
  d.dataset.tab = name;
  if (name !== "chat") {
    d.dataset.list = name;
    if (Nav?.column) Nav.column.dataset.list = name;
  }
  paintTabs(focus ? name : "");
}

function paintTabs(focus = "") {
  const d = $("dispatch");
  const on = narrow.matches || document.documentElement.classList.contains("embedded") ? d.dataset.tab : d.dataset.list;
  for (const t of tabList()) {
    const picked = t.dataset.tab === on;
    t.setAttribute("aria-selected", String(picked));
    t.tabIndex = picked ? 0 : -1;
    if (picked && t.dataset.tab === focus) t.focus();
  }
}

function countTab(name, n) {
  $("dispatch-tabs").querySelector(`[data-tab=${name}] .seg-count`).textContent = n;
}

for (const t of tabList()) t.addEventListener("click", () => showTab(t.dataset.tab));
$("dispatch-tabs").addEventListener("keydown", (e) => {
  const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
  const tabs = tabList().filter((t) => t.getClientRects().length > 0);
  const at = tabs.indexOf(document.activeElement);
  if (!step || at < 0) return;
  e.preventDefault();
  showTab(tabs[(at + step + tabs.length) % tabs.length].dataset.tab, true);
});
$("tab-new").addEventListener("click", () => $("new-chat").click());
narrow.addEventListener("change", () => {
  placeLists();
  paintTabs();
});
window.addEventListener("yardbell-shell", placeLists);
$("dispatch").dataset.list = "convos";
if (Nav?.column) Nav.column.dataset.list = "convos";
placeLists();
showTab("chat");
const handedOver = window.YardbellInsights.takeOver();
loadRunsOn();
loadTasks();
loadState().then(() => draw());
// Another page can start a message here, such as the builder's Ask Dispatch to change it.
const asked = new URLSearchParams(location.search).get("ask");
if (asked !== null) history.replaceState(null, "", location.pathname);


loadList()
  .then(() => open(!handedOver && asked === null && current && conversations.some((c) => c.id === current) ? current : null))
  .then(() => {
    if (handedOver) suggestFor(handedOver.machine, handedOver.name);
    if (asked) compose.fill(asked);
  })
  .catch((err) => toast(err.message));

// Inside the Workspace, Dispatch opens sessions as Workspace panes and other pages in the whole window.
if (window.top !== window.self) {
  const tell = (message) => window.parent.postMessage({ yardbell: "dispatch", ...message }, location.origin);
  window.addEventListener("message", (e) => {
    if (e.origin !== location.origin || e.source !== window.parent) return;
    if (e.data?.yardbell === "focus") input.focus();
    if (e.data?.yardbell !== "suggest") return;
    if (typeof e.data.machine === "string" && typeof e.data.name === "string") suggestFor(e.data.machine, e.data.name);
  });
  const mac = /Mac/.test(navigator.platform);
  document.addEventListener("keydown", (e) => {
    if (!((mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.altKey && !e.shiftKey && e.code === "KeyK")) return;
    e.preventDefault();
    e.stopPropagation();
    window.parent.postMessage({ yardbell: "palette" }, location.origin);
  }, true);
  const focused = () => window.parent.postMessage({ yardbell: "focused" }, location.origin);
  document.addEventListener("focusin", focused);
  document.addEventListener("pointerdown", focused);
  document.addEventListener("click", (e) => {
    const link = e.target.closest("a[href]");
    if (!link || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const url = new URL(link.href, location.href);
    if (url.origin !== location.origin || url.pathname === "/dispatch") return;
    e.preventDefault();
    const [first, machine, name] = url.pathname.split("/").slice(1).map(decodeURIComponent);
    if (first === "term" && machine && name) tell({ action: "open", key: `${machine}/${name}` });
    else window.top.location.href = url.href;
  });
}

if (window.top === window.self) {
  const refreshShell = () => window.YardbellShell.loadState().catch(() => {});
  refreshShell();
  window.YardbellLive.follow(refreshShell, 10000);
}
