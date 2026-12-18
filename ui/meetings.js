"use strict";

// The Meetings view. It talks to Rust with `send("meeting", { request })` and listens for
// the meeting events by wrapping `window.hanasuReceive` from app.js.

const meetingState = {
  data: null,
  open: null,
  playing: null,
  playTimer: 0,
  searchTimer: 0,
  tab: "summary",
  summary: "",
  canEdit: false,
  lines: [],
  // The folder shown in the list: null for all meetings, its ID, or "trash".
  folder: null,
  wasSummarizing: false,
  notesTimer: 0,
  notesRevision: 0,
};

const meetingTemplates = [
  ["default", "Default"],
  ["sales_call", "Sales call"],
  ["one_on_one", "One-on-one"],
  ["interview", "Interview"],
  ["stand_up", "Stand-up"],
  ["lecture", "Lecture or class"],
  ["custom", "Custom"],
];

for (const id of ["meeting-template", "meeting-pick-template"]) {
  $(id).replaceChildren(...meetingTemplates.map(([value, name]) => {
    const option = el("option", "", name);
    option.value = value;
    return option;
  }));
}

// Every template but Default is Hanasu Pro. Rust refuses them too.
function templateLocked(value) {
  return value !== "default" && !meetingState.data?.pro;
}

// The default template, or Default when Pro is no longer active.
function defaultTemplate() {
  const template = meetingState.data?.config.template || "default";
  return templateLocked(template) ? "default" : template;
}

function renderTemplates(data) {
  const pro = Boolean(data.pro);
  for (const id of ["meeting-template", "meeting-pick-template"]) {
    [...$(id).options].forEach((option, index) => {
      const name = meetingTemplates[index][1];
      option.text = pro || option.value === "default" ? name : `${name} (Pro)`;
    });
  }
  // Custom is offered on a meeting once there is something saved for it.
  $("meeting-pick-template").querySelector("[value=custom]").hidden = pro && !data.config.custom_template;
  if (document.activeElement !== $("meeting-template")) $("meeting-template").value = defaultTemplate();
  if (pro) $("meeting-template-pro").hidden = $("meeting-pick-pro").hidden = true;
  $("meeting-custom-row").hidden = !pro || $("meeting-template").value !== "custom";
  if (document.activeElement !== $("meeting-custom")) $("meeting-custom").value = data.config.custom_template;
}

function renderSaveFolder(data) {
  const folder = data.config.save_folder;
  $("meeting-save-note").textContent = folder && data.pro
    ? `Saving each meeting to ${folder} when its summary is written.`
    : "Saves each meeting as a Markdown file when its summary is written. Good for Obsidian, Notion import, or a synced folder.";
  $("meeting-save-choose").disabled = !data.pro;
  $("meeting-save-stop").hidden = !folder;
  $("meeting-save-pro").hidden = Boolean(data.pro);
}

function saveTemplate() {
  meetingSend("save_template", { template: $("meeting-template").value, custom: $("meeting-custom").value });
}

function meetingSend(action, fields = {}) {
  send("meeting", { request: { action, ...fields } });
}

function meetingClock(ms) {
  const seconds = Math.floor(ms / 1000);
  const h = Math.floor(seconds / 3600);
  const m = Math.floor(seconds / 60) % 60;
  const s = String(seconds % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

function meetingDate(createdAt) {
  const date = new Date(createdAt);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

function meetingTitle(row) {
  return row.title || `Meeting on ${meetingDate(row.created_at)}`;
}

const meetingStatusText = {
  recording: "Recording",
  transcribing: "Transcribing",
  ready: "",
  incomplete: "Not fully transcribed",
};

const meetingTabs = ["summary", "notes", "transcript", "ask"];

function showMeetingTab(tab) {
  meetingState.tab = tab;
  for (const name of meetingTabs) {
    const selected = name === tab;
    const button = $(`meeting-tab-${name}`);
    button.setAttribute("aria-selected", String(selected));
    button.tabIndex = selected ? 0 : -1;
    $(`meeting-${name}-panel`).hidden = !selected;
  }
}

function saveMeetingNotes() {
  clearTimeout(meetingState.notesTimer);
  if (!meetingState.notesTimer) return;
  meetingState.notesTimer = 0;
  if (!meetingState.open) return;
  const id = meetingState.open;
  const revision = ++meetingState.notesRevision;
  const parts = noteParts($("meeting-notes").value);
  parts.forEach((text, part) => meetingSend("save_notes", { id, revision, part, parts: parts.length, text }));
}

function renderMeetings(data) {
  meetingState.data = data;
  const { config, recording } = data;
  $("meeting-system").checked = config.record_system_audio && data.system_audio.supported;
  $("meeting-system").disabled = !data.system_audio.supported || Boolean(recording);
  $("meeting-system-note").textContent = data.system_audio.note;
  $("meeting-meter-others").hidden = !data.system_audio.supported || !config.record_system_audio;
  $("meeting-speakers").checked = config.separate_speakers;
  $("meeting-ai").checked = config.ai_access;
  $("meeting-auto").checked = config.auto_summary;
  $("meeting-calls").checked = config.watch_calls;
  $("meeting-calls-row").hidden = !data.can_watch_calls;
  $("meeting-names").checked = config.call_names;
  $("meeting-names-row").hidden = !data.can_watch_calls;
  $("meeting-call").hidden = !data.call || Boolean(recording);
  $("meeting-call").textContent = data.call ? `A ${data.call} call is going on.` : "";
  $("meeting-mcp").hidden = !config.ai_access;
  $("meeting-mcp-config").value = data.mcp.config;
  renderTemplates(data);
  renderSaveFolder(data);

  const model = data.speaker_model;
  const downloading = model.received !== null && model.received !== undefined;
  $("meeting-model-actions").hidden = !downloading;
  if (downloading) $("meeting-model-status").textContent = `Downloading the speaker model… ${Math.floor(model.received * 100 / model.size)}%`;
  $("meeting-speakers-note").textContent = model.installed || !config.separate_speakers
    ? "Labels up to four people as Speaker 1, 2, and so on, on a call or around one microphone. Runs on this computer."
    : `Labels up to four people as Speaker 1, 2, and so on, on a call or around one microphone. Runs on this computer after a ${Math.round(model.size / 1e6)} MB download (${model.license}).`;

  document.querySelectorAll("[data-m=start], [data-m=continue], #record-more").forEach((button) => { button.disabled = Boolean(recording); });
  if (document.activeElement !== $("meeting-shortcut")) $("meeting-shortcut").value = shownShortcut(config.shortcut);
  $("meeting-shortcut").disabled = Boolean(data.shortcut_limit);
  $("meeting-shortcut-note").textContent = data.shortcut_limit
    ? "Global shortcuts aren’t available in this desktop session."
    : "Starts and stops a recording from any app. Press Delete to remove it.";
  $("meeting-live-text").textContent = recording?.paused ? "Paused" : "Recording";
  $("meeting-live").dataset.paused = String(Boolean(recording?.paused));
  $("meeting-indicator").dataset.paused = String(Boolean(recording?.paused));
  $("meeting-indicator-text").textContent = recording?.paused ? "Meeting paused" : "Recording meeting";
  $("meeting-pause").textContent = recording?.paused ? "Resume" : "Pause";
  $("meeting-pause").dataset.m = recording?.paused ? "resume" : "pause";
  $("meeting-indicator").hidden = !recording;
  $("meetings-link").dataset.recording = String(Boolean(recording));
  if (recording) updateMeetingClock(recording.elapsed_ms);

  if (!data.trash.length && meetingState.folder === "trash") meetingState.folder = null;
  if (typeof meetingState.folder === "number" && !data.folders.some((item) => item.id === meetingState.folder)) meetingState.folder = null;
  renderFolders(data);
  renderMeetingList(data);
  renderAskScope(data);
  renderAsk();
  if (meetingState.open !== null && !data.meetings.some((row) => row.id === meetingState.open)) closeMeeting();
}

function updateMeetingClock(ms) {
  $("meeting-clock").textContent = meetingClock(ms);
  $("meeting-indicator-clock").textContent = meetingClock(ms);
}

// Folder names with their colors and icons, above the list.
function renderFolders(data) {
  const chip = (folder, label, iconName, color) => {
    const button = el("button", "folder-chip");
    button.type = "button";
    button.dataset.m = folder === undefined ? "new_folder" : "folder";
    if (folder !== undefined) {
      button.dataset.folder = folder ?? "";
      button.setAttribute("aria-pressed", String(folder === meetingState.folder));
    }
    if (color) button.dataset.color = color;
    button.append(icon(iconName), label);
    return button;
  };
  $("meeting-folders").replaceChildren(
    chip(null, "All", "people"),
    ...data.folders.map((folder) => chip(folder.id, folder.name, folder.icon, folder.color)),
    chip(undefined, data.folders.length ? "New" : "New folder", "plus"),
  );
  const trash = meetingState.folder === "trash";
  $("folder-edit").hidden = typeof meetingState.folder !== "number";
  $("trash-open").hidden = !data.trash.length;
  $("trash-open").setAttribute("aria-pressed", String(trash));
  $("trash-note").hidden = !trash;

  const select = $("meeting-folder");
  if (document.activeElement === select) return;
  const option = (value, label) => Object.assign(el("option", "", label), { value });
  const row = data.meetings.find((item) => item.id === meetingState.open);
  select.replaceChildren(option("", "No folder"), ...data.folders.map((folder) => option(String(folder.id), folder.name)), option("new", "New folder…"));
  select.value = String(row?.folder ?? "");
}

function trashRow(row) {
  const item = el("div", "meeting-row");
  const tile = el("span", "meeting-tile");
  tile.append(icon("trash"));
  const text = el("span", "meeting-row-text");
  const left = Math.max(1, 30 - Math.floor((Date.now() - row.deleted_at) / 864e5));
  text.append(el("strong", "", meetingTitle(row)), el("span", "", `${meetingDate(row.created_at)} · ${left} ${left === 1 ? "day" : "days"} left`));
  const restore = el("button", "button outline", "Restore");
  const remove = el("button", "icon-button");
  for (const [button, action] of [[restore, "restore"], [remove, "delete_forever"]]) {
    button.type = "button";
    Object.assign(button.dataset, { m: action, id: row.id });
  }
  restore.setAttribute("aria-label", `Restore ${meetingTitle(row)}`);
  remove.title = "Delete for good";
  remove.setAttribute("aria-label", `Delete ${meetingTitle(row)} for good`);
  remove.append(icon("trash"));
  item.append(tile, text, restore, remove);
  return item;
}

function renderMeetingList({ meetings, trash, folders }) {
  const list = $("meeting-list");
  const { folder } = meetingState;
  if (folder === "trash") {
    list.replaceChildren(...trash.map(trashRow));
    return;
  }
  const rows = folder === null ? meetings : meetings.filter((row) => row.folder === folder);
  if (!rows.length && folder !== null) {
    list.replaceChildren(empty("folder", "Nothing in this folder", "Meetings you record from here go into this folder. You can also open a meeting and choose a folder for it."));
    return;
  }
  if (!rows.length) {
    list.replaceChildren(empty("people", "No meetings yet", "Start recording when a call or a conversation begins. The transcript appears here."));
    return;
  }
  let day = "";
  const items = [];
  for (const row of rows) {
    const label = meetingDay(row.created_at);
    if (label !== day) items.push(el("h3", "meeting-day", label));
    day = label;
    const item = el("button", "meeting-row");
    item.type = "button";
    item.dataset.m = "open";
    item.dataset.id = row.id;
    const tile = el("span", "meeting-tile");
    const own = folders.find((item) => item.id === row.folder);
    if (own) tile.dataset.color = own.color;
    tile.append(row.status === "recording" ? el("span", "meeting-dot") : icon(own?.icon || (row.people.length > 1 ? "people" : "note")));
    const text = el("span", "meeting-row-text");
    text.append(el("strong", "", meetingTitle(row)), el("span", "", meetingStatusText[row.status] || peopleText(row.people)));
    const when = el("span", "meeting-when");
    when.append(el("span", "", new Date(row.created_at).toLocaleTimeString(undefined, { timeStyle: "short" })), el("span", "", meetingLength(row.duration_ms)));
    item.append(tile, text, when);
    items.push(item);
  }
  list.replaceChildren(...items);
}

function peopleText(people) {
  if (!people.length) return "No speech";
  if (people.length === 1) return people[0] === "You" ? "Only you" : people[0];
  if (people.length <= 3) return people.join(", ");
  return `${people.slice(0, 3).join(", ")} and ${people.length - 3} more`;
}

function meetingLength(ms) {
  if (!ms) return "";
  return ms < 60000 ? `${Math.round(ms / 1000)} sec` : `${Math.round(ms / 60000)} min`;
}

function meetingDay(createdAt) {
  const date = new Date(createdAt);
  if (Number.isNaN(date.getTime())) return "Earlier";
  const day = (value) => new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  const ago = Math.round((day(new Date()) - day(date)) / 864e5);
  if (ago === 0) return "Today";
  if (ago === 1) return "Yesterday";
  if (ago > 1 && ago < 7) return date.toLocaleDateString(undefined, { weekday: "long" });
  return date.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric", year: "numeric" });
}

function renderMeeting(data) {
  if (data.missing) {
    if (meetingState.open === data.id) closeMeeting();
    return;
  }
  const meeting = data.meeting;
  const switching = meetingState.open !== meeting.id || $("meeting-detail").hidden;
  if (switching) {
    saveMeetingNotes();
    stopEditing();
    clearFind();
  }
  meetingState.open = meeting.id;
  meetingState.names = data.speaker_names;
  meetingState.lines = meeting.lines;
  if (!summaryEdit.on) meetingState.summary = meeting.summary || "";
  if (switching && meetingState.data) renderFolders(meetingState.data);
  $("meetings-home").hidden = true;
  $("meeting-detail").hidden = false;
  if (switching || document.activeElement !== $("meeting-title")) $("meeting-title").value = meeting.title;
  $("meeting-title").placeholder = meetingTitle({ ...meeting, title: "" });
  const facts = [meetingDate(meeting.created_at), meetingClock(meeting.duration_ms)];
  if (data.recording) facts.pop();
  else if (data.transcribing) facts.push(data.again ? "Transcribing again" : meeting.uploaded && !meeting.duration_ms ? "Reading the file" : "Transcribing");
  else if (data.separating) facts.push("Telling speakers apart");
  else if (meeting.status === "incomplete") facts.push("Not fully transcribed");
  if (meeting.uploaded) facts.push("From a file");
  else if (!meeting.system_audio) facts.push("Microphone only");
  $("meeting-meta").textContent = facts.join(" · ");
  $("meeting-problem").textContent = meeting.problem || "";
  $("meeting-problem").hidden = !meeting.problem;
  $("meeting-note").textContent = meeting.note || "";
  $("meeting-note").hidden = !meeting.note;
  $("meeting-transcribe").hidden = data.recording || data.transcribing || meeting.status !== "incomplete";
  const model = meetingState.data?.speaker_model;
  $("meeting-separate").hidden = !model?.installed || data.recording || data.transcribing || data.separating || !meeting.lines.length;
  $("meeting-live").hidden = !data.recording;
  $("meeting-tools").hidden = data.recording;
  $("meeting-again").hidden = data.transcribing || data.separating || !data.has_audio.some(Boolean);
  document.querySelector("#meeting-tools [data-m=continue]").hidden = data.transcribing || data.separating;

  const summarizing = meetingState.data?.summarizing === meeting.id;
  const summary = $("meeting-summary");
  summary.dataset.busy = String(summarizing);
  if (summarizing) stopEditing();
  if (summaryEdit.on) { /* The text being typed stays. */ }
  else if (summarizing) summary.replaceChildren(el("p", "helper", "Writing the summary…"));
  else if (meeting.summary) summary.replaceChildren(meetingProse(meeting.summary));
  else summary.replaceChildren(el("p", "helper", summaryHint(meeting, data)));
  meetingState.canEdit = !data.recording && !data.transcribing && !summarizing;
  showSummaryTools();
  $("meeting-rewrite").hidden = summaryEdit.on || data.recording || data.transcribing || summarizing || !meeting.lines.length || !meetingState.data?.can_assist;
  $("meeting-summarize").textContent = meeting.summary ? "Write again" : "Write summary";
  $("meeting-summarize").className = meeting.summary ? "button outline" : "button primary";
  $("meeting-summarize").disabled = Boolean(meetingState.data?.thinking);

  if (switching || (document.activeElement !== $("meeting-notes") && !meetingState.notesTimer)) $("meeting-notes").value = meeting.notes;
  const echoes = meeting.echoes.length;
  $("meeting-echo").hidden = !echoes;
  $("meeting-echo-text").textContent = `${echoes} ${echoes === 1 ? "line is" : "lines are"} hidden because your microphone picked up the speakers.`;

  const speakers = Object.keys(data.speaker_names);
  $("meeting-speaker-panel").hidden = !speakers.length;
  if (switching || !$("meeting-speaker-list").contains(document.activeElement)) {
    $("meeting-speaker-list").replaceChildren(...speakers.map((key) => {
      const row = el("div", "field-row");
      const input = el("input");
      input.value = data.speaker_names[key];
      input.maxLength = 60;
      input.dataset.speaker = key;
      input.setAttribute("aria-label", `Name for ${data.speaker_names[key]}`);
      row.append(input);
      return row;
    }));
  }
  if (switching) {
    $("meeting-question").value = "";
    renderMeetingAsk();
    $("meeting-request").value = "";
    $("meeting-pick-template").value = defaultTemplate();
    $("meeting-pick-pro").hidden = true;
    showMeetingTab(data.recording ? "notes" : meeting.summary || summarizing ? "summary" : "transcript");
    $("meeting-tab-summary").scrollIntoView?.({ block: "nearest" });
  } else if (summarizing && !meetingState.wasSummarizing && !$("meeting-notes-panel").contains(document.activeElement)) {
    showMeetingTab("summary");
  }
  if (meetingState.scrollTo !== null && meetingState.scrollTo !== undefined) showMeetingTab("transcript");
  meetingState.wasSummarizing = summarizing;
  renderTranscript(meeting.lines, data.recording || data.transcribing);
}

function summaryHint(meeting, data) {
  if (data.recording) return meetingState.data?.config.auto_summary && meetingState.data?.can_assist
    ? "The summary appears here after you stop recording." : "You can write a summary after you stop recording.";
  if (data.transcribing) return "Hanasu is finishing the transcript.";
  if (!meeting.lines.length) return "There's no transcript to summarize.";
  return meetingState.data?.can_assist ? "No summary yet." : meetingState.data?.assist_hint ?? "";
}

function transcriptLine(line) {
  const row = el("div", "meeting-line");
  row.dataset.speaker = line.speaker;
  row.dataset.start = line.start_ms;
  const play = el("button", "meeting-time", meetingClock(line.start_ms));
  play.type = "button";
  play.dataset.m = "play";
  play.dataset.start = line.start_ms;
  play.setAttribute("aria-label", `Play from ${meetingClock(line.start_ms)}`);
  play.title = "Play from here";
  const text = el("div", "row-text");
  const speaker = el("strong", "meeting-speaker", meetingState.names?.[line.speaker] || line.speaker);
  speaker.dataset.speaker = line.speaker;
  text.append(speaker, el("p", "", line.text));
  row.append(play, text);
  return row;
}

function renderTranscript(lines, live) {
  const list = $("meeting-transcript");
  $("meeting-line-count").textContent = lines.length ? `${lines.length} ${lines.length === 1 ? "line" : "lines"}` : "";
  if (!lines.length) {
    list.replaceChildren(empty("text", live ? "Listening" : "No transcript", live
      ? "Lines appear here a few seconds after someone finishes speaking."
      : "Nothing was transcribed in this meeting."));
    return;
  }
  list.replaceChildren(...lines.map(transcriptLine));
  markTurns();
  if ($("transcript-find").value) markFound();
  markPlaying();
}

// Only the first line of each turn shows who is talking.
function markTurns() {
  let last = null;
  document.querySelectorAll(".meeting-line").forEach((row) => {
    row.toggleAttribute("data-same", row.dataset.speaker === last);
    last = row.dataset.speaker;
  });
}

function closeMeeting() {
  saveMeetingNotes();
  stopEditing();
  meetingState.open = null;
  $("meeting-detail").hidden = true;
  $("meetings-home").hidden = false;
}

function markPlaying() {
  const playing = meetingState.playing;
  document.querySelectorAll(".meeting-line").forEach((row) => {
    const active = playing && playing.id === meetingState.open && Number(row.dataset.start) === playing.start_ms;
    row.toggleAttribute("data-playing", Boolean(active));
    const button = row.querySelector(".meeting-time");
    button.dataset.m = active ? "stop_playback" : "play";
    button.title = active ? "Stop playing" : "Play from here";
  });
}

function renderSearch(data) {
  if (data.query !== $("meeting-search").value.trim()) return;
  const results = $("meeting-results");
  $("meeting-results-count").hidden = false;
  $("meeting-results-count").textContent = data.hits.length
    ? `${data.hits.length} ${data.hits.length === 1 ? "match" : "matches"}`
    : "No meeting mentions that.";
  results.hidden = !data.hits.length;
  results.replaceChildren(...data.hits.map((hit) => {
    const row = el("div", "row");
    const text = el("div", "row-text");
    const open = el("button", "row-open", hit.text);
    open.type = "button";
    open.dataset.m = "open";
    open.dataset.id = hit.id;
    open.dataset.start = hit.start_ms;
    text.append(open, el("div", "helper", `${hit.title} · ${meetingClock(hit.start_ms)} · ${hit.speaker}`));
    row.append(text);
    return row;
  }));
}

// The Ask page: chats about every meeting, or the ones chosen under the question.
const askState = { chats: [], asking: null, chat: null };

function askRange(scope) {
  const now = new Date();
  const day = (offset) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset).getTime();
  const monday = -((now.getDay() + 6) % 7);
  switch (scope) {
    case "today": return { from: day(0) };
    case "yesterday": return { from: day(-1), to: day(0) };
    case "week": return { from: day(monday) };
    case "last_week": return { from: day(monday - 7), to: day(monday) };
    case "all": return {};
    default: return scope.startsWith("folder:") ? { folder: Number(scope.slice(7)) } : { meeting: Number(scope) };
  }
}

function renderAskScope({ meetings: rows, folders }) {
  const select = $("ask-scope");
  const option = (value, label) => Object.assign(el("option", "", label), { value });
  const chosen = select.value || "all";
  const times = [["all", "All meetings"], ["today", "Today"], ["yesterday", "Yesterday"], ["week", "This week"], ["last_week", "Last week"]];
  const items = times.map(([value, label]) => option(value, label));
  if (folders.length) {
    const group = el("optgroup");
    group.label = "A folder";
    group.append(...folders.map((folder) => option(`folder:${folder.id}`, folder.name)));
    items.push(group);
  }
  if (rows.length) {
    const group = el("optgroup");
    group.label = "One meeting";
    group.append(...rows.slice(0, 30).map((row) => option(String(row.id), meetingTitle(row))));
    items.push(group);
  }
  select.replaceChildren(...items);
  select.value = chosen;
  if (!select.value) select.value = "all";
}

function askReady() {
  const data = meetingState.data;
  const ready = data?.can_assist && !data.thinking;
  $("ask-send").disabled = !ready || !$("ask-question").value.trim();
  $("meeting-ask-send").disabled = !ready || !$("meeting-question").value.trim();
}

// The questions and answers of one chat.
function askTurns(turns, asking, waiting) {
  const thread = turns.flatMap((turn) => {
    const answer = el("div", "meeting-prose ask-answer");
    answer.dataset.failed = String(turn.failed);
    answer.append(turn.failed ? el("p", "", turn.text) : meetingProse(turn.text));
    return [el("p", "ask-asked", turn.question), answer];
  });
  if (asking) thread.push(el("p", "ask-asked", asking.question), el("p", "helper ask-wait", waiting));
  return thread;
}

// The Ask tab of the open meeting. Its chat has the meeting's ID.
function renderMeetingAsk() {
  const id = meetingState.open;
  const turns = askState.chats.find((item) => item.id === id)?.turns ?? [];
  const asking = id !== null && askState.asking?.chat === id ? askState.asking : null;
  const data = meetingState.data;
  $("meeting-thread").replaceChildren(...askTurns(turns, asking, "Reading the meeting…"));
  $("meeting-ask-panel").dataset.started = String(turns.length > 0 || Boolean(asking));
  $("meeting-ideas").hidden = turns.length > 0 || Boolean(asking);
  $("meeting-ask-clear").hidden = !turns.length || Boolean(asking);
  $("meeting-ask-hint").textContent = data && !data.can_assist ? data.assist_hint : "";
  askReady();
}

function renderAsk() {
  const chats = askState.chats.filter((item) => !item.of_meeting);
  const chat = chats.find((item) => item.id === askState.chat);
  const asking = askState.chat !== null && askState.asking?.chat === askState.chat ? askState.asking : null;
  const turns = chat?.turns ?? [];
  const started = turns.length > 0 || Boolean(asking);
  const data = meetingState.data;
  $("ask-page").dataset.started = String(started);
  $("ask-title").classList.toggle("sr-only", started);
  $("ask-new").hidden = !started;
  $("ask-history").hidden = !chats.length;
  $("ask-ideas").hidden = started;
  if (data && !data.can_assist) $("ask-hint").textContent = data.assist_hint;
  else $("ask-hint").textContent = started ? "" : "Hanasu sends the parts that fit your question to the cleanup model you chose in Styles.";
  $("ask-thread").replaceChildren(...askTurns(turns, asking, "Looking through your meetings…"));
  renderMeetingAsk();

  $("ask-chats").replaceChildren(...chats.map((item) => {
    const row = el("div", "ask-chat");
    const question = item.turns[0].question;
    const open = el("button", "record-menu-item", question);
    open.type = "button";
    open.dataset.m = "open_chat";
    open.dataset.chat = item.id;
    if (item.id === askState.chat) open.setAttribute("aria-current", "true");
    const remove = el("button", "icon-button");
    remove.type = "button";
    remove.dataset.m = "delete_chat";
    remove.dataset.chat = item.id;
    remove.title = "Delete chat";
    remove.setAttribute("aria-label", `Delete chat: ${question}`);
    remove.append(icon("trash"));
    row.append(open, remove);
    return row;
  }));
}

// Puts the newest question at the top, so a long answer reads from its start.
function showLastQuestion() {
  const thread = currentView === "ask" ? "#ask-thread" : "#meeting-thread";
  [...document.querySelectorAll(`${thread} .ask-asked`)].at(-1)?.scrollIntoView({ block: "start" });
}

const askToday = () => new Date().toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long", year: "numeric" });

function sendMeetingQuestion() {
  const box = $("meeting-question");
  const question = box.value.trim();
  if (!question || $("meeting-ask-send").disabled || !meetingState.open) return;
  meetingSend("chat", { chat: meetingState.open, meeting: meetingState.open, question, today: askToday() });
  box.value = "";
  askReady();
}

function sendQuestion() {
  const box = $("ask-question");
  const question = box.value.trim();
  if (!question || $("ask-send").disabled) return;
  askState.chat ??= Date.now();
  meetingSend("chat", { chat: askState.chat, question, today: askToday(), ...askRange($("ask-scope").value) });
  box.value = "";
  askReady();
}

function toggleMenu([button, menu], open = menu.hidden) {
  menu.hidden = !open;
  button.setAttribute("aria-expanded", String(open));
}
const recordMenu = [$("record-more"), $("record-menu")];
const chatMenu = [$("ask-history"), $("ask-chats")];
const meetingMenu = [$("meeting-more"), $("meeting-menu")];
const menus = [recordMenu, chatMenu, meetingMenu];

$("record-more").addEventListener("click", () => toggleMenu(recordMenu));
$("meeting-more").addEventListener("click", () => toggleMenu(meetingMenu));
document.addEventListener("click", (event) => {
  // A deleted chat row is already gone from the page when its click arrives here.
  if (!event.target.isConnected) return;
  for (const pair of menus) {
    if (!pair[1].hidden && !pair.some((node) => node.contains(event.target))) toggleMenu(pair, false);
  }
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    for (const pair of menus) {
      if (pair[1].hidden) continue;
      toggleMenu(pair, false);
      pair[0].focus();
    }
    return;
  }
  const command = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
  if (command && event.key.toLowerCase() === "f" && currentView === "meetings" && meetingState.open !== null && !document.querySelector("dialog[open]")) {
    event.preventDefault();
    showMeetingTab("transcript");
    $("transcript-find").focus();
    $("transcript-find").select();
    return;
  }
  if (!command || event.key.toLowerCase() !== "k") return;
  if (!["meetings", "ask"].includes(currentView) || document.querySelector("dialog[open]")) return;
  event.preventDefault();
  showMeetingHome();
  $("meeting-search").focus();
});
$("meeting-search-key").textContent = navigator.platform.startsWith("Mac") ? "⌘K" : "Ctrl+K";

function showMeetingHome() {
  if (meetingState.open !== null) {
    closeMeeting();
    meetingSend("close");
  }
  showView("meetings", false);
}
// Choosing Meetings again goes back from an open meeting to the list.
$("meetings-link").addEventListener("click", showMeetingHome);

$("ask-form").addEventListener("submit", (event) => {
  event.preventDefault();
  sendQuestion();
});
$("ask-question").addEventListener("input", askReady);
$("meeting-question").addEventListener("input", askReady);
for (const [box, ask] of [["ask-question", sendQuestion], ["meeting-question", sendMeetingQuestion]]) {
  $(box).addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    ask();
  });
}
$("meeting-ideas").addEventListener("click", (event) => {
  const idea = event.target.closest("[data-ask-one]");
  if (!idea) return;
  $("meeting-question").value = idea.dataset.askOne;
  askReady();
  $("meeting-question").focus();
  sendMeetingQuestion();
});
$("ask-ideas").addEventListener("click", (event) => {
  const idea = event.target.closest("[data-ask]");
  if (!idea) return;
  $("ask-scope").value = idea.dataset.scope;
  $("ask-question").value = idea.dataset.ask;
  askReady();
  $("ask-question").focus();
  sendQuestion();
});

// Recording waits for the reminder to ask everyone, which is shown once.
let recordRequest = ["start", {}];
function requestRecording(...request) {
  recordRequest = request;
  if (meetingState.data?.config.consent_acknowledged) meetingSend(...request);
  else $("meeting-consent").showModal();
}
const chosenFolder = () => (typeof meetingState.folder === "number" ? { folder: meetingState.folder } : {});

const folderColors = ["gray", "violet", "blue", "teal", "green", "yellow", "orange", "red"];
const folderIcons = ["folder", "people", "star", "home", "book", "message", "pen", "clock", "terminal", "speed"];
// `id` is the folder being changed, and `meeting` goes into a new folder.
const folderEdit = { id: null, meeting: null };

for (const [box, name, values] of [["folder-colors", "folder-color", folderColors], ["folder-icons", "folder-icon", folderIcons]]) {
  $(box).append(...values.map((value) => {
    const label = el("label", "folder-choice");
    const input = Object.assign(el("input", "sr-only"), { type: "radio", name, value });
    const mark = name === "folder-icon" ? icon(value) : el("span", "folder-swatch");
    if (name === "folder-color") mark.dataset.color = value;
    input.setAttribute("aria-label", value[0].toUpperCase() + value.slice(1));
    label.title = input.getAttribute("aria-label");
    label.append(input, mark);
    return label;
  }));
}

function openFolder(folder, meeting = null) {
  Object.assign(folderEdit, { id: folder?.id ?? null, meeting });
  $("folder-title").textContent = folder ? "Change folder" : "New folder";
  $("folder-save").textContent = folder ? "Save" : "Create folder";
  $("folder-delete").hidden = !folder;
  $("folder-name").value = folder?.name ?? "";
  const next = folderColors[1 + (meetingState.data?.folders.length ?? 0) % (folderColors.length - 1)];
  document.querySelector(`[name=folder-color][value=${folder?.color ?? next}]`).checked = true;
  document.querySelector(`[name=folder-icon][value=${folder?.icon ?? "folder"}]`).checked = true;
  $("folder-dialog").showModal();
  $("folder-name").focus();
}
$("folder-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const chosen = (name) => document.querySelector(`[name=${name}]:checked`).value;
  meetingSend("save_folder", { id: folderEdit.id, name: $("folder-name").value, color: chosen("folder-color"), icon: chosen("folder-icon") });
});
$("meeting-folder").addEventListener("change", (event) => {
  const { value } = event.target;
  event.target.blur();
  if (value === "new") {
    renderFolders(meetingState.data);
    openFolder(null, meetingState.open);
  } else {
    meetingSend("move", { id: meetingState.open, folder: value ? Number(value) : null });
  }
});

function meetingAction(button) {
  if (button.closest("#meeting-menu")) toggleMenu(meetingMenu, false);
  const id = Number(button.dataset.id) || meetingState.open;
  switch (button.dataset.m) {
    case "options": toggleMenu(recordMenu, false); $("meeting-options").showModal(); break;
    case "close_options": $("meeting-options").close(); break;
    case "chat_history": toggleMenu(chatMenu); break;
    case "new_chat":
      askState.chat = null;
      $("ask-scope").value = "all";
      renderAsk();
      $("ask-question").focus();
      break;
    case "open_chat":
      askState.chat = Number(button.dataset.chat);
      toggleMenu(chatMenu, false);
      renderAsk();
      showLastQuestion();
      break;
    case "delete_chat": {
      const chat = Number(button.dataset.chat);
      if (chat === askState.chat) askState.chat = null;
      meetingSend("delete_chat", { chat });
      break;
    }
    case "start":
      toggleMenu(recordMenu, false);
      showView("meetings");
      requestRecording("start", chosenFolder());
      break;
    case "continue":
      saveMeetingNotes();
      requestRecording("continue", { id });
      break;
    case "upload":
      toggleMenu(recordMenu, false);
      meetingSend("upload", chosenFolder());
      break;
    case "folder":
      meetingState.folder = button.dataset.folder === "trash" ? "trash" : Number(button.dataset.folder) || null;
      renderFolders(meetingState.data);
      renderMeetingList(meetingState.data);
      document.querySelector(".folder-chip[aria-pressed=true]")?.focus();
      break;
    case "new_folder": openFolder(null); break;
    case "edit_folder": openFolder(meetingState.data.folders.find((item) => item.id === meetingState.folder)); break;
    case "close_folder": $("folder-dialog").close(); break;
    case "delete_folder":
      $("folder-dialog").close();
      askConfirmation("Delete this folder?", "Its meetings stay in the list.", "Delete folder", () => meetingSend("delete_folder", { id: folderEdit.id }));
      break;
    case "restore": meetingSend("restore", { id }); break;
    case "delete_forever":
      askConfirmation("Delete this meeting for good?", "The recording, transcript, and summary are removed from this computer. This can’t be undone.", "Delete", () => meetingSend("delete_forever", { id }));
      break;
    case "empty_trash":
      askConfirmation("Empty the trash?", "Every meeting in the trash is removed from this computer. This can’t be undone.", "Empty trash", () => meetingSend("empty_trash"));
      break;
    case "transcribe_again":
      askConfirmation("Transcribe this meeting again?", "Hanasu writes a new transcript with the speech model you use now. The current one stays until the new one is complete.", "Transcribe again", () => meetingSend("transcribe_again", { id }));
      break;
    case "copy_tab": copyMeetingTab(); break;
    case "edit_summary": editSummary(); break;
    case "done_summary":
      stopEditing();
      meetingSend("open", { id });
      break;
    case "clear_ask": meetingSend("delete_chat", { chat: id }); break;
    case "stop": saveMeetingNotes(); meetingSend("stop"); break;
    case "pause": meetingSend("pause"); break;
    case "resume": meetingSend("resume"); break;
    case "show_echoes": meetingSend("show_echoes", { id }); break;
    case "open":
      meetingState.scrollTo = button.dataset.start === undefined ? null : Number(button.dataset.start);
      if (currentView !== "meetings") showView("meetings", false);
      meetingSend("open", { id });
      break;
    case "back": closeMeeting(); meetingSend("close"); break;
    case "transcribe": meetingSend("transcribe", { id }); break;
    case "separate": meetingSend("separate_speakers", { id }); break;
    case "export": meetingSend("export", { id, format: button.dataset.format }); break;
    case "show_exports": meetingSend("show_exports"); break;
    case "delete":
      saveMeetingNotes();
      stopEditing();
      meetingSend("delete", { id });
      break;
    case "play": meetingSend("play", { id, start_ms: Number(button.dataset.start) }); break;
    case "stop_playback": meetingSend("stop_playback"); break;
    case "cancel_model": meetingSend("cancel_speaker_model"); break;
    case "choose_save_folder": meetingSend("choose_save_folder"); break;
    case "stop_save_folder": meetingSend("stop_save_folder"); break;
    case "copy_mcp":
      navigator.clipboard.writeText($("meeting-mcp-config").value)
        .then(() => showToast("Copied."), () => {
          $("meeting-mcp-config").select();
          showToast("Press Ctrl+C to copy the selected settings.");
        });
      break;
  }
}

document.addEventListener("click", (event) => {
  const button = event.target.closest("[data-m]");
  if (button && !button.disabled) meetingAction(button);
});

function saveMeetingOptions() {
  meetingSend("save_options", {
    record_system_audio: $("meeting-system").checked,
    ai_access: $("meeting-ai").checked,
    separate_speakers: $("meeting-speakers").checked,
    auto_summary: $("meeting-auto").checked,
    watch_calls: $("meeting-calls").checked,
    call_names: $("meeting-names").checked,
  });
}
["meeting-system", "meeting-ai", "meeting-speakers", "meeting-auto", "meeting-calls", "meeting-names"].forEach((id) => $(id).addEventListener("change", saveMeetingOptions));

$("meeting-consent").addEventListener("close", () => {
  if ($("meeting-consent").returnValue !== "confirm") return;
  meetingSend("acknowledge_consent");
  meetingSend(...recordRequest);
});
$("meeting-shortcut").addEventListener("change", (event) => {
  event.stopPropagation();
  const shortcut = savedShortcut("meeting-shortcut");
  if (shortcut !== (meetingState.data?.config.shortcut || "")) meetingSend("save_shortcut", { shortcut });
});

document.querySelector(".meeting-tabs").addEventListener("click", (event) => {
  const tab = event.target.closest("[data-tab]");
  if (tab) showMeetingTab(tab.dataset.tab);
});
document.querySelector(".meeting-tabs").addEventListener("keydown", (event) => {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
  if (!step) return;
  const next = meetingTabs[(meetingTabs.indexOf(meetingState.tab) + step + meetingTabs.length) % meetingTabs.length];
  showMeetingTab(next);
  $(`meeting-tab-${next}`).focus();
});
$("meeting-notes").addEventListener("input", () => {
  clearTimeout(meetingState.notesTimer);
  meetingState.notesTimer = setTimeout(saveMeetingNotes, 600);
});
$("meeting-notes").addEventListener("blur", saveMeetingNotes);
$("meeting-rewrite").addEventListener("submit", (event) => {
  event.preventDefault();
  if (!meetingState.open) return;
  saveMeetingNotes();
  meetingSend("summarize", { id: meetingState.open, request: $("meeting-request").value.trim(), template: $("meeting-pick-template").value });
  $("meeting-request").value = "";
});
$("meeting-pick-template").addEventListener("change", (event) => {
  const locked = templateLocked(event.target.value);
  $("meeting-pick-pro").hidden = !locked;
  if (locked) event.target.value = "default";
});
$("meeting-template").addEventListener("change", (event) => {
  const locked = templateLocked(event.target.value);
  $("meeting-template-pro").hidden = !locked;
  if (locked) event.target.value = defaultTemplate();
  else saveTemplate();
  $("meeting-custom-row").hidden = locked || event.target.value !== "custom";
  if (event.target.value === "custom" && !locked) $("meeting-custom").focus();
});
$("meeting-custom").addEventListener("change", saveTemplate);

$("meeting-title").addEventListener("change", () => {
  if (meetingState.open) meetingSend("rename", { id: meetingState.open, title: $("meeting-title").value });
});
$("meeting-speaker-list").addEventListener("change", (event) => {
  const input = event.target.closest("input[data-speaker]");
  if (input && meetingState.open) meetingSend("rename_speaker", { id: meetingState.open, speaker: input.dataset.speaker, name: input.value });
});

$("meeting-search").addEventListener("input", () => {
  clearTimeout(meetingState.searchTimer);
  const query = $("meeting-search").value.trim();
  if (!query) {
    $("meeting-results").hidden = true;
    $("meeting-results-count").hidden = true;
    return;
  }
  meetingState.searchTimer = setTimeout(() => meetingSend("search", { query }), 150);
});

$("meeting-ask-form").addEventListener("submit", (event) => {
  event.preventDefault();
  sendMeetingQuestion();
});

function scrollToLine() {
  if (meetingState.scrollTo === null || meetingState.scrollTo === undefined) return;
  const row = document.querySelector(`.meeting-line[data-start="${meetingState.scrollTo}"]`);
  meetingState.scrollTo = null;
  row?.scrollIntoView({ block: "center" });
  row?.setAttribute("data-found", "");
}

const receiveBeforeMeetings = window.hanasuReceive;
window.hanasuReceive = (message) => {
  const { type, data } = message;
  switch (type) {
    case "meetings": renderMeetings(data); break;
    case "meeting":
      renderMeeting(data);
      scrollToLine();
      break;
    case "meeting_lines":
      if (data.id === meetingState.open) {
        meetingState.names = { ...meetingState.names, ...data.speaker_names };
        const list = $("meeting-transcript");
        if (!list.querySelector(".meeting-line")) list.replaceChildren();
        // Follow new lines only when the end of the transcript is already in view.
        const end = list.getBoundingClientRect().bottom <= window.innerHeight + 80;
        data.lines.forEach((line) => list.append(transcriptLine(line)));
        meetingState.lines = [...meetingState.lines, ...data.lines];
        markTurns();
        if ($("transcript-find").value) markFound();
        if (end && meetingState.tab === "transcript") list.lastElementChild?.scrollIntoView({ block: "nearest" });
        const count = list.querySelectorAll(".meeting-line").length;
        $("meeting-line-count").textContent = `${count} ${count === 1 ? "line" : "lines"}`;
      }
      break;
    case "meeting_progress": {
      updateMeetingClock(data.elapsed_ms);
      data.levels.forEach((level, index) => { $(`meeting-level-${index}`).value = Math.min(1, Math.sqrt(level / 1000)); });
      break;
    }
    case "meeting_view":
      showView("meetings");
      if (data.ask_consent) {
        recordRequest = ["start", {}];
        if (!$("meeting-consent").open) $("meeting-consent").showModal();
      }
      break;
    case "meeting_chats":
      Object.assign(askState, { chats: data.chats, asking: data.asking });
      if (!data.chats.length) toggleMenu(chatMenu, false);
      renderAsk();
      showLastQuestion();
      break;
    case "meeting_search": renderSearch(data); break;
    case "meeting_folder":
      $("folder-dialog").close();
      if (folderEdit.meeting !== null) meetingSend("move", { id: folderEdit.meeting, folder: data.id });
      else {
        meetingState.folder = data.id;
        renderFolders(meetingState.data);
        renderMeetingList(meetingState.data);
      }
      break;
    case "meeting_playback":
      clearTimeout(meetingState.playTimer);
      meetingState.playing = data.playing ? data : null;
      if (data.playing) meetingState.playTimer = setTimeout(() => { meetingState.playing = null; markPlaying(); }, data.length_ms + 500);
      markPlaying();
      break;
    case "meeting_model": {
      const model = meetingState.data?.speaker_model;
      if (model) {
        model.received = data.received;
        $("meeting-model-actions").hidden = false;
        $("meeting-model-status").textContent = `Downloading the speaker model… ${Math.floor(data.received * 100 / data.size)}%`;
      }
      break;
    }
    default: receiveBeforeMeetings?.(message);
  }
};

meetingSend("list");
