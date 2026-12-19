(function () {
  const esc = (value) => String(value ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const SHOWN = 10;
  const NOW = { active: "working now", blocked: "waiting for you now", idle: "idle now" };
  const TOOL = '<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5 6 8l-3 3.5M8 11.5h5"/></svg>';
  const PULL = '<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="12.5" r="1.5"/><path d="M4.5 5v6M11.5 11V7a2 2 0 0 0-2-2H7"/></svg>';
  const CHEVRON = '<svg class="icon ins-chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4"/></svg>';
  const FLASK = '<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 2.5h4M6.5 2.5v4L3 12.5a1 1 0 0 0 .9 1.5h8.2a1 1 0 0 0 .9-1.5L9.5 6.5v-4"/></svg>';

  function duration(secs) {
    const mins = Math.floor(secs / 60);
    if (mins < 1) return "under a minute";
    if (mins < 60) return `${mins} min`;
    const h = Math.floor(mins / 60);
    return mins % 60 ? `${h} h ${mins % 60} min` : `${h} h`;
  }

  function clock(stamp) {
    const d = new Date(stamp);
    if (Number.isNaN(d.getTime())) return "";
    return d.toDateString() === new Date().toDateString() ? hour(stamp) : `${d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${hour(stamp)}`;
  }

  function hour(stamp) {
    const d = new Date(stamp);
    return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  }

  function day(stamp) {
    const d = new Date(stamp);
    if (Number.isNaN(d.getTime())) return "";
    const today = new Date();
    if (d.toDateString() === today.toDateString()) return "Today";
    const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
    if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
    const year = d.getFullYear() === today.getFullYear() ? undefined : "numeric";
    return d.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year });
  }

  function times(n, one, many = `${one}s`) {
    return `${n} ${n === 1 ? one : many}`;
  }

  function capital(text) {
    return text.charAt(0).toUpperCase() + text.slice(1);
  }

  function testResults(t) {
    return t.runs.filter((r) => r.kind === "test" && r.ok !== undefined);
  }

  function where(data) {
    const t = data.timeline;
    if (!t) return data.machine;
    return [data.machine, t.folder, t.branch, t.agent, `${t.started ? "started" : "watched since"} ${clock(t.since)}`].filter(Boolean).join(" · ");
  }

  function totals(t) {
    const { working, waiting } = t.totals;
    const spent = [working > 0 && `worked ${duration(working)}`, waiting >= 60 && `waited for you ${duration(waiting)}`].filter(Boolean).join(", ");
    const tests = testResults(t);
    const failed = tests.filter((r) => !r.ok).length;
    const result = !failed ? " passed" : failed === tests.length ? " failed" : `, ${failed} failed`;
    const line = [spent, tests.length && `${times(tests.length, "test run")}${result}`].filter(Boolean).map((part) => `${capital(part)}.`).join(" ");
    return line ? `<p class="ins-totals">${esc(line)}</p>` : "";
  }

  const MARKS = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\([^)\s]+\)/g;

  function plain(text) {
    return text.replace(MARKS, (_, code, bold, label) => code ?? plain(bold ?? label));
  }

  // The first line that says something, so no heading, table or block of code.
  function firstLine(text) {
    let fenced = false;
    const lines = text.split("\n").flatMap((raw) => {
      const line = raw.trim();
      const fence = line.startsWith("```");
      if (fence) fenced = !fenced;
      return line && !fence && !fenced ? [line] : [];
    });
    const says = lines.find((line) => !/^(#{1,6}\s|\||[-*_]{3,}$)/.test(line)) ?? lines[0] ?? "";
    return plain(says.replace(/^(#{1,6}|[-*+>]|\d+[.)])\s+/, ""));
  }

  function told(r, activity) {
    const asks = firstLine(r.question);
    if (asks) return r.open ? { text: `Waiting for you: ${asks}`, tone: "warn" } : { text: `It asked: ${asks}`, tone: "" };
    if (r.open) return activity === "blocked" ? { text: "Waiting for you", tone: "warn" } : { text: "Working now", tone: "ok" };
    return { text: firstLine(r.answer) || "No answer.", tone: "" };
  }

  function statusOf(data) {
    if (data.timeline?.ended) return { word: "Ended", tone: "" };
    if (!data.live) return { word: "No longer running", tone: "" };
    const now = NOW[data.activity];
    return { word: now ? `Running, ${now}` : "Running", tone: { active: "ok", blocked: "warn" }[data.activity] || "" };
  }

  function pulled(p) {
    if (!p) return "";
    const P = window.YardbellPull;
    const { word, tone } = P.status(p);
    const says = P.details(p);
    return `<div class="ins-pull"><span class="ins-mark" title="${esc(P.noun(p))}" aria-hidden="true">${PULL}</span>
      <a href="${esc(p.url)}" target="_blank" rel="noopener"><span class="ins-pull-ref">${esc(P.ref(p))}</span> ${esc(p.title)}</a>
      <span class="pr-badge ${tone}">${esc(word)}</span>${says.length ? `<span class="ins-pull-says">${esc(says.join(". "))}.</span>` : ""}</div>`;
  }

  function runList(runs) {
    return `<ul class="ins-runs">${runs.map((r) => {
      const icon = { pull: PULL, test: FLASK }[r.kind] || TOOL;
      const text = r.url ? `<a href="${esc(r.url)}" target="_blank" rel="noopener">${esc(r.text)}</a>` : r.kind === "pull" ? esc(r.text) : `<code>${esc(r.text)}</code>`;
      const result = r.ok === true ? `<span class="ins-result ok">Passed</span>` : r.ok === false ? `<span class="ins-result bad">Failed</span>` : "";
      return `<li><span class="ins-time">${r.at ? esc(hour(r.at)) : ""}</span><span class="ins-mark">${icon}</span><span class="ins-text">${text}</span>${result}</li>`;
    }).join("")}</ul>`;
  }

  function part(title, body, note = "") {
    return `<section class="ins-part"><h3>${title}</h3>${note ? `<p class="help">${note}</p>` : ""}${body}</section>`;
  }

  function lines(items, kind = "") {
    return `<ul class="${kind}">${items.map((text) => `<li>${esc(text)}</li>`).join("")}</ul>`;
  }

  function opened(r, says) {
    return [
      r.answer && `<div class="msg md ins-answer" data-markdown="answer"></div>`,
      r.question && part(r.open ? "It asks you" : "It asked", `<div class="msg md ins-answer" data-markdown="question"></div>`),
      !r.question && (r.open || !r.answer) && `<p class="ins-told ${says.tone}">${esc(says.text)}</p>`,
      r.files.length && part("Files", lines(r.files, "ins-files")),
      r.news.length && part("Tests and pull requests", runList(r.news)),
      r.did.length && part("Steps", lines(r.did.map((a) => a.what)), r.more ? `${esc(times(r.more, "older step"))} not shown.` : ""),
    ].filter(Boolean).join("");
  }

  function requestRow(r, activity) {
    const says = told(r, activity);
    const took = capital([r.seconds > 0 && duration(r.seconds), r.summary].filter(Boolean).join(", "));
    return `<li><details class="ins-request" data-request="${esc(r.at)}"><summary><span class="ins-time">${esc(hour(r.at))}</span>
      <span class="ins-words"><span class="ins-asked">${esc(r.asked.join("\n"))}</span><span class="ins-told ${says.tone}">${esc(says.text)}</span>${took ? `<span class="ins-took">${esc(took)}</span>` : ""}</span>${CHEVRON}</summary>
      <div class="ins-opened">${opened(r, says)}</div></details></li>`;
  }

  // The next ones, newest first. `shown` is the time of the last one that already shows.
  function requestRows(data, shown) {
    const rows = data.requests.filter((r) => !shown || r.at < shown).reverse();
    let last = shown ? day(shown) : "Today";
    return rows.slice(0, SHOWN).map((r) => {
      const at = day(r.at);
      const head = at !== last ? `<li class="ins-day">${esc(at)}</li>` : "";
      last = at;
      return head + requestRow(r, data.activity);
    }).join("");
  }

  function earlier(data, shown) {
    const left = data.older + data.requests.filter((r) => r.at < shown).length;
    if (left > 0) return `<button class="link-btn" type="button" data-ins="earlier">${left > SHOWN ? `Show ${SHOWN} of ${left} earlier` : `Show ${left} earlier`}</button>`;
    return data.work.partial ? `<p class="help">This is a long session, so its oldest requests are not shown.</p>` : "";
  }

  function requests(data) {
    if (!data.requests.length) return `<p class="help">No request yet.</p>`;
    const shared = data.work.shared ? `<p class="help ins-shared">Another session runs in this folder, so this may be from that session.</p>` : "";
    return `${shared}<ol class="ins-requests">${requestRows(data)}</ol><div class="ins-earlier">${earlier(data, data.requests.at(-SHOWN)?.at ?? data.requests[0].at)}</div>`;
  }

  function screen(data) {
    if (data.work?.screen) return `<pre class="ins-task">${esc(data.work.screen)}</pre>`;
    return `<p class="help">${data.scrollback_error ? `Could not read the terminal: ${esc(data.scrollback_error)}` : "Yardbell cannot show the terminal of this session."}</p>`;
  }

  function terminal(data, tests) {
    return `${tests.length ? part("Test runs", runList(tests)) : ""}${part("End of its terminal", screen(data), "Yardbell cannot read what was asked in this session, so this is what its terminal shows.")}`;
  }

  function empty(data) {
    return `<div class="ins-empty"><p class="ins-empty-title">Nothing recorded yet</p>
      <p>Yardbell checks ${esc(data.machine)} regularly and has not seen this session since it appeared. Open Insights again in a moment.</p></div>`;
  }

  function task(data) {
    const from = data.from
      ? `<p class="help">From the task <strong>${esc(data.from.name)}</strong>, version ${data.from.version}${data.from.current !== data.from.version ? `. It is at version ${data.from.current} now` : ""}.</p>`
      : "";
    if (!data.task) return from && part("Task", from);
    return part("Task", `<pre class="ins-task">${esc(data.task)}</pre>${from}`, "The prompt this session started with.");
  }

  function details(data, seen) {
    const t = data.timeline;
    const facts = [
      ["Title", data.work?.title],
      t && [t.started ? "Started" : "Watched since", clock(t.since)],
      t?.ended && ["Ended", clock(t.ended)],
      ["Machine", data.machine],
      ["Folder", t?.folder],
      ["Branch", t?.branch],
      ["Agent", t?.agent],
    ].filter((fact) => fact?.[1]);
    const late = t && !t.started ? `<p class="help">It was already running when Yardbell started watching it, so the times count from then.</p>` : "";
    const ended = data.requests && (data.work?.screen || data.scrollback_error) ? part("End of its terminal", screen(data)) : "";
    return `<details class="pl-fold"><summary>Details</summary><div class="ins-opened">
      <dl class="ins-facts">${facts.map(([k, v]) => `<div${k === "Title" ? ` class="wide"` : ""}><dt>${k}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl>${late}
      ${task(data)}${seen.length ? part("What else Yardbell saw", runList(seen), "Newest first. Those without a time are from before Yardbell watched it.") : ""}${ended}</div></details>`;
  }

  function body(data) {
    const t = data.timeline;
    const { word, tone } = statusOf(data);
    const tests = t && !data.requests ? testResults(t).reverse() : [];
    const seen = data.requests ? [] : [...data.earlier, ...(t?.runs ?? []).filter((r) => !tests.includes(r))].reverse();
    const main = data.requests ? requests(data) : t || data.work?.screen ? terminal(data, tests) : empty(data);
    return `<div class="ins-top"><h2>Insights for ${esc(data.name)}</h2><span class="pr-badge ${tone}">${esc(word)}</span><p class="ins-where">${esc(where(data))}</p></div>
      <div class="ins-body">${pulled(data.pull)}${t ? totals(t) : ""}${main}${details(data, seen)}</div>
      <div class="dialog-foot">
        <p class="where">Asks Dispatch to read this session and propose a clearer prompt for next time.</p>
        <button class="btn quiet" type="button" data-ins="close">Close</button>
        <button class="btn primary" type="button" data-ins="suggest">Suggest a better prompt</button>
      </div>`;
  }

  async function drawAnswers(dialog, data) {
    const blank = [...dialog.querySelectorAll("[data-markdown]:empty")];
    if (!blank.length) return;
    const [{ render }, { markdown }] = await Promise.all([import("/vendor/lit-html/lit-html.js"), import("/markdown.js")]);
    for (const box of blank) {
      const at = box.closest("[data-request]").dataset.request;
      render(markdown(data.requests.find((r) => r.at === at)[box.dataset.markdown]), box);
    }
  }

  async function load(machine, name, all = false) {
    const res = await fetch(`/sessions/${encodeURIComponent(machine)}/${encodeURIComponent(name)}/insights${all ? "?all=1" : ""}`, { headers: { Accept: "application/json" } });
    if (res.status === 401) {
      location.href = "/login";
      throw new Error("Log in again");
    }
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `Request failed (${res.status})`);
    return data;
  }

  // onSuggest gets the session's insights, with the message for Dispatch in `suggest`.
  function open({ machine, name, onSuggest }) {
    const dialog = document.createElement("dialog");
    dialog.className = "ins-dialog";
    dialog.setAttribute("aria-label", `Insights for ${name}`);
    dialog.innerHTML = `<div class="ins-top"><h2>Insights for ${esc(name)}</h2><p class="ins-where">Reading ${esc(name)} on ${esc(machine)}…</p></div>
      <div class="ins-body"></div>
      <div class="dialog-foot"><p class="where"></p><button class="btn quiet" type="button" data-ins="close">Close</button></div>`;
    document.body.append(dialog);
    const back = document.activeElement;
    dialog.addEventListener("close", () => {
      dialog.remove();
      if (back instanceof HTMLElement && back.isConnected) back.focus();
    });
    let data = null;
    const showEarlier = async (button) => {
      button.disabled = true;
      button.textContent = "Reading earlier requests…";
      const foot = dialog.querySelector(".ins-earlier");
      const shown = () => [...dialog.querySelectorAll("[data-request]")].at(-1).dataset.request;
      let failed = "";
      try {
        if (data.older) data = await load(machine, name, true);
        if (!dialog.isConnected) return;
        dialog.querySelector(".ins-requests").insertAdjacentHTML("beforeend", requestRows(data, shown()));
        await drawAnswers(dialog, data);
      } catch (err) {
        failed = `<p class="wt-error" role="alert">${esc(err.message)}</p>`;
      }
      foot.innerHTML = failed + earlier(data, shown());
      foot.querySelector("button")?.focus();
    };
    dialog.addEventListener("click", (e) => {
      const b = e.target.closest("[data-ins]");
      if (!b) return;
      if (b.dataset.ins === "close") dialog.close();
      if (b.dataset.ins === "earlier") showEarlier(b);
      if (b.dataset.ins === "suggest" && data) {
        dialog.close();
        onSuggest?.(data);
      }
    });
    dialog.showModal();
    load(machine, name)
      .then((loaded) => {
        if (!dialog.isConnected) return;
        data = loaded;
        dialog.innerHTML = body(data);
        dialog.querySelector('[data-ins="suggest"]').focus();
        return drawAnswers(dialog, data);
      })
      .catch((err) => {
        if (!dialog.isConnected) return;
        dialog.querySelector(".ins-where").outerHTML = `<p class="wt-error" role="alert">${esc(err.message)}</p>`;
      });
  }

  // Pages other than Dispatch hand the request over this way, so Dispatch starts it only when
  // the person picked it here, never from a link.
  const KEY = "yardbell.suggest";

  function handOver(data) {
    try {
      sessionStorage.setItem(KEY, JSON.stringify({ machine: data.machine, name: data.name, at: Date.now() }));
    } catch {}
    location.href = "/dispatch";
  }

  function takeOver() {
    try {
      const raw = sessionStorage.getItem(KEY);
      sessionStorage.removeItem(KEY);
      const wanted = raw ? JSON.parse(raw) : null;
      return wanted && Date.now() - wanted.at < 60000 ? wanted : null;
    } catch {
      return null;
    }
  }

  window.YardbellInsights = { open, load, handOver, takeOver };
})();
