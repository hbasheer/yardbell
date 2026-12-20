import { html, nothing } from "/vendor/lit-html/lit-html.js";
import { repeat } from "/vendor/lit-html/directives/repeat.js";

const SHOWN = 3;

export const STANDINGS = {
  blocked: { word: "Waiting for you", badge: "blocked" },
  failed: { word: "Needs a look", badge: "failed" },
  working: { word: "Working", badge: "busy" },
  waiting: { word: "Waiting", badge: "" },
  offline: { word: "Offline", badge: "" },
  done: { word: "Finished", badge: "done" },
  ended: { word: "Closed", badge: "" },
};

const CHEVRON = html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 4l4 4-4 4"/></svg>`;

export const sessionKey = (s) => `${s.machine}/${s.name}`;

export const lineKey = (l) => (l.run ? `run:${l.run}` : sessionKey(l));

// Colour is never the only sign: each stage says its name and state, to everybody or to a screen reader.
export function progressBar(stages, { standing = "", labels = false } = {}) {
  return html`<ol class="stages" aria-label="Steps">${stages.map((s) => {
    const now = s.state === "now";
    return html`<li class="${s.state} ${now ? standing : ""}" aria-current=${now ? "step" : nothing} title="${s.name}: ${s.state}"><span class=${labels ? "stage-name" : "visually-hidden"}>${s.name}<span class="visually-hidden">: ${s.state}</span></span></li>`;
  })}</ol>`;
}

export function progressLine(l, { href, labels, since, apart }) {
  const title = l.title || l.name;
  const where = [l.title ? l.name : "", l.machine && `on ${l.machine}`].filter(Boolean).join(" ");
  return html`<div class="progress-line ${l.state}" data-line=${lineKey(l)} title=${since ? `Started ${since}` : nothing}>
    <div class="progress-line-head">
      <span class="dot"></span>
      ${href
        ? html`<a class="progress-line-title" href=${href} target=${l.run ? nothing : "_blank"} rel=${l.run ? nothing : "noopener"}>${title}</a>`
        : html`<span class="progress-line-title">${title}</span>`}
      <span class="progress-line-where">${where}</span>
      ${apart ? html`<span class="progress-line-apart">${apart}</span>` : nothing}
      <span class="progress-line-now">${l.now}</span>
      ${href ? CHEVRON : nothing}
    </div>
    ${progressBar(l.stages, { standing: l.state, labels })}
  </div>`;
}

// A narrow page has no room for the session and machine of every line, only for what tells two apart.
function apartFrom(lines, l) {
  const twins = lines.filter((o) => o !== l && (o.title || o.name) === (l.title || l.name));
  if (!twins.length) return "";
  return l.machine && twins.some((o) => o.name === l.name) ? `on ${l.machine}` : l.name;
}

export function progressStrip(lines, { all, toggle, draw }) {
  const open = lines.filter((l) => l.open);
  if (!open.length) return nothing;
  const more = open.length - SHOWN;
  return html`<section class="progress-strip" aria-label="In progress">
    ${repeat(all ? open : open.slice(0, SHOWN), lineKey, (l) => draw(l, apartFrom(open, l)))}
    ${more > 0 ? html`<button class="link-btn" type="button" aria-expanded=${all ? "true" : "false"} @click=${toggle}>${all ? "Show fewer" : `and ${more} more`}</button>` : nothing}
  </section>`;
}
