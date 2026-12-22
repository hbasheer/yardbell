import { html, nothing } from "/vendor/lit-html/lit-html.js";
import { inline } from "/markdown.js";

const TRASH = html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"/></svg>`;

let ctx = null;
const ticked = new Set();
const sending = new Set();
const asked = new Map();

export function setup(context) {
  ctx = context;
}

const keyOf = (group) => JSON.stringify(group.from);
const ofRun = (group) => group.from.kind === "run";

// One kept for later is decided on its card, and still waits in the list.
function waits(item, inList) {
  return !item.busy && (item.choice === null || (inList && item.choice === "later"));
}

// One alone is chosen from the start, so its buttons work at once.
function chosenOf(group, inList) {
  const left = group.items.filter((i) => waits(i, inList));
  return left.length === 1 ? left : left.filter((i) => ticked.has(i.id));
}

// One on its way is sent or made anyway, so a Delete leaves it out.
function deletable(group) {
  const free = group.items.filter((i) => !i.busy);
  const picked = free.filter((i) => ticked.has(i.id));
  return (picked.length ? picked : free).map((i) => i.id);
}

function told(group, choice, reply) {
  if (choice === "ticket") return `Made ${(reply.made || []).map((m) => m.id).join(", ")}.`;
  if (choice === "todo") return `Added ${(reply.added || []).join(", ")} to To do.`;
  if (choice !== "now") return "";
  return ofRun(group) ? "The run goes back to its agent. You approve the new result." : `Sent to ${group.from.name}.`;
}

async function send(group, ids, choice, team) {
  const key = keyOf(group);
  sending.add(key);
  ctx.draw();
  try {
    const reply = choice === "undo"
      ? await ctx.api("POST", "/api/follow-ups/undo", { ids })
      : await ctx.api("POST", "/api/follow-ups/decide", { ids, choice, ...(team ? { team } : {}) });
    if (reply.teams) {
      asked.set(key, { ids, teams: reply.teams, team: "" });
    } else {
      asked.delete(key);
      for (const id of ids) ticked.delete(id);
      const message = told(group, choice, reply);
      if (message) ctx.toast(message, "ok");
    }
  } catch (err) {
    ctx.toast(err.message);
  }
  await ctx.reload();
  sending.delete(key);
  ctx.draw();
}

async function remove(group) {
  const ids = deletable(group);
  if (!ids.length) return;
  const one = ids.length === 1;
  const sure = await ctx.confirm(
    one ? "Delete this follow-up?" : `Delete ${ids.length} follow-ups?`,
    one ? "It will not come back, even if the agent lists it again." : "They will not come back, even if the agent lists them again.",
    { confirm: "Delete", danger: true },
  );
  if (!sure) return;
  const key = keyOf(group);
  sending.add(key);
  ctx.draw();
  try {
    await ctx.api("POST", "/api/follow-ups/delete", { ids });
    for (const id of ids) ticked.delete(id);
    asked.delete(key);
  } catch (err) {
    ctx.toast(err.message);
  }
  await ctx.reload();
  sending.delete(key);
  ctx.draw();
}

function outcome(group, i) {
  if (i.busy) return { ticket: "Making the ticket", todo: "Adding to To do" }[i.choice] || "Sending";
  if (i.choice === "now") return "In this change";
  if (i.choice === "later") return "Kept for later";
  if (i.choice === "todo") return html`Moved to <a href="/ui/todo">To do</a>`;
  if (i.choice === "ticket") return i.made ? html`<a href=${i.made.url} target="_blank" rel="noopener">${i.made.id}</a>` : "Linear ticket";
  return html`Dropped <button class="link-btn" type="button" ?disabled=${sending.has(keyOf(group))} @click=${() => send(group, [i.id], "undo")}>Undo</button>`;
}

function row(group, i, many, inList) {
  const text = html`<span class="fu-text">${inline(i.text)}${i.urgent ? html` <span class="badge blocked">Urgent</span>` : nothing}${i.note ? html`<small>${i.note}</small>` : nothing}</span>`;
  if (!waits(i, inList)) return html`<li class="fu-item decided">${text}<span class="fu-state">${outcome(group, i)}</span></li>`;
  if (!many) return html`<li class="fu-item">${text}</li>`;
  const tick = (ev) => {
    ev.target.checked ? ticked.add(i.id) : ticked.delete(i.id);
    ctx.draw();
  };
  return html`<li class="fu-item"><label class="check"><input type="checkbox" .checked=${ticked.has(i.id)} @change=${tick}>${text}</label></li>`;
}

function teamQuestion(group, question) {
  const key = keyOf(group);
  const pick = (ev) => {
    question.team = ev.target.value;
    ctx.draw();
  };
  const cancel = () => {
    asked.delete(key);
    ctx.draw();
  };
  return html`<div class="fu-team">
    <label>Which team gets ${question.ids.length === 1 ? "the ticket" : "the tickets"}?
      <select @change=${pick}><option value="" ?selected=${!question.team}>Choose a team</option>${question.teams.map((t) => html`<option value=${t.id} ?selected=${question.team === t.id}>${t.name}</option>`)}</select></label>
    <p class="help">Yardbell remembers it for work that has no ticket. You can change it in Settings.</p>
    <div class="fu-actions">
      <button class="btn primary" type="button" ?disabled=${!question.team || sending.has(key)} @click=${() => send(group, question.ids, "ticket", question.team)}>${question.ids.length === 1 ? "Make the ticket" : "Make the tickets"}</button>
      <button class="btn quiet" type="button" @click=${cancel}>Cancel</button>
    </div>
  </div>`;
}

export function followUps(group, inList = false) {
  const left = group.items.filter((i) => waits(i, inList));
  const many = left.length > 1;
  const chosen = chosenOf(group, inList);
  const ids = chosen.map((i) => i.id);
  const off = !ids.length || sending.has(keyOf(group));
  const question = asked.get(keyOf(group));
  const button = (choice, label, title, look = "") => html`<button class="btn ${look}" type="button" data-choice=${choice} title=${title} ?disabled=${off} @click=${() => send(group, ids, choice)}>${label}</button>`;
  const all = () => {
    const tickAll = chosen.length < left.length;
    for (const i of left) tickAll ? ticked.add(i.id) : ticked.delete(i.id);
    ctx.draw();
  };
  const later = left.some((i) => i.choice === null && (!inList || i.urgent));
  const kept = inList && left.some((i) => i.choice === "later");
  const notKept = chosen.some((i) => i.choice !== "later");
  return html`<div class="fu">
    <ul class="fu-items">${group.items.map((i) => row(group, i, many, inList))}</ul>
    ${question ? teamQuestion(group, question) : !left.length ? nothing : html`<div class="fu-actions">
      ${group.now ? button("now", "Do it now", ofRun(group) ? "The run goes back to the step that writes the code, and you approve the new result" : "Sends it to this session, to do in the same change") : nothing}
      ${button("ticket", ids.length > 1 ? `${ids.length} Linear tickets` : "Linear ticket", "Makes a ticket in Linear, which your team sees")}
      ${later ? button("later", "Later", "Keeps it in the list on the Proposals page") : nothing}
      ${kept ? html`<button class="btn" type="button" data-choice="todo" title=${notKept ? "Only follow-ups kept for later move to To do" : "Makes it an item of your To do list, in the project of its folder"} ?disabled=${off || notKept} @click=${() => send(group, ids, "todo")}>Add to To do</button>` : nothing}
      ${button("drop", "Drop", "Takes it away. You can undo that for a moment", "quiet danger")}
      ${many ? html`<button class="link-btn fu-all" type="button" @click=${all}>${chosen.length < left.length ? "Choose all" : "Choose none"}</button>` : nothing}
    </div>`}
  </div>`;
}

// A session can have several cards, and its follow-ups are on the newest of them.
export function onCard(index, { machine, name }) {
  const is = (x) => x.machine === machine && x.name === name;
  const group = ctx.followUps().find((g) => g.from.kind === "session" && is(g.from));
  if (!group) return nothing;
  const newest = ctx.events().findLastIndex((e) => (e.role === "session" && is(e)) || (e.role === "results" && e.children?.some(is)));
  return newest === index ? html`<section class="fu-on-card"><h4 class="step-card-label">Follow-ups</h4>${followUps(group)}</section>` : nothing;
}

function origin(group) {
  const { from, work } = group;
  const name = ofRun(group) ? work.label || from.name : from.name;
  const open = ofRun(group) ? `/pipeline?p=${encodeURIComponent(from.pipeline)}&run=${encodeURIComponent(from.run)}` : `/dispatch?c=${encodeURIComponent(from.conversation)}`;
  const where = ofRun(group) ? `Run of ${from.name}` : `Session on ${from.machine}${work.label ? `, ${work.label}` : ""}`;
  return html`<div class="step-card-title">
    <strong>${group.there ? html`<a href=${open}>${name}</a>` : name}</strong>
    <span class="step-card-where">${where}${work.pull ? html` · <a href=${work.pull} target="_blank" rel="noopener">Pull request</a>` : nothing}</span>
  </div>`;
}

export function card(group) {
  const chosen = group.items.some((i) => !i.busy && ticked.has(i.id));
  const what = chosen ? "Deletes the chosen follow-ups" : "Deletes every follow-up on this card";
  const off = !deletable(group).length || sending.has(keyOf(group));
  return html`<article class="step-card fu-card"><header class="step-card-head">${origin(group)}<button class="btn quiet danger pr-delete" type="button" title=${what} aria-label=${what} ?disabled=${off} @click=${() => remove(group)}>${TRASH}</button></header>${followUps(group, true)}</article>`;
}
