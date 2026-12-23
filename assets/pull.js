(function () {
  // One word for a session's pull request, the most urgent first: what failed or cannot merge,
  // then what a reviewer asked for, then how far CI got.
  function status(p) {
    if (p.state === "merged") return { word: "merged", tone: "done" };
    if (p.state === "closed") return { word: "closed", tone: "" };
    if (p.ci === "failing") return { word: "CI failing", tone: "bad" };
    if (p.mergeable === "conflicting") return { word: "conflicts", tone: "bad" };
    if (p.review === "changes_requested") return { word: "changes requested", tone: "warn" };
    if (p.ci === "pending") return { word: "CI running", tone: "pending" };
    if (p.review === "approved") return { word: "approved", tone: "ok" };
    if (p.ci === "passing") return { word: "CI passing", tone: "ok" };
    return { word: p.draft ? "draft" : "open", tone: "" };
  }

  // GitLab numbers a merge request !12 where GitHub writes #12.
  function ref(p) {
    return `${p.forge === "gitlab" ? "!" : "#"}${p.number}`;
  }

  function noun(p) {
    return p.forge === "gitlab" ? "Merge request" : "Pull request";
  }

  // What the badge's word leaves out: where CI and the review stand, or that it was merged or closed.
  function details(p) {
    if (p.state === "merged" || p.state === "closed") return [p.state === "merged" ? "Merged" : "Closed"];
    const parts = [];
    const ci = { failing: p.forge === "gitlab" ? "Pipeline failing" : "CI failing", pending: "CI running", passing: "CI passing" }[p.ci];
    if (ci) parts.push(p.ci === "failing" && p.failed?.length ? `${ci} on ${p.failed.join(", ")}` : ci);
    if (p.mergeable === "conflicting") parts.push(p.base ? `Merge conflicts with ${p.base}` : "Merge conflicts");
    const review = { approved: "Approved", changes_requested: "Changes requested", review_required: "Review required" }[p.review];
    if (review) parts.push(review);
    return parts;
  }

  function describe(p) {
    const head = `${noun(p)} ${ref(p)}${p.title ? `: ${p.title}` : ""}${p.draft ? " (draft)" : ""}`;
    return `${[head, ...details(p)].join(". ")}.`;
  }

  // Asks for a review of a session's branch and gives back the page that shows it.
  async function review(machine, name) {
    const res = await fetch("/api/reviews", {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify({ machine, name }),
    });
    if (res.status === 401) {
      location.href = "/login";
      throw new Error("logged out");
    }
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `Request failed (${res.status})`);
    return `/ui/reviews?r=${encodeURIComponent(data.id)}`;
  }

  // Where the newest review of a session's branch stands, shown beside its pull request badge.
  function reviewMark(s) {
    const r = s?.review;
    if (!r) return null;
    const href = r.review ? `/ui/reviews?r=${encodeURIComponent(r.review)}` : `/dispatch?c=${encodeURIComponent(r.conversation)}`;
    const head = s.pull?.head;
    if (["ready", "changes"].includes(r.state) && head && r.commit && r.commit !== head) {
      return { word: "reviewed an older commit", tone: "", href, title: `The newest review was of ${r.commit.slice(0, 7)}. ${noun(s.pull)} ${ref(s.pull)} is now at ${head.slice(0, 7)}.` };
    }
    switch (r.state) {
      case "asking": return { word: "review waiting", tone: "pending", href, title: r.review ? "There are new commits. A review of them waits for your yes." : "A review of this branch waits for you in Dispatch." };
      case "queued": return { word: "review queued", tone: "pending", href, title: "Yardbell asks the session for a review as soon as it is idle." };
      case "reviewing": return { word: "reviewing", tone: "pending", href, title: "This branch is being read and its tests are run." };
      case "ready": return { word: "review: ready", tone: "ok", href, title: "The newest review found nothing that needs changing." };
      default: {
        const word = r.counted ? `review: ${r.counted}` : "review: changes needed";
        const tone = { high: "bad", medium: "warn", low: "" }[r.top] ?? "warn";
        return { word, tone, href, title: `The newest review asks for changes${r.top ? `; the most serious is ${r.top}` : ""}.` };
      }
    }
  }

  function reviewable(s) {
    return Boolean(s?.tmux && s.pull?.state === "open" && !s.stale);
  }

  // How risky the changed files are, from the rules in Settings.
  function riskMark(p) {
    if (!p || p.state !== "open") return null;
    if (p.risk_why) return { word: "risk unknown", tone: "", title: `Yardbell could not read the changed files: ${p.risk_why}` };
    if (!p.risk) return null;
    const level = p.risk.level;
    const reasons = p.risk.reasons || [];
    return {
      word: `${level} risk`,
      tone: { high: "bad", medium: "warn", low: "" }[level] ?? "",
      title: reasons.length ? reasons.join(". ") : "Nothing in the changed files is on the risky list.",
    };
  }

  // The server works out from Settings up to which risk a tap stands in for an approval, so every app agrees.
  function tapApproves(p) {
    return p.review !== "approved" && p.tap_approves === true;
  }

  function tapText(p, forge) {
    if (!tapApproves(p)) return "";
    const level = p.risk?.level;
    if (!level) return ` Nobody approved it on ${forge}. Its risk is not known, so your tap approves it.`;
    const why = level !== "low" && p.risk?.reasons?.length ? ` (${p.risk.reasons.join("; ")})` : "";
    return ` Nobody approved it on ${forge}. It is ${level} risk${why}, so your tap approves it.`;
  }

  // GitHub can take a moment to say whether a pull request merges cleanly, so only a known conflict
  // keeps an approved, green one out of Ready to merge.
  function ready(p) {
    return !p.draft && (p.review === "approved" || tapApproves(p)) && (p.ci === "passing" || p.ci === "none") && p.mergeable !== "conflicting";
  }

  function deployText(p) {
    const before = (p.deploy_before || []).map((step) => step.replace(/\.$/, ""));
    const said = before.length ? ` Before the deploy: ${before.join("; ")}.` : "";
    const after = p.deploy_after || 0;
    return after ? `${said} After the deploy: ${after} ${after === 1 ? "step" : "steps"}.` : said;
  }

  function mergeText(p) {
    const forge = p.forge === "gitlab" ? "GitLab" : "GitHub";
    const tap = tapText(p, forge);
    return {
      title: `Merge ${ref(p)}?`,
      body: `${p.title ? `${p.title}. ` : ""}It merges into ${p.base || "its base branch"} on ${forge}, the way Settings says, and only if nothing was pushed to the ${noun(p).toLowerCase()} since this page showed it. The branch is kept.${tap}${deployText(p)}`,
    };
  }

  function sureText(risk) {
    const named = [...new Set((risk.reasons || []).map((r) => r.split(": ")[0]))].join(", ");
    const what = risk.level === "unknown" ? "Its risk is not known" : `This is ${risk.level} risk`;
    return `${what}${named ? `: ${named}` : ""}. Merge it anyway?`;
  }

  async function post(s, sure) {
    const res = await fetch(`/sessions/${encodeURIComponent(s.machine)}/${encodeURIComponent(s.tmux)}/merge`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify(sure ? { head: s.pull.head, sure: true } : { head: s.pull.head }),
    });
    if (res.status === 401) {
      location.href = "/login";
      throw new Error("logged out");
    }
    return { res, data: res.ok ? {} : await res.json().catch(() => ({})) };
  }

  // The server asks once more when nobody approved it and it is not low risk: the second tap is sure.
  async function merge(s) {
    let { res, data } = await post(s, false);
    if (!res.ok && data.risk && window.YardbellShell?.confirm) {
      const sure = await window.YardbellShell.confirm(sureText(data.risk), "", { confirm: "Merge it", danger: true });
      if (!sure) return null;
      ({ res, data } = await post(s, true));
    }
    if (!res.ok) throw new Error(data.error || `Request failed (${res.status})`);
    return ref(s.pull);
  }

  window.YardbellPull = { status, describe, details, ref, noun, review, reviewable, reviewMark, riskMark, ready, mergeText, merge };
})();
