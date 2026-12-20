import { html, nothing } from "/vendor/lit-html/lit-html.js";

let ctx = null;
const sending = new Set();
const opened = new Set();
const messages = new Map();
const stopped = new Set();

const CHEVRON = html`<svg class="icon chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4"/></svg>`;

export function setup(context) {
  ctx = context;
}

const KINDS = {
  ci: { word: "CI failed", badge: "failed" },
  changes_requested: { word: "Changes requested", badge: "blocked" },
  review: { word: "New comments", badge: "blocked" },
  conflict: { word: "Merge conflicts", badge: "blocked" },
  limit: { word: "Limit reset", badge: "blocked" },
  stuck: { word: "Stuck", badge: "failed" },
  merged: { word: "Merged by itself", badge: "done" },
  unmerged: { word: "Not merged", badge: "failed" },
};

function kindOf(e) {
  if (e.kind === "ci") return KINDS.ci;
  if (e.kind === "conflict") return KINDS.conflict;
  if (e.kind === "limit") return KINDS.limit;
  if (e.kind === "stuck") return KINDS.stuck;
  if (e.kind === "merged") return e.merged ? KINDS.merged : KINDS.unmerged;
  return (e.notes || []).some((n) => n.kind === "changes_requested") ? KINDS.changes_requested : KINDS.review;
}

function noteSaid(n) {
  if (n.kind === "changes_requested") return "requested changes";
  if (n.kind === "inline" && n.place) return html`on <code>${n.place}</code>`;
  if (n.kind === "review") return "reviewed";
  return "commented";
}

// The line of a failed log that says what broke, so a folded check still tells you something.
function firstError(log) {
  const lines = String(log).split("\n").map((l) => l.trim()).filter(Boolean);
  return lines.find((l) => /\b(error|fail(ed|ure)?|panicked)\b|[✗✕]/i.test(l)) || lines[0] || "";
}

function toggle(key) {
  opened.has(key) ? opened.delete(key) : opened.add(key);
  ctx.draw();
}

function checks(e, index) {
  return html`<ul class="pull-checks">${(e.checks || []).map((c, n) => {
    const key = `${ctx.conversation()}:${index}:check:${n}`;
    const open = opened.has(key);
    const head = c.log
      ? html`<button class="pull-check-head" type="button" aria-expanded=${open ? "true" : "false"} @click=${() => toggle(key)}>
          ${CHEVRON}<span class="pull-check-name">${c.name}</span>${open ? nothing : html`<code class="pull-check-first">${firstError(c.log)}</code>`}
        </button>`
      : html`<span class="pull-check-name">${c.name}</span>`;
    return html`<li>
      <div class="pull-check-row">${head}${c.url ? html`<a class="pull-check-link" href=${c.url} target="_blank" rel="noopener">View</a>` : nothing}</div>
      ${open ? html`<pre class="session-screen">${c.log}</pre>` : nothing}
    </li>`;
  })}</ul>`;
}

function noteBody(index, i, body) {
  const key = `${ctx.conversation()}:${index}:note:${i}`;
  const long = body.length > 240 || body.split("\n").length > 3;
  const open = opened.has(key);
  return html`<p class="pull-note-body ${long && !open ? "clamped" : ""}">${body}</p>
    ${long ? html`<button class="link-btn" type="button" @click=${() => toggle(key)}>${open ? "Show less" : "Show all"}</button>` : nothing}`;
}

function notes(e, index) {
  const more = e.more ? html`<li class="pull-more">${e.more} more on the ${window.YardbellPull.noun(e.pull || {}).toLowerCase()}.</li>` : nothing;
  return html`<ul class="pull-notes">${(e.notes || []).map((n, i) => html`<li>
    <div class="pull-note-head"><strong>${n.author || "A reviewer"}</strong> ${noteSaid(n)}${n.url ? html` · <a href=${n.url} target="_blank" rel="noopener">View</a>` : nothing}</div>
    ${n.body ? noteBody(index, i, n.body) : nothing}
  </li>`)}${more}</ul>`;
}

function stepOf(e) {
  const id = e.sent?.step;
  return id ? ctx.events().find((x) => x.role === "action" && x.id === id) : null;
}

function sentNote(e) {
  if (sending.has(e.key)) return { text: "Sending…", again: false };
  if (!e.sent) return null;
  const step = stepOf(e);
  const again = e.repair?.state === "needs_you";
  if (!step) return { text: "Sent to the session.", again };
  if (step.status === "pending") return { text: "Waiting for your approval below.", again: false };
  if (step.status === "rejected" || step.status === "withdrawn") return { text: "", again: true };
  if (step.result && step.result.ok === false) return { text: `Not sent: ${step.result.text}`, again: false };
  const at = step.result?.at || step.decided;
  return { text: `Sent${at ? ` at ${new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : ""}.`, again };
}

// What Yardbell does about it by itself, in the server's words.
function repair(e) {
  const { state, text } = e.repair || {};
  if (!text) return nothing;
  return html`<p class="pull-repair ${state === "needs_you" || state === "failed" ? "needs-you" : ""}">${text}.</p>`;
}

async function sendToSession(e, index, text) {
  sending.add(e.key);
  ctx.draw();
  try {
    const out = await ctx.api("POST", `/dispatch/conversations/${encodeURIComponent(ctx.conversation())}/pulls`, { card: index, text });
    messages.delete(e.key);
    ctx.replaceAt(index, out.card);
    ctx.addStep(out.step);
    ctx.toast(out.step.status === "pending" ? "Waiting for your approval below" : `Sent to ${e.name}`, "ok");
  } catch (err) {
    ctx.toast(err.message);
    if (/already/.test(err.message)) ctx.reload();
  }
  sending.delete(e.key);
  ctx.draw();
}

async function stopSession(e) {
  const sure = await ctx.confirm(`Stop ${e.name} on ${e.machine}?`, "The agent in that session closes.", { confirm: "Stop", danger: true });
  if (!sure) return;
  stopped.add(e.key);
  ctx.draw();
  try {
    await ctx.api("POST", `/sessions/${encodeURIComponent(e.machine)}/${encodeURIComponent(e.name)}/stop`, {});
    ctx.toast(`Stopped ${e.name}`, "ok");
  } catch (err) {
    stopped.delete(e.key);
    ctx.toast(err.message);
  }
  ctx.draw();
}

function writeTo(e) {
  messages.has(e.key) ? messages.delete(e.key) : messages.set(e.key, e.instruction || "");
  ctx.draw();
}

function messageForm(e, index) {
  const send = (ev) => {
    ev.preventDefault();
    const text = messages.get(e.key).trim();
    if (text) sendToSession(e, index, text);
  };
  return html`<form class="step-card-form" @submit=${send}>
    <label>Message to ${e.name}<textarea rows="2" .value=${messages.get(e.key)} @input=${(ev) => messages.set(e.key, ev.target.value)}></textarea></label>
    <div class="session-card-actions">
      <button class="btn primary" type="submit" ?disabled=${sending.has(e.key)}>Send</button>
      <button class="btn quiet" type="button" @click=${() => writeTo(e)}>Cancel</button>
    </div>
  </form>`;
}

function stuck(e) {
  const nudge = e.nudged ? ", also after Yardbell asked it to go on" : "";
  const why = e.why ? ` Yardbell did not ask it to go on, because ${e.why}.` : "";
  return html`<p class="pull-conflict">Nothing has moved on its screen for ${e.minutes} minutes${nudge}.${why}</p>
    ${e.screen ? html`<pre class="session-screen">${e.screen}</pre>` : nothing}`;
}

function conflict(e) {
  const pull = e.pull || {};
  const base = pull.base ? html`<code>${pull.base}</code>` : "its base branch";
  return html`<p class="pull-conflict">${window.YardbellPull.noun(pull)} ${window.YardbellPull.ref(pull)} can no longer merge into ${base} without conflicts.</p>`;
}

function limit(e) {
  const at = e.resets ? new Date(e.resets).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
  return html`<p class="pull-conflict">It stopped at its usage limit${e.error ? html`: <code>${e.error}</code>` : nothing}. The limit reset${at ? ` at ${at}` : ""}, so it can go on.</p>`;
}

function merged(e) {
  const pull = e.pull || {};
  const reviewed = "Yardbell's review of that commit found nothing, CI passed and it is low risk, so it merged without asking, as Settings allows.";
  if (e.merged) return html`<p class="pull-conflict">${window.YardbellPull.noun(pull)} ${window.YardbellPull.ref(pull)} merged into ${pull.base ? html`<code>${pull.base}</code>` : "its base branch"}. ${reviewed}</p>`;
  return html`<p class="pull-conflict">It was ready to merge by itself, but did not merge: <code>${e.error}</code>. Merge it from the session when it can.</p>`;
}

function title(e) {
  const pull = e.pull || {};
  if (e.kind === "limit" || e.kind === "stuck") return html`${e.folder || e.name}`;
  return html`${pull.url ? html`<a href=${pull.url} target="_blank" rel="noopener">${window.YardbellPull.ref(pull)}</a>` : window.YardbellPull.ref(pull)} ${pull.title}`;
}

function body(e, index) {
  if (e.kind === "ci") return checks(e, index);
  if (e.kind === "conflict") return conflict(e);
  if (e.kind === "limit") return limit(e);
  if (e.kind === "stuck") return stuck(e);
  if (e.kind === "merged") return merged(e);
  return notes(e, index);
}

function sendButton(e, index, sent) {
  if (e.kind === "stuck") return html`<button class="btn primary" type="button" ?disabled=${!e.name} @click=${() => writeTo(e)}><span class="btn-label">Send a message</span></button>`;
  return html`<button class="btn primary" type="button" ?disabled=${!e.name} title="Type this into ${e.name}, as your Dispatch rules allow" @click=${() => sendToSession(e, index)}><span class="btn-label">${sent?.again ? "Send again" : "Send to session"}</span></button>`;
}

function tone(e, goesOn) {
  if (e.kind === "merged") return e.merged ? "done" : "failed";
  if (!goesOn) return "ended";
  return e.kind === "ci" || e.kind === "stuck" ? "failed" : "blocked";
}

export function pullCard(e, index) {
  const kind = kindOf(e);
  const sent = sentNote(e);
  const goesOn = e.repair?.state !== "over" && !stopped.has(e.key);
  const canSend = e.kind !== "merged" && goesOn && (!sent || sent.again);
  const writes = canSend && messages.has(e.key);
  return html`<div class="session-card pull-card ${tone(e, goesOn)}">
    <header class="session-card-head">
      <div class="session-card-id">
        <strong>${title(e)}</strong>
        <span class="session-card-where">${e.name} on ${e.machine}${e.branch ? html` · <code>${e.branch}</code>` : nothing}</span>
      </div>
      <span class="badge ${kind.badge}">${kind.word}</span>
    </header>
    ${body(e, index)}
    ${repair(e)}
    ${writes ? messageForm(e, index) : nothing}
    <div class="session-card-actions">
      ${canSend && !writes ? sendButton(e, index, sent) : nothing}
      <a class="btn quiet" href=${ctx.termUrl(e.machine, e.name)} target="_blank" rel="noopener">Open</a>
      ${e.kind === "stuck" && goesOn ? html`<button class="btn quiet danger" type="button" @click=${() => stopSession(e)}>Stop</button>` : nothing}
      ${sent?.text ? html`<span class="session-card-answer">${sent.text}</span>` : nothing}
      ${e.instruction && e.kind !== "stuck" ? html`<details class="pull-sends"><summary>What it sends</summary><p class="step-card-text">${e.instruction}</p></details>` : nothing}
    </div>
  </div>`;
}
