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
  route: { view: "dashboard" },
  chat: {
    enabled: false,
    provider: null,
    model: null,
    messages: [],
    abortController: null,
    sessionKey: "canvas-chat-session",
  },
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

/** Allow absolute http(s) URLs plus our own in-app routes (#/...) and file proxy (/api/file/N). */
function safeUrl(url) {
  if (typeof url !== "string") return null;
  if (/^https?:\/\//i.test(url)) return url;
  if (/^#\/[\w/%-]*$/.test(url)) return url;
  if (/^\/api\/file\/\d+(\?inline=1)?$/.test(url)) return url;
  return null;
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

/** In-app route for an assignment detail view (never a Canvas URL). */
function assignmentHref(courseId, assignmentId) {
  return `#/assignment/${encodeURIComponent(courseId)}/${encodeURIComponent(assignmentId)}`;
}

function assignmentItem(item, badgeClass, badgeText) {
  const badge = badgeText ? el("span", { class: `badge ${badgeClass}` }, badgeText) : null;
  const link = el("a", { class: "item-title", href: assignmentHref(item.course_id, item.assignment_id) }, item.assignment || "Untitled");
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
  const list = el("ul", { class: "item-list" });
  for (const item of items) {
    const href = `#/announcement/${encodeURIComponent(item.course_id)}/${encodeURIComponent(item.id)}`;
    const meta = [fmtDay(item.posted_at) || "—", item.course || "", item.author || ""].filter(Boolean);
    list.append(el("li", { class: "item" },
      el("a", { class: "item-title", href }, item.title || "Untitled"),
      el("span", { class: "item-meta" }, meta.join(" · ")),
      item.excerpt ? el("p", { class: "ann-excerpt" }, item.excerpt) : null));
  }
  body.append(list);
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
    if (row.grade && (score === null || num(row.grade, null) !== score)) parts.push(String(row.grade));
    if (row.graded_at) parts.push(`graded ${relTime(row.graded_at)}`);
    const comments = num(row.comment_count, 0);
    if (comments > 0) parts.push(`${comments} ${comments === 1 ? "comment" : "comments"}`);
    list.append(el("li", { class: "item" },
      el("a", { class: "item-title", href: assignmentHref(row.course_id, row.assignment_id) }, row.assignment || "Untitled"),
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

function renderDashboard() {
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
        `&late_since=${Math.max(state.lateSince, state.daysBack)}${fresh ? "&fresh=1" : ""}`;
    const data = await fetchJson(url);
    if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("invalid dashboard payload");
    state.data = data;
    state.lastFetch = Date.now();
    hideBanner();
    renderDashboard();
  } catch (error) {
    showError(error);
  } finally {
    state.inFlight = false;
    button.disabled = false;
    document.getElementById("main").setAttribute("aria-busy", state.data ? "false" : "true");
    updateStatus();
  }
}

function getStatusClass(status) {
  switch (status) {
    case "late": return "detail-status-late";
    case "missing": return "detail-status-missing";
    case "submitted": return "detail-status-submitted";
    case "graded": return "detail-status-graded";
    case "excused": return "detail-status-excused";
    case "upcoming": return "detail-status-upcoming";
    case "no_due_date": return "detail-status-no_due_date";
    default: return "";
  }
}

function getStatusLabel(status) {
  const labels = {
    late: "Late",
    missing: "Missing",
    submitted: "Submitted",
    graded: "Graded",
    excused: "Excused",
    upcoming: "Upcoming",
    no_due_date: "No due date",
  };
  return labels[status] || status;
}

function sanitizeAndAppendHtml(html, container) {
  const template = document.createElement("template");
  template.innerHTML = html;
  // The server rewrites Canvas assignment/discussion/page links to in-app routes; keep those
  // in this tab instead of the new-tab default it gives external links.
  for (const link of template.content.querySelectorAll('a[href^="#/"]')) {
    link.removeAttribute("target");
    link.removeAttribute("rel");
  }
  container.appendChild(template.content);
}

const SUBMISSION_TYPE_LABELS = {
  online_upload: "File upload",
  online_text_entry: "Text entry",
  online_url: "Website URL",
  online_quiz: "Quiz",
  media_recording: "Media recording",
  discussion_topic: "Discussion post",
  external_tool: "External tool",
  on_paper: "On paper",
  none: "No submission",
  student_annotation: "Annotation",
};

const GRADING_TYPE_LABELS = {
  pass_fail: "Pass / fail",
  points: "Points",
  percent: "Percentage",
  letter_grade: "Letter grade",
  gpa_scale: "GPA scale",
  not_graded: "Not graded",
};

function humanize(value, labels) {
  return labels[value] || String(value).replace(/_/g, " ");
}

function createDetailHeader(backHref, title, courseLabel, status, dueAt, unlockAt, lockAt, pointsPossible, gradingType) {
  const header = el("header", { class: "detail-header" },
    el("a", { class: "back-link", href: backHref }, "← Back"),
    el("h1", {}, title),
    el("div", { class: "detail-meta" },
      el("span", { class: "detail-course" }, courseLabel),
      el("span", { class: `detail-status ${getStatusClass(status)}` }, getStatusLabel(status))),
    el("div", { class: "detail-meta-row" },
      dueAt ? el("span", {}, el("span", {}, "Due"), " ", fmtDate(dueAt) || "—") : null,
      unlockAt ? el("span", {}, el("span", {}, "Unlocks"), " ", fmtDate(unlockAt)) : null,
      lockAt ? el("span", {}, el("span", {}, "Locks"), " ", fmtDate(lockAt)) : null,
      pointsPossible !== null && pointsPossible !== undefined ? el("span", {}, el("span", {}, "Points"), " ", `${pointsPossible} pts`) : null,
      gradingType ? el("span", {}, el("span", {}, "Grading"), " ", humanize(gradingType, GRADING_TYPE_LABELS)) : null
    )
  );
  return header;
}

function createSubmissionCard(submission, pointsPossible) {
  const fields = [
    { label: "State", value: submission.workflow_state ? humanize(submission.workflow_state, {}) : "—" },
    { label: "Submitted", value: submission.submitted_at ? fmtDate(submission.submitted_at) : "—" },
    { label: "Graded", value: submission.graded_at ? fmtDate(submission.graded_at) : "—" },
    { label: "Score", value: submission.score !== null && submission.score !== undefined ? (pointsPossible !== null && pointsPossible !== undefined ? `${submission.score} / ${pointsPossible}` : String(submission.score)) : "—" },
    { label: "Grade", value: submission.grade || "—" },
    { label: "Attempt", value: submission.attempt !== null && submission.attempt !== undefined ? submission.attempt : "—" },
    { label: "Late", value: submission.late ? "Yes" : "No" },
    { label: "Missing", value: submission.missing ? "Yes" : "No" },
    { label: "Excused", value: submission.excused ? "Yes" : "No" },
  ].filter(f => f.value !== "—");

  const fieldEls = fields.map(f => el("div", { class: "submission-field" },
    el("label", {}, f.label),
    el("span", {}, f.value)
  ));

  const comments = submission.comments || [];
  const commentEls = comments.map(c => el("div", { class: "comment" },
    el("div", { class: "comment-header" },
      el("span", { class: "comment-author" }, c.author || "Unknown"),
      el("span", { class: "comment-time" }, c.created_at ? fmtDate(c.created_at) : "")
    ),
    el("div", { class: "comment-text" }, c.comment || "")
  ));

  const attachments = submission.attachments || [];
  const attachmentEls = attachments.map(a => el("div", { class: "attachment" },
    el("span", { class: "attachment-icon" }, "📎"),
    el("div", { class: "attachment-info" },
      el("span", { class: "attachment-name" }, a.display_name || "Unnamed file"),
      el("span", { class: "attachment-meta" }, a.size ? `${(a.size / 1024).toFixed(1)} KB` : "", a.content_type ? ` · ${a.content_type}` : "")
    ),
    el("a", { class: "attachment-link", href: a.url ? `${a.url}?inline=1` : null, target: "_blank", rel: "noopener noreferrer" }, "Open")
  ));

  return el("section", { class: "detail-section" },
    el("h2", {}, "Your submission"),
    el("div", { class: "detail-submission" },
      el("div", { class: "submission-fields" }, ...fieldEls),
      comments.length > 0 ? el("div", { class: "submission-comments" },
        el("h3", { class: "card-sub" }, "Comments"),
        ...commentEls
      ) : null,
      attachments.length > 0 ? el("div", { class: "attachments-list" },
        el("h3", { class: "card-sub" }, "Attachments"),
        ...attachmentEls
      ) : null
    )
  );
}

function createRubricTable(rubric) {
  if (!rubric || rubric.length === 0) return null;

  const rows = rubric.map(r => {
    const ratings = (r.ratings || []).map(rt => {
      const isAwarded = r.assessment && rt.points === r.assessment.points;
      return el("span", { class: `rubric-rating${isAwarded ? " awarded" : ""}` }, `${rt.description} (${rt.points} pts)`);
    });

    return el("tr", {},
      el("td", {},
        el("div", { class: "rubric-criterion" }, r.description || "Criterion"),
        r.long_description ? el("div", { class: "rubric-assessment" }, r.long_description) : null
      ),
      el("td", { class: "rubric-ratings" }, ...ratings),
      el("td", {}, r.points !== null && r.points !== undefined ? `${r.points} pts` : "—"),
      el("td", {}, r.assessment ? el("div", {}, "Awarded: ", r.assessment.points, " pts", r.assessment.comments ? el("div", { class: "rubric-assessment" }, r.assessment.comments) : null) : "Not assessed")
    );
  });

  return el("section", { class: "detail-section" },
    el("h2", {}, "Rubric"),
    el("table", { class: "tbl rubric-table" },
      el("thead", {}, el("tr", {},
        el("th", { scope: "col" }, "Criterion"),
        el("th", { scope: "col" }, "Ratings"),
        el("th", { scope: "col" }, "Points"),
        el("th", { scope: "col" }, "Assessment")
      )),
      el("tbody", {}, ...rows)
    )
  );
}

function createAttachmentsList(attachments) {
  if (!attachments || attachments.length === 0) return null;

  const items = attachments.map(a => el("div", { class: "attachment" },
    el("span", { class: "attachment-icon" }, "📎"),
    el("div", { class: "attachment-info" },
      el("span", { class: "attachment-name" }, a.display_name || "Unnamed file"),
      el("span", { class: "attachment-meta" }, a.size ? `${(a.size / 1024).toFixed(1)} KB` : "", a.content_type ? ` · ${a.content_type}` : "")
    ),
    el("a", { class: "attachment-link", href: a.url ? `${a.url}?inline=1` : null, target: "_blank", rel: "noopener noreferrer" }, "Open")
  ));

  return el("section", { class: "detail-section" },
    el("h2", {}, "Attachments"),
    el("div", { class: "attachments-list" }, ...items)
  );
}

function renderAssignmentDetail(assignment) {
  const container = document.getElementById("detail-view");
  container.replaceChildren();
  container.hidden = false;
  document.getElementById("dashboard-grid").hidden = true;
  document.getElementById("summary").hidden = true;

  const courseLabel = assignment.course || "Unknown";
  const backHref = "#/";

  container.append(
    createDetailHeader(backHref, assignment.name || "Untitled", courseLabel, assignment.status, assignment.due_at, assignment.unlock_at, assignment.lock_at, assignment.points_possible, assignment.grading_type)
  );

  const content = el("div", { class: "detail-content" });

  if (assignment.description_html) {
    content.append(el("section", { class: "detail-section" },
      el("h2", {}, "Description"),
      el("div", { class: "detail-description" }, (() => {
        const div = document.createElement("div");
        sanitizeAndAppendHtml(assignment.description_html, div);
        return div;
      })())
    ));
  }

  content.append(el("section", { class: "detail-section" },
    el("h2", {}, "Submission details"),
    el("div", { class: "detail-meta-row" },
      el("span", {}, el("span", {}, "Submit as"), " ", (assignment.submission_types || []).map((t) => humanize(t, SUBMISSION_TYPE_LABELS)).join(", ") || "—"),
      el("span", {}, el("span", {}, "File types"), " ", (assignment.allowed_extensions || []).map((x) => `.${x}`).join(", ") || "Any"),
      el("span", {}, el("span", {}, "Attempts"), " ", assignment.allowed_attempts > 0 ? assignment.allowed_attempts : "Unlimited")
    ),
    assignment.submit_url ? el("div", { style: "margin-top: 1rem;" },
      el("a", { class: "btn btn-submit", href: assignment.submit_url, target: "_blank", rel: "noopener noreferrer" }, "Submit in Canvas")
    ) : null
  ));

  if (assignment.submission) {
    content.append(createSubmissionCard(assignment.submission, assignment.points_possible));
  } else {
    content.append(el("section", { class: "detail-section" },
      el("h2", {}, "Your submission"),
      el("p", { class: "card-msg" }, "No submission yet.")
    ));
  }

  if (assignment.rubric && assignment.rubric.length > 0) {
    content.append(createRubricTable(assignment.rubric));
  }

  if (assignment.attachments && assignment.attachments.length > 0) {
    content.append(createAttachmentsList(assignment.attachments));
  }

  container.append(content);
}

function renderAnnouncementDetail(announcement) {
  const container = document.getElementById("detail-view");
  container.replaceChildren();
  container.hidden = false;
  document.getElementById("dashboard-grid").hidden = true;
  document.getElementById("summary").hidden = true;

  const courseLabel = announcement.course || "Unknown";
  const backHref = "#/";

  container.append(
    simpleDetailHeader(backHref, announcement.title || "Untitled", courseLabel,
      [announcement.author, announcement.posted_at ? `Posted ${fmtDate(announcement.posted_at)}` : null])
  );

  const content = el("div", { class: "detail-content" });

  content.append(el("section", { class: "detail-section" },
    el("h2", {}, "Message"),
    el("div", { class: "detail-description" }, (() => {
      const div = document.createElement("div");
      sanitizeAndAppendHtml(announcement.message_html, div);
      return div;
    })())
  ));

  if (announcement.attachments && announcement.attachments.length > 0) {
    content.append(createAttachmentsList(announcement.attachments));
  }

  container.append(content);
}

/** Header for views without a due date or status (announcements, pages). */
function simpleDetailHeader(backHref, title, courseLabel, metaParts) {
  return el("header", { class: "detail-header" },
    el("a", { class: "back-link", href: backHref }, "← Back"),
    el("h1", {}, title),
    el("div", { class: "detail-meta" }, el("span", { class: "detail-course" }, courseLabel)),
    el("div", { class: "detail-meta-row" }, ...metaParts.filter(Boolean).map((part) => el("span", {}, part))));
}

function renderPageDetail(page) {
  const container = document.getElementById("detail-view");
  container.replaceChildren();
  container.hidden = false;
  document.getElementById("dashboard-grid").hidden = true;
  document.getElementById("summary").hidden = true;
  container.append(simpleDetailHeader("#/", page.title || "Untitled", page.course || "Unknown",
    [page.updated_at ? `Updated ${fmtDate(page.updated_at)}` : null]));
  const body = document.createElement("div");
  sanitizeAndAppendHtml(page.body_html || "<p>This page is empty.</p>", body);
  container.append(el("div", { class: "detail-content" },
    el("section", { class: "detail-section" }, el("div", { class: "detail-description" }, body))));
}

function navigateToAssignment(courseId, assignmentId) {
  window.location.hash = `#/assignment/${courseId}/${assignmentId}`;
}

function navigateToAnnouncement(courseId, announcementId) {
  window.location.hash = `#/announcement/${courseId}/${announcementId}`;
}

function navigateToDashboard() {
  window.location.hash = "#/";
}

async function fetchAssignmentDetail(courseId, assignmentId) {
  const url = state.sample
    ? "/assets/sample-assignment.json"
    : `/api/assignment/${courseId}/${assignmentId}`;
  return fetchJson(url);
}

async function fetchAnnouncementDetail(courseId, announcementId) {
  const url = state.sample
    ? "/assets/sample-announcement.json"
    : `/api/announcement/${courseId}/${announcementId}`;
  return fetchJson(url);
}

async function loadRoute() {
  const hash = window.location.hash;
  if (!hash || hash === "#" || hash === "#/" || hash === "#/dashboard") {
    state.route.view = "dashboard";
    document.getElementById("detail-view").hidden = true;
    document.getElementById("dashboard-grid").hidden = false;
    document.getElementById("summary").hidden = false;
    if (state.data) {
      // Coming back from a detail view: show what we have and restore the scroll position.
      renderDashboard();
      window.scrollTo(0, state.dashboardScroll || 0);
      if (Date.now() - state.lastFetch > 60000) load();
    } else {
      await load();
    }
    return;
  }

  const match = hash.match(/^#\/(assignment|announcement|page)\/(\d+)\/([\w-]+)$/);
  if (!match) {
    navigateToDashboard();
    return;
  }

  if (state.route.view === "dashboard") {
    state.dashboardScroll = window.scrollY;
    state.detailDepth = 0;
  }
  state.detailDepth = (state.detailDepth || 0) + 1;
  window.scrollTo(0, 0);
  const view = match[1];
  state.route.view = view;

  if (view === "assignment" && match[2] && match[3]) {
    const courseId = parseInt(match[2], 10);
    const assignmentId = parseInt(match[3], 10);
    state.route.courseId = courseId;
    state.route.assignmentId = assignmentId;
    try {
      const assignment = await fetchAssignmentDetail(courseId, assignmentId);
      if (isSectionError(assignment)) {
        showError(new Error(assignment.error));
        return;
      }
      renderAssignmentDetail(assignment);
      updateStatus();
    } catch (error) {
      showError(error);
    }
  } else if (view === "announcement" && match[2] && match[3]) {
    const courseId = parseInt(match[2], 10);
    const announcementId = parseInt(match[3], 10);
    state.route.courseId = courseId;
    state.route.announcementId = announcementId;
    try {
      const announcement = await fetchAnnouncementDetail(courseId, announcementId);
      if (isSectionError(announcement)) {
        showError(new Error(announcement.error));
        return;
      }
      renderAnnouncementDetail(announcement);
      updateStatus();
    } catch (error) {
      showError(error);
    }
  } else if (view === "page") {
    const courseId = parseInt(match[2], 10);
    state.route.courseId = courseId;
    try {
      const page = state.sample
        ? { course: "SYN101", title: "Sample page", body_html: "<p>Sample page content.</p>" }
        : await fetchJson(`/api/page/${courseId}/${encodeURIComponent(match[3])}`);
      if (isSectionError(page)) {
        showError(new Error(page.error));
        return;
      }
      renderPageDetail(page);
      updateStatus();
    } catch (error) {
      showError(error);
    }
  } else {
    navigateToDashboard();
  }
}

// Chat functionality
async function fetchChatConfig() {
  if (state.sample) {
    updateChatStatus();
    return;
  }
  try {
    const config = await fetchJson("/api/chat/config");
    state.chat.enabled = config.enabled || false;
    state.chat.provider = config.provider || null;
    state.chat.model = config.model || null;
    updateChatStatus();
  } catch (error) {
    state.chat.enabled = false;
    updateChatStatus();
  }
}

function updateChatStatus() {
  const statusEl = document.getElementById("chat-status");
  const input = document.getElementById("chat-input");
  const sendBtn = document.getElementById("chat-send");
  const usable = state.sample || state.chat.enabled;
  input.disabled = !usable;
  sendBtn.disabled = !usable;
  document.getElementById("chat-suggestions").hidden = !usable || state.chat.messages.length > 0;
  if (state.sample) {
    statusEl.textContent = "Sample mode · canned replies";
    return;
  }
  if (!state.chat.enabled) {
    statusEl.textContent = "Chat is off. Add ANTHROPIC_API_KEY or OPENROUTER_API_KEY to .env and restart.";
    return;
  }
  const parts = [];
  if (state.chat.provider) parts.push(state.chat.provider);
  if (state.chat.model) parts.push(state.chat.model);
  statusEl.textContent = parts.join(" · ") || "Ready";
}

function toggleChatPanel() {
  const panel = document.getElementById("chat-panel");
  if (panel.hidden || panel.getAttribute("aria-hidden") !== "false") openChatPanel();
  else closeChatPanel();
}

function openChatPanel() {
  const panel = document.getElementById("chat-panel");
  panel.hidden = false;
  // Next frame, so the slide-in transition runs from the off-screen position.
  requestAnimationFrame(() => panel.setAttribute("aria-hidden", "false"));
  document.getElementById("chat-toggle").setAttribute("aria-expanded", "true");
  document.getElementById("chat-input").focus();
}

function closeChatPanel() {
  const panel = document.getElementById("chat-panel");
  panel.setAttribute("aria-hidden", "true");
  document.getElementById("chat-toggle").setAttribute("aria-expanded", "false");
  // Hide after the slide-out so it leaves the tab order and accessibility tree.
  setTimeout(() => {
    if (panel.getAttribute("aria-hidden") === "true") panel.hidden = true;
  }, 300);
}

function loadChatSession() {
  try {
    const stored = sessionStorage.getItem(state.chat.sessionKey);
    if (stored) {
      state.chat.messages = JSON.parse(stored);
      renderChatTranscript();
    }
  } catch {}
}

function saveChatSession() {
  try {
    sessionStorage.setItem(state.chat.sessionKey, JSON.stringify(state.chat.messages));
  } catch {}
}

function renderChatTranscript() {
  const transcript = document.getElementById("chat-transcript");
  transcript.replaceChildren();
  for (const msg of state.chat.messages) {
    appendChatMessage(msg.role, msg.content);
  }
  transcript.scrollTop = transcript.scrollHeight;
}

function appendChatMessage(role, content) {
  const transcript = document.getElementById("chat-transcript");
  const messageEl = el("div", { class: `chat-message ${role}` },
    el("div", { class: "chat-bubble" }, renderMarkdown(content))
  );
  transcript.appendChild(messageEl);
  transcript.scrollTop = transcript.scrollHeight;
}

function renderMarkdown(text) {
  const container = document.createElement("div");
  const lines = text.split("\n");
  let inCodeBlock = false;
  let codeBlockLang = "";
  let codeBuffer = [];
  let inList = false;
  let listType = null;

  const flushCodeBlock = () => {
    if (codeBuffer.length > 0) {
      const pre = el("pre", {}, el("code", { class: codeBlockLang ? `language-${codeBlockLang}` : "" }, codeBuffer.join("\n")));
      container.appendChild(pre);
      codeBuffer = [];
      inCodeBlock = false;
      codeBlockLang = "";
    }
  };

  const flushList = () => {
    inList = false;
    listType = null;
  };

  for (let i = 0; i < lines.length; i++) {
    let line = lines[i];

    if (line.startsWith("```")) {
      if (inCodeBlock) {
        flushCodeBlock();
      } else {
        inCodeBlock = true;
        codeBlockLang = line.slice(3).trim();
      }
      continue;
    }

    if (inCodeBlock) {
      codeBuffer.push(line);
      continue;
    }

    if (line.startsWith("---")) {
      container.appendChild(el("hr", {}));
      continue;
    }

    const headingMatch = line.match(/^(#{1,6})\s+(.*)/);
    if (headingMatch) {
      flushList();
      const level = Math.min(headingMatch[1].length, 6);
      container.appendChild(el(`h${level}`, {}, headingMatch[2]));
      continue;
    }

    const bulletMatch = line.match(/^([-*]|\d+\.)\s+(.*)/);
    if (bulletMatch) {
      if (!inList) {
        inList = true;
        listType = /^\d+\./.test(bulletMatch[1]) ? "ol" : "ul";
      }
      const listEl = container.lastElementChild && container.lastElementChild.tagName.toLowerCase() === listType
        ? container.lastElementChild
        : container.appendChild(el(listType, {}));
      listEl.appendChild(el("li", {}, renderInline(bulletMatch[2])));
      continue;
    } else if (inList && !line.trim()) {
      flushList();
      continue;
    } else if (inList) {
      flushList();
    }

    if (!line.trim()) {
      continue;
    }

    const p = el("p", {}, renderInline(line));
    container.appendChild(p);
  }

  flushCodeBlock();
  flushList();
  return container;
}

function renderInline(text) {
  const container = document.createDocumentFragment();
  const parts = text.split(/(\*\*.*?\*\*|\*.*?\*|`.*?`|\[.*?\]\(https?:\/\/[^)]+\))/);
  for (const part of parts) {
    if (!part) continue;
    if (part.startsWith("**") && part.endsWith("**")) {
      container.appendChild(el("strong", {}, part.slice(2, -2)));
    } else if (part.startsWith("*") && part.endsWith("*")) {
      container.appendChild(el("em", {}, part.slice(1, -1)));
    } else if (part.startsWith("`") && part.endsWith("`")) {
      container.appendChild(el("code", {}, part.slice(1, -1)));
    } else if (part.startsWith("[") && part.endsWith(")")) {
      const match = part.match(/^\[(.*?)\]\((https?:\/\/[^)]+)\)$/);
      if (match) {
        container.appendChild(el("a", { href: match[2], target: "_blank", rel: "noopener noreferrer" }, match[1]));
      } else {
        container.appendChild(document.createTextNode(part));
      }
    } else {
      container.appendChild(document.createTextNode(part));
    }
  }
  return container;
}

/**
 * Read an SSE response from /api/chat, calling onText for each `delta`. Resolves on `done`
 * or end of stream; rejects with the server's message on an `error` event.
 */
async function readChatStream(response, onText) {
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  let eventName = "message";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return;
    buffer += decoder.decode(value, { stream: true });
    const lines = buffer.split("\n");
    buffer = lines.pop() || "";
    for (const rawLine of lines) {
      const line = rawLine.replace(/\r$/, "");
      if (line === "") { eventName = "message"; continue; }
      if (line.startsWith(":")) continue; // keep-alive
      if (line.startsWith("event:")) { eventName = line.slice(6).trim(); continue; }
      if (!line.startsWith("data:")) continue;
      let payload;
      try { payload = JSON.parse(line.slice(5).trim()); } catch { continue; }
      if (eventName === "delta" && typeof payload.text === "string") onText(payload.text);
      else if (eventName === "error") throw new Error(payload.message || "The chat failed.");
      else if (eventName === "done") return;
    }
  }
}

/** Sample mode (?sample): stream a canned reply word by word, no server or key needed. */
async function streamSampleReply(onText, signal) {
  const reply = "This is a **sample reply**. In real use I'd answer from your dashboard:\n\n" +
    "- *Problem set 6* (SYN101) is late — submit it first.\n" +
    "- *Twined basket plan* is due in 4 days.\n\n" +
    "Add an API key to `.env` to chat for real.";
  for (const word of reply.split(/(\s+)/)) {
    if (signal.aborted) throw new DOMException("Aborted", "AbortError");
    onText(word);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
}

async function sendChatMessage(message) {
  if (!state.sample && !state.chat.enabled) {
    updateChatStatus();
    return;
  }
  if (state.chat.abortController) state.chat.abortController.abort();
  const controller = new AbortController();
  state.chat.abortController = controller;

  state.chat.messages.push({ role: "user", content: message });
  saveChatSession();
  appendChatMessage("user", message);
  document.getElementById("chat-suggestions").hidden = true;

  const input = document.getElementById("chat-input");
  const sendBtn = document.getElementById("chat-send");
  const stopBtn = document.getElementById("chat-stop");
  input.disabled = true;
  sendBtn.disabled = true;
  stopBtn.hidden = false;

  const transcript = document.getElementById("chat-transcript");
  const bubble = el("div", { class: "chat-bubble" }, "…");
  const assistantMsgEl = el("div", { class: "chat-message assistant" }, bubble);
  transcript.appendChild(assistantMsgEl);
  transcript.scrollTop = transcript.scrollHeight;
  let fullText = "";
  const onText = (text) => {
    fullText += text;
    bubble.replaceChildren(renderMarkdown(fullText));
    transcript.scrollTop = transcript.scrollHeight;
  };
  // A failed or empty turn is removed from the history, so the next message is not sent
  // after a dangling question (the API requires alternating user/assistant turns).
  const dropUserTurn = () => {
    state.chat.messages.pop();
    saveChatSession();
  };
  const showProblem = (text) => {
    assistantMsgEl.classList.add("chat-message--error");
    bubble.replaceChildren(text);
  };

  try {
    if (state.sample) {
      await streamSampleReply(onText, controller.signal);
    } else {
      const response = await fetch("/api/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json", "Accept": "text/event-stream" },
        body: JSON.stringify({
          messages: state.chat.messages.slice(-40),
          context: buildChatContext(),
          days: state.days,
          days_back: state.daysBack,
        }),
        signal: controller.signal,
      });
      if (!response.ok) {
        let detail = `HTTP ${response.status}`;
        try { detail = (await response.json()).error || detail; } catch {}
        throw new Error(detail);
      }
      await readChatStream(response, onText);
    }
    if (fullText.trim()) {
      state.chat.messages.push({ role: "assistant", content: fullText });
      saveChatSession();
    } else {
      dropUserTurn();
      showProblem("No answer came back. Try again.");
    }
  } catch (error) {
    if (error.name === "AbortError" && fullText.trim()) {
      state.chat.messages.push({ role: "assistant", content: fullText });
      saveChatSession();
    } else {
      dropUserTurn();
      showProblem(error.name === "AbortError" ? "Stopped." : `Couldn't get an answer: ${error.message}`);
    }
  } finally {
    if (state.chat.abortController === controller) state.chat.abortController = null;
    input.disabled = false;
    sendBtn.disabled = false;
    stopBtn.hidden = true;
    input.focus();
  }
}

function buildChatContext() {
  const view = state.route.view;
  if (view === "dashboard") {
    return { view: "dashboard" };
  } else if (view === "assignment") {
    return { view: "assignment", course_id: state.route.courseId, id: state.route.assignmentId };
  } else if (view === "announcement") {
    return { view: "announcement", course_id: state.route.courseId, id: state.route.announcementId };
  }
  return { view: "dashboard" };
}

function showChatSuggestions() {
  const suggestions = document.getElementById("chat-suggestions");
  suggestions.replaceChildren();
  if (state.chat.messages.length > 0) {
    suggestions.hidden = true;
    return;
  }

  const basePrompts = [
    "What's most urgent?",
    "What's due this week?",
    "Summarize my grades",
  ];
  const detailPrompts = state.route.view === "assignment" ? [
    "Summarize this assignment",
    "Explain the rubric",
  ] : state.route.view === "announcement" ? [
    "Summarize this announcement",
  ] : [];

  const prompts = [...basePrompts, ...detailPrompts];
  for (const prompt of prompts) {
    suggestions.appendChild(el("button", { class: "chat-suggestion", type: "button" }, prompt));
  }
  suggestions.hidden = false;

  suggestions.querySelectorAll(".chat-suggestion").forEach(btn => {
    btn.addEventListener("click", () => {
      document.getElementById("chat-input").value = btn.textContent;
      document.getElementById("chat-form").dispatchEvent(new Event("submit"));
    });
  });
}

function newChat() {
  state.chat.messages = [];
  saveChatSession();
  renderChatTranscript();
  showChatSuggestions();
}

function stopChat() {
  if (state.chat.abortController) {
    state.chat.abortController.abort();
  }
}

function initChat() {
  document.getElementById("chat-toggle").addEventListener("click", toggleChatPanel);
  document.getElementById("chat-close").addEventListener("click", closeChatPanel);
  document.addEventListener("keydown", (event) => {
    const panel = document.getElementById("chat-panel");
    if (event.key === "Escape" && !panel.hidden) {
      closeChatPanel();
      document.getElementById("chat-toggle").focus();
    }
  });
  document.getElementById("chat-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const input = document.getElementById("chat-input");
    const text = input.value.trim();
    if (!text) return;
    input.value = "";
    input.style.height = "auto";
    sendChatMessage(text);
  });
  document.getElementById("chat-new").addEventListener("click", newChat);
  document.getElementById("chat-stop").addEventListener("click", stopChat);
  document.getElementById("chat-input").addEventListener("input", function() {
    this.style.height = "auto";
    this.style.height = Math.min(this.scrollHeight, 200) + "px";
  });
  document.getElementById("chat-input").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      document.getElementById("chat-form").dispatchEvent(new Event("submit"));
    }
  });
  loadChatSession();
  showChatSuggestions();
  fetchChatConfig();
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
    if (state.route.view === "dashboard") load();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden || state.inFlight) return;
    const secs = refreshSecs();
    if (secs <= 0) return;
    if (Date.now() - state.lastFetch >= (secs - 1) * 1000) load();
  });
  window.addEventListener("hashchange", loadRoute);
  document.getElementById("detail-view").addEventListener("click", (event) => {
    const back = event.target.closest(".back-link");
    // Only step back when this tab reached the detail view from inside the app.
    if (back && state.detailDepth > 0 && state.data) {
      event.preventDefault();
      history.back();
    }
  });
  setInterval(updateStatus, 30000);
  initChat();
  loadRoute();
}

init();