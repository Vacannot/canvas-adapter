"use strict";

const state = {
  sample: new URLSearchParams(window.location.search).has("sample"),
  config: null,
  configLoaded: false,
  data: null,
  days: 7,
  daysBack: 14,
  lateSince: 60,
  lastFetch: 0,
  inFlight: false,
  timer: 0,
  lang: navigator.language || "en",
};

const CARDS = [
  { id: "late", section: "late", render: renderLate },
  { id: "upcoming", section: "upcoming", render: renderUpcoming },
  { id: "announcements", section: "news", render: renderAnnouncements },
  { id: "grades", section: "grades", render: renderGrades },
  { id: "feedback", section: "grades", render: renderFeedback },
  { id: "schedule", section: "schedule", render: renderSchedule },
];

const dtFmt = new Intl.DateTimeFormat(state.lang, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
const dayFmt = new Intl.DateTimeFormat(state.lang, { month: "short", day: "numeric" });
const relFmt = new Intl.RelativeTimeFormat(state.lang, { numeric: "auto" });

function safeUrl(url) {
  return typeof url === "string" && /^https?:\/\//i.test(url) ? url : null;
}

function el(tag, attrs, ...children) {
  const node = document.createElement(tag);
  if (attrs) {
    for (const [key, value] of Object.entries(attrs)) {
      if (value === null || value === undefined) continue;
      if (key === "href") {
        const url = safeUrl(value);
        if (url) node.setAttribute("href", url);
      } else if (key === "class") {
        node.className = value;
      } else {
        node.setAttribute(key, value);
      }
    }
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

function isSectionError(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value) && typeof value.error === "string";
}

function num(value, fallback) {
  // Number(null) and Number("") are 0, which would turn "no score yet" into "0%".
  if (value === null || value === undefined || value === "") return fallback;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function relDiff(diffSec) {
  const abs = Math.abs(diffSec);
  let value;
  let unit;
  if (abs < 60) { value = Math.round(diffSec); unit = "second"; }
  else if (abs < 3600) { value = Math.round(diffSec / 60); unit = "minute"; }
  else if (abs < 86400) { value = Math.round(diffSec / 3600); unit = "hour"; }
  else if (abs < 86400 * 45) { value = Math.round(diffSec / 86400); unit = "day"; }
  else if (abs < 86400 * 365) { value = Math.round(diffSec / (86400 * 30.44)); unit = "month"; }
  else { value = Math.round(diffSec / (86400 * 365.25)); unit = "year"; }
  return relFmt.format(value, unit);
}

function relTime(iso) {
  if (!iso) return "";
  const time = new Date(iso).getTime();
  if (!Number.isFinite(time)) return "";
  return relDiff((time - Date.now()) / 1000);
}

function sinceFetch(ms) {
  const diffSec = (Date.now() - ms) / 1000;
  if (diffSec < 45) return "just now";
  return relDiff(diffSec);
}

function parseDate(iso) {
  if (!iso) return null;
  const time = new Date(iso).getTime();
  return Number.isFinite(time) ? new Date(time) : null;
}

function fmtDate(iso) {
  const date = parseDate(iso);
  return date ? dtFmt.format(date) : null;
}

function fmtDay(iso) {
  const date = parseDate(iso);
  return date ? dayFmt.format(date) : "";
}

function startOfDay(date) {
  const copy = new Date(date);
  copy.setHours(0, 0, 0, 0);
  return copy.getTime();
}

function calendarDayDiff(iso) {
  const date = parseDate(iso);
  if (!date) return null;
  return Math.round((startOfDay(date) - startOfDay(new Date())) / 86400000);
}

function pointsText(points) {
  const value = num(points, null);
  return value === null ? "" : `${value} pts`;
}

function cardMsg(body, text, modifier) {
  body.append(el("p", { class: modifier ? `card-msg card-msg--${modifier}` : "card-msg" }, text));
}

function assignmentItem(item, badgeClass, badgeText) {
  const badge = badgeText ? el("span", { class: `badge ${badgeClass}` }, badgeText) : null;
  const link = el("a", { class: "item-title", href: item.html_url, target: "_blank", rel: "noopener noreferrer" }, item.assignment || "Untitled");
  const meta = [];
  if (item.course) meta.push(item.course);
  const due = fmtDate(item.due_at);
  const rel = relTime(item.due_at);
  meta.push(due ? (rel ? `${due} (${rel})` : due) : "no due date");
  const pts = pointsText(item.points_possible);
  if (pts) meta.push(pts);
  return el("li", { class: "item" }, badge, link, el("span", { class: "item-meta" }, meta.join(" · ")));
}

function renderAssignmentList(body, items, badgeFn, emptyText) {
  if (!Array.isArray(items) || items.length === 0) {
    cardMsg(body, emptyText, "empty");
    return;
  }
  const list = el("ul", { class: "item-list" });
  for (const item of items) {
    const [badgeClass, badgeText] = badgeFn(item);
    list.append(assignmentItem(item, badgeClass, badgeText));
  }
  body.append(list);
}

function renderLate(body, section) {
  renderAssignmentList(body, section, () => ["badge-late", "Late"], "Nothing late — nice work!");
}

function renderUpcoming(body, section) {
  renderAssignmentList(body, section, (item) => {
    if (!item.due_at) return ["badge-due", "No due date"];
    const days = num(item.days_until_due, null);
    const dayDiff = days !== null && days >= 0 ? days : calendarDayDiff(item.due_at);
    if (dayDiff !== null && Math.abs(dayDiff) <= 45) {
      return ["badge-due", `Due ${relFmt.format(dayDiff, "day")}`];
    }
    const rel = relTime(item.due_at);
    return rel ? ["badge-due", `Due ${rel}`] : ["badge-due", "No due date"];
  }, "Nothing due in the next few days.");
}

function renderAnnouncements(body, news) {
  const items = news.announcements;
  if (!Array.isArray(items) || items.length === 0) {
    cardMsg(body, "No new announcements.", "empty");
    return;
  }
  for (const item of items) {
    const url = safeUrl(item.html_url);
    const content = [el("p", { class: "ann-excerpt" }, item.excerpt || "No preview available.")];
    if (url) {
      content.push(el("a", { class: "item-title", href: url, target: "_blank", rel: "noopener noreferrer" }, "Open in Canvas"));
    }
    body.append(el("details", { class: "ann" },
      el("summary", {},
        el("span", { class: "ann-date" }, fmtDay(item.posted_at) || "—"),
        el("span", { class: "ann-course" }, item.course || ""),
        el("span", { class: "ann-title" }, item.title || "Untitled")),
      el("div", { class: "ann-body" }, content)));
  }
}

function renderGrades(body, section) {
  const rows = section.grades;
  if (!Array.isArray(rows) || rows.length === 0) {
    cardMsg(body, "No grades published yet.", "empty");
    return;
  }
  const tbody = el("tbody");
  for (const row of rows) {
    const score = num(row.current_score, null);
    tbody.append(el("tr", {},
      el("td", {}, row.course || "—"),
      el("td", {}, score === null ? "—" : `${score}%`),
      el("td", {}, row.current_grade || "—")));
  }
  body.append(el("table", { class: "tbl" },
    el("thead", {}, el("tr", {},
      el("th", { scope: "col" }, "Course"),
      el("th", { scope: "col" }, "Score"),
      el("th", { scope: "col" }, "Grade"))),
    tbody));
}

function renderFeedback(body, section) {
  const rows = section.recent_feedback;
  if (!Array.isArray(rows) || rows.length === 0) {
    cardMsg(body, "No new feedback.", "empty");
    return;
  }
  const list = el("ul", { class: "item-list" });
  for (const row of rows) {
    const parts = [];
    if (row.course) parts.push(row.course);
    const score = num(row.score, null);
    const points = num(row.points_possible, null);
    if (score !== null) parts.push(points !== null ? `${score} / ${points}` : String(score));
    // Skip the grade when it only repeats the score (e.g. "1 / 1 · 1"); keep "A", "complete", etc.
    if (row.grade && (score === null || num(row.grade, null) !== score)) parts.push(String(row.grade));
    if (row.graded_at) parts.push(`graded ${relTime(row.graded_at)}`);
    const comments = num(row.comment_count, 0);
    if (comments > 0) parts.push(`${comments} ${comments === 1 ? "comment" : "comments"}`);
    list.append(el("li", { class: "item" },
      el("a", { class: "item-title", href: row.html_url, target: "_blank", rel: "noopener noreferrer" }, row.assignment || "Untitled"),
      el("span", { class: "item-meta" }, parts.join(" · "))));
  }
  body.append(list);
}

function renderSchedule(body, section) {
  const events = Array.isArray(section.events) ? section.events : [];
  const todo = Array.isArray(section.todo) ? section.todo : [];
  if (events.length === 0 && todo.length === 0) {
    cardMsg(body, "Nothing scheduled and nothing to do.", "empty");
    return;
  }
  body.append(el("h3", { class: "card-sub" }, "Events"));
  if (events.length === 0) {
    cardMsg(body, "No events scheduled.", "empty");
  } else {
    const list = el("ul", { class: "item-list" });
    for (const event of events) {
      const when = event.all_day
        ? `${fmtDay(event.start_at)} · all day`
        : [fmtDate(event.start_at), fmtDate(event.end_at)].filter(Boolean).join(" – ");
      const meta = [event.course || "", when, event.location || ""].filter(Boolean).join(" · ");
      list.append(el("li", { class: "item" },
        el("a", { class: "item-title", href: event.html_url, target: "_blank", rel: "noopener noreferrer" }, event.title || "Untitled"),
        el("span", { class: "item-meta" }, meta)));
    }
    body.append(list);
  }
  body.append(el("h3", { class: "card-sub" }, "To-do"));
  if (todo.length === 0) {
    cardMsg(body, "Nothing on your to-do list.", "empty");
    return;
  }
  const tbody = el("tbody");
  for (const item of todo) {
    const statuses = Array.isArray(item.status) ? item.status.filter((s) => typeof s === "string" && s) : [];
    const statusCell = statuses.length
      ? el("td", {}, statuses.map((s) => el("span", { class: "badge badge-status" }, s)))
      : el("td", {}, "—");
    tbody.append(el("tr", {},
      el("td", {}, item.course || "—"),
      el("td", {}, el("a", { class: "item-title", href: item.html_url, target: "_blank", rel: "noopener noreferrer" }, item.title || "Untitled")),
      el("td", {}, fmtDate(item.due_at) || "—"),
      statusCell));
  }
  body.append(el("table", { class: "tbl" },
    el("thead", {}, el("tr", {},
      el("th", { scope: "col" }, "Course"),
      el("th", { scope: "col" }, "Item"),
      el("th", { scope: "col" }, "Due"),
      el("th", { scope: "col" }, "Status"))),
    tbody));
}

function renderSummary() {
  const summary = document.getElementById("summary");
  summary.replaceChildren();
  const data = state.data || {};
  const news = isSectionError(data.news) ? null : data.news;
  const activityUnread = (pattern) => {
    if (!news || !Array.isArray(news.activity)) return null;
    let sum = 0;
    for (const entry of news.activity) {
      if (pattern.test(String(entry.kind || ""))) sum += num(entry.unread, 0);
    }
    return sum;
  };
  const listCount = (value) => (Array.isArray(value) ? value.length : null);
  const items = [
    [listCount(data.late), "late"],
    [listCount(data.upcoming), "due soon"],
    [activityUnread(/announcement/i), "unread announcements"],
    [activityUnread(/submission/i), "unread submission feedback"],
    [news ? num(news.unread_inbox, null) : null, "unread inbox messages"],
  ];
  for (const [value, label] of items) {
    summary.append(el("li", { class: "summary-item" },
      el("strong", {}, value === null ? "—" : String(value)),
      ` ${label}`));
  }
}

function updateStatus() {
  const node = document.getElementById("status");
  if (!state.lastFetch) {
    node.textContent = "Loading…";
    return;
  }
  node.textContent = `Updated ${sinceFetch(state.lastFetch)}`;
}

function render() {
  renderSummary();
  for (const card of CARDS) {
    const root = document.getElementById(`card-${card.id}`);
    const body = document.getElementById(`body-${card.id}`);
    const value = state.data ? state.data[card.section] : undefined;
    if (state.data && value === undefined) {
      root.hidden = true;
      continue;
    }
    root.hidden = false;
    body.replaceChildren();
    if (state.data === null) {
      cardMsg(body, "Loading…", "empty");
      continue;
    }
    if (isSectionError(value)) {
      cardMsg(body, `Section unavailable: ${value.error}`, "error");
      continue;
    }
    card.render(body, value);
  }
  updateStatus();
}

function showError(error) {
  document.getElementById("banner-text").textContent = `Couldn't load the dashboard: ${(error && error.message) || String(error)}`;
  document.getElementById("banner").hidden = false;
}

function hideBanner() {
  document.getElementById("banner").hidden = true;
}

async function fetchJson(url) {
  const response = await fetch(url, { headers: { Accept: "application/json" } });
  if (!response.ok) {
    let detail = `${response.status} ${response.statusText}`.trim();
    try {
      const payload = await response.json();
      if (payload && typeof payload.error === "string") detail = payload.error;
    } catch {}
    throw new Error(`request failed (${detail})`);
  }
  return response.json();
}

function refreshSecs() {
  if (state.sample) return 0;
  const value = num(state.config ? state.config.refresh_secs : null, 300);
  return value > 0 ? value : 0;
}

function scheduleAuto() {
  if (state.timer) {
    clearInterval(state.timer);
    state.timer = 0;
  }
  const secs = refreshSecs();
  if (secs > 0) {
    state.timer = setInterval(() => {
      if (!document.hidden) load();
    }, secs * 1000);
  }
}

function syncControls() {
  for (const radio of document.querySelectorAll('input[name="days"]')) {
    radio.checked = Number(radio.value) === state.days;
  }
  for (const radio of document.querySelectorAll('input[name="days_back"]')) {
    radio.checked = Number(radio.value) === state.daysBack;
  }
}

async function ensureConfig() {
  if (state.sample || state.configLoaded) return;
  const config = await fetchJson("/api/config");
  state.config = config;
  state.configLoaded = true;
  const defaults = config && typeof config.defaults === "object" && config.defaults ? config.defaults : {};
  if (defaults.days !== undefined) state.days = Math.max(1, num(defaults.days, 7));
  if (defaults.days_back !== undefined) state.daysBack = Math.max(0, num(defaults.days_back, 14));
  if (defaults.late_since !== undefined) state.lateSince = Math.max(0, num(defaults.late_since, 60));
  syncControls();
  scheduleAuto();
}

async function load({ fresh = false } = {}) {
  if (state.inFlight) return;
  state.inFlight = true;
  const button = document.getElementById("refresh");
  button.disabled = true;
  try {
    await ensureConfig();
    const url = state.sample
      ? "/assets/sample-dashboard.json"
      : `/api/dashboard?days=${state.days}&days_back=${state.daysBack}` +
        // Looking back further than the late-list cutoff should also reveal older late work.
        `&late_since=${Math.max(state.lateSince, state.daysBack)}${fresh ? "&fresh=1" : ""}`;
    const data = await fetchJson(url);
    if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("invalid dashboard payload");
    state.data = data;
    state.lastFetch = Date.now();
    hideBanner();
    render();
  } catch (error) {
    showError(error);
  } finally {
    state.inFlight = false;
    button.disabled = false;
    document.getElementById("main").setAttribute("aria-busy", state.data ? "false" : "true");
    updateStatus();
  }
}

function init() {
  document.getElementById("refresh").addEventListener("click", () => load({ fresh: true }));
  document.getElementById("retry").addEventListener("click", () => load({ fresh: true }));
  document.getElementById("controls").addEventListener("submit", (event) => event.preventDefault());
  document.getElementById("controls").addEventListener("change", () => {
    const days = document.querySelector('input[name="days"]:checked');
    const daysBack = document.querySelector('input[name="days_back"]:checked');
    if (days) state.days = Number(days.value);
    if (daysBack) state.daysBack = Number(daysBack.value);
    load();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden || state.inFlight) return;
    const secs = refreshSecs();
    if (secs <= 0) return;
    if (Date.now() - state.lastFetch >= (secs - 1) * 1000) load();
  });
  setInterval(updateStatus, 30000);
  load();
}

init();
