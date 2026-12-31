"use strict";

const icons = {
  publish: '<path d="M12 16V4m-5 5 5-5 5 5M5 20h14"/>',
  download: '<path d="M12 4v12m-5-5 5 5 5-5M5 20h14"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  text: '<path d="M5 4h14M12 4v16m-4 0h8M5 4v4m14-4v4"/>',
  speed: '<path d="M4 18a9 9 0 1 1 16 0M12 12l4-4M5 18h14"/><circle cx="12" cy="12" r="1"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  wave: '<path d="M3 10v4m4-7v10m5-14v18m5-13v8m4-6v4"/>',
  home: '<path d="m3 10 9-7 9 7v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 21v-7h6v7"/>',
  history: '<path d="M3 11a9 9 0 1 1 2.7 6.5M3 4v7h7m2-4v5l3 2"/>',
  book: '<path d="M12 5c-3-2-6-2-9-1v15c3-1 6-1 9 1 3-2 6-2 9-1V4c-3-1-6-1-9 1zm0 0v15M6 8h3m-3 4h3m6-4h3m-3 4h3"/>',
  scissors: '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="m8 8 13 13M8 16l5-5m3-3 5-5"/>',
  type: '<path d="M4 7V5h16v2M12 5v14m-3 0h6"/>',
  pen: '<path d="m16 3 5 5-12 12-6 1 1-6zm-2 2 5 5M4 15l5 5"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M20 10l1-2-2-2-2 1-2-1-1-3h-4L9 6 7 7 5 6 3 8l1 2v4l-1 2 2 2 2-1 2 1 1 3h4l1-3 2-1 2 1 2-2-1-2z"/>',
  minimize: '<path d="M5 12h14"/>',
  maximize: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
  arrow: '<path d="M4 12h15m-6-6 6 6-6 6"/>',
  mic: '<rect x="9" y="3" width="6" height="12" rx="3"/><path d="M5 11v1a7 7 0 0 0 14 0v-1m-7 8v3m-3 0h6"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
  trash: '<path d="M4 7h16m-10-3h4m-8 3 1 13h10l1-13M10 10v7m4-7v7"/>',
  search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5m0-8h.01"/>',
  refresh: '<path d="M20 8a8 8 0 0 0-14-2L4 8m0-4v4h4m-4 8a8 8 0 0 0 14 2l2-2m0 4v-4h-4"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M15 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  logout: '<path d="M10 4H5v16h5m4-4 4-4-4-4m4 4H9"/>',
  terminal: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="m7 9 3 3-3 3m6 0h4"/>',
  circle: '<circle cx="12" cy="12" r="8"/>',
  message: '<path d="M20 16a2 2 0 0 1-2 2H9l-5 3V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2zM8 9h8m-8 4h5"/>',
  external: '<path d="M13 4h7v7m0-7-9 9m7 1v6H4V6h6"/>',
  folder: '<path d="M3 8a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  star: '<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.6l6.2-.9z"/>',
  more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
  upload: '<path d="M12 16V4m-5 5 5-5 5 5M4 16v4h16v-4"/>',
  bold: '<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zm0 7h7a3.5 3.5 0 0 1 0 7H7z"/>',
  heading: '<path d="M6 5v14M18 5v14M6 12h12"/>',
  list: '<path d="M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01"/>',
  play: '<path d="m8 5 11 7-11 7z"/>',
  people: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.6a3.5 3.5 0 0 1 0 6.8M18.5 14.5A6.5 6.5 0 0 1 21.5 20"/>',
};

const promptNames = { polish: "Natural", verbatim: "Verbatim", improve: "Improve Transcriptions", clean: "Clean", casual: "Conversational", professional: "Professional", custom: "Custom prompt" };
const styleText = {
  polish: "Drops “um”, repeats, and false starts, adds punctuation, and applies corrections like “no, I meant Friday”.",
  verbatim: "Exactly what you said, word for word.",
};
const shortcutText = {
  hold: ["Hold", " to record. Release to transcribe.", "Record while you hold the shortcut. Double-tap it to keep recording hands-free until you press it again."],
  toggle: ["Press", " to start. Press it again to transcribe.", "Press once to record and again to stop. Double-tap to keep recording hands-free until you press it again."],
  auto: ["Hold or tap", " to record.", "Hold for push-to-talk, or tap once to start and again to stop. Double-tap to keep recording hands-free."],
};

const $ = (id) => document.getElementById(id);
const prettyNumber = new Intl.NumberFormat();
const shortDate = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const shortDay = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const shortTime = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const historyDate = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });
const navLinks = [...document.querySelectorAll("[data-view]")];
const chatgptSetup = {
  unchecked: { label: "Not checked", title: "Connect ChatGPT", description: "Hanasu will check for a saved ChatGPT sign-in.", action: "check_chatgpt", button: "Check sign-in" },
  checking: { label: "Checking…", title: "Checking your ChatGPT sign-in…", description: "Hanasu is checking for a saved ChatGPT sign-in." },
  sign_in_required: { label: "Sign-in required", title: "Sign in to start dictating", description: "Use your ChatGPT account. Your browser opens to sign in.", action: "sign_in_chatgpt", button: "Sign in with ChatGPT", icon: "arrow" },
  signing_in: { label: "Waiting for sign-in…", title: "Finish signing in", description: "Complete sign-in in your browser. Hanasu continues automatically.", action: "cancel_chatgpt_sign_in", button: "Cancel sign-in", icon: "close" },
  signing_out: { label: "Signing out…", title: "Signing out of ChatGPT…", description: "Wait for Hanasu to finish signing out." },
  signed_in: { label: "Ready to dictate", ready: true },
  failed: { label: "Check ChatGPT sign-in", title: "Couldn't connect to ChatGPT", action: "check_chatgpt", button: "Check again" },
};

let state = null;
let currentView = "home";
let phase = "idle";
let canStopRecording = true;
let currentEntry = null;
let editingSnippet = null;
let settingsDirty = false;
let settingsPending = false;
let providerDirty = false;
let providerPending = false;
let cleanupDirty = false;
let cleanupPending = false;
let cleanupShortcutDirty = false;
let editingPrompt = false;
let promptId = null;
let updateShown = false;
let offeredUpdate = null;
let playback = null;
let historyRows = [];
let historyQuery = "";
let focusAfterChatgptSetup = false;
let toastTimer;
let recordMessageTimer;
let searchTimer;
let confirmAction;
let providerQueued = false;
let cleanupQueued = false;
let cleanupEndpointChosen = false;
let openApps = [];
let promptQueued = false;
let sentProviderKey = "";
let sentCleanupKey = "";
let assistDirty = false;
const rendered = {};

// At rest the bars draw the Hanasu waveform. While recording they trace the microphone.
// The extra bar waits past the right edge and shows the sound arriving now.
const restingBars = [8, 13, 20, 29, 47, 65, 48, 33, 65, 82, 100, 73, 42, 29, 21, 14, 8, 0];
const barStep = 50;
const barPitch = 8;
const bars = restingBars.map(() => document.createElement("i"));
const strip = document.createElement("span");
strip.append(...bars);
$("signal").append(strip);
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let levels = [];
let level = 0;
let peak = 0;
let signalFrame;
let clockTimer;

function drawBars(heights, shift = 0) {
  bars.forEach((bar, index) => { bar.style.height = `${heights[index]}%`; });
  strip.style.transform = `translateX(${-shift}px)`;
}

function startSignal() {
  const started = Date.now();
  const tick = () => {
    const seconds = Math.floor((Date.now() - started) / 1000);
    const left = state.max_recording_seconds - seconds;
    $("record-clock").textContent = left <= 10 ? `Stops in ${Math.max(0, left)} sec`
      : `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  };
  let stepped = performance.now();
  // The newest sound enters on the right and moves left, as in the pill.
  const frame = (now) => {
    // A hidden window draws no frames, so skip what was missed.
    if (now - stepped > 1000) stepped = now;
    while (now - stepped >= barStep) {
      levels = [...levels.slice(1), level];
      peak = level;
      stepped += barStep;
    }
    levels[levels.length - 1] = peak;
    drawBars(levels.map((value) => 5 + 95 * value), calm.matches ? 0 : barPitch * Math.max(0, now - stepped) / barStep);
    signalFrame = requestAnimationFrame(frame);
  };
  levels = bars.map(() => 0);
  level = peak = 0;
  tick();
  clockTimer = setInterval(tick, 250);
  signalFrame = requestAnimationFrame(frame);
}

function stopSignal() {
  clearInterval(clockTimer);
  cancelAnimationFrame(signalFrame);
  drawBars(restingBars);
}

drawBars(restingBars);

// Rebuilding a list is the slow part of an update, so skip it when nothing changed.
function changed(name, ...data) {
  const next = JSON.stringify(data);
  if (rendered[name] === next) return false;
  rendered[name] = next;
  return true;
}

// Settings store the Win key as "Super", its name on Linux.
const isMac = navigator.userAgent.includes("Macintosh");
const superName = navigator.userAgent.includes("Windows") ? "Win" : isMac ? "Cmd" : "Super";
const altName = isMac ? "Option" : "Alt";
const shownShortcut = (text) => text.replace(/\bSuper\b/, superName).replace(/\bAlt\b/, altName);
const savedShortcut = (id) => $(id).value.replace(/\b(Win|Cmd)\b/, "Super").replace(/\bOption\b/, "Alt");

function send(type, attributes = {}) {
  window.ipc?.postMessage(JSON.stringify({ type, ...attributes }));
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function drawIcon(node, name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.65");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = icons[name];
  node.replaceChildren(svg);
}

function icon(name, classes = "") {
  const mark = el("span", classes);
  mark.dataset.icon = name;
  drawIcon(mark, name);
  return mark;
}

function iconButton(name, label, action, attrs) {
  const button = el("button", "icon-button");
  button.type = "button";
  button.setAttribute("aria-label", label);
  button.title = label;
  button.dataset.action = action;
  Object.assign(button.dataset, attrs);
  button.append(icon(name));
  return button;
}

function showView(view, focus = true) {
  if (!document.getElementById(view)?.classList.contains("view")) return;
  currentView = view;
  navLinks.forEach((button) => {
    if (button.dataset.view === view) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  });
  document.querySelectorAll(".view").forEach((section) => { section.hidden = section.id !== view; });
  $("content").scrollTop = 0;
  if (view === "styles") send("list_apps");
  if (focus) $("content").focus({ preventScroll: true });
}

function showToast(text, failed = false) {
  clearTimeout(toastTimer);
  const toast = $("toast");
  toast.textContent = text;
  toast.dataset.failed = String(failed);
  toast.hidden = false;
  // Shown again as a popover, it sits above a dialog that opened after it.
  if (toast.showPopover) {
    if (toast.matches(":popover-open")) toast.hidePopover();
    toast.showPopover();
  }
  toastTimer = setTimeout(() => { toast.hidden = true; }, failed ? 6200 : 3000);
}

function empty(iconName, title, body) {
  const row = el("div", "empty");
  const copy = el("div");
  copy.append(el("h3", "", title), el("p", "", body));
  row.append(icon(iconName, "empty-icon"), copy);
  return row;
}

function dateText(entry) {
  const when = new Date(entry.created_at);
  if (Number.isNaN(when.getTime())) return "Saved dictation";
  return shortDate.format(when);
}

function rowMeta(entry, when = dateText(entry)) {
  const words = `${prettyNumber.format(entry.words)} ${entry.words === 1 ? "word" : "words"}`;
  const length = entry.audio_ms >= 1000 ? `${Math.round(entry.audio_ms / 1000)} sec` : "Under a second";
  return `${when} · ${words} · ${length}`;
}

function entryRow(entry, full = false) {
  const row = el("article", "row");
  const summary = el("div", "row-text");
  const open = el("button", "row-open row-preview", entry.preview);
  open.type = "button";
  open.dataset.action = "read_entry";
  open.dataset.id = entry.id;
  const style = promptNames[entry.style];
  const said = new Date(entry.created_at);
  // History groups rows under their date, so the row needs only the time.
  const meta = rowMeta(entry, full && !Number.isNaN(said.getTime()) ? shortTime.format(said) : undefined);
  summary.append(open, el("p", "helper row-meta", full && style ? `${meta} · ${style}` : meta));
  const actions = el("div", "row-actions");
  actions.append(iconButton("copy", "Copy transcript", "copy", { id: entry.id }));
  if (full) {
    if (entry.has_recording) {
      actions.append(iconButton("refresh", "Transcribe recording again", "retranscribe", { id: entry.id }));
      summary.append(recordingControls(entry));
    }
    actions.append(iconButton("trash", "Delete dictation", "delete_entry", { id: entry.id }));
  }
  row.append(summary, actions);
  return row;
}

// Home shows only when it was said. Word count and length are in the popup and History.
function recentRow(entry) {
  const row = entryRow(entry);
  const when = new Date(entry.created_at);
  const today = when.toDateString() === new Date().toDateString();
  const meta = row.querySelector(".helper");
  if (!Number.isNaN(when.getTime())) meta.textContent = (today ? shortTime : shortDay).format(when);
  row.lastChild.before(meta);
  return row;
}

function recordingControls(entry) {
  const controls = el("div", "recording-controls");
  const button = iconButton("play", "Play recording", "play_recording", { id: entry.id });
  const progress = el("input");
  progress.type = "range";
  progress.min = 0;
  progress.max = entry.audio_ms;
  progress.step = 1;
  progress.value = 0;
  progress.dataset.recording = entry.id;
  progress.setAttribute("aria-label", "Recording position");
  progress.addEventListener("change", () => send("seek_recording", { id: entry.id, elapsed_ms: Number(progress.value) }));
  controls.append(button, progress, el("span", "helper", `${Math.floor(entry.audio_ms / 60000)}:${String(Math.floor(entry.audio_ms / 1000) % 60).padStart(2, "0")}`));
  if (playback?.id === entry.id) updatePlaybackControls(controls, playback);
  return controls;
}

function updatePlaybackControls(controls, { playing, elapsed_ms }) {
  const button = controls.querySelector("button");
  if (button.dataset.playing !== String(playing)) {
    button.dataset.playing = String(playing);
    const label = playing ? "Stop playback" : "Play recording";
    button.setAttribute("aria-label", label);
    button.title = label;
    drawIcon(button.firstChild, playing ? "stop" : "play");
  }
  const progress = controls.querySelector("input");
  if (document.activeElement !== progress || !playing) progress.value = elapsed_ms;
}

function clockText(ms) {
  const seconds = Math.floor(ms / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const rest = String(seconds % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

function renderUnfinished() {
  const clips = state.unfinished || [];
  $("unfinished").hidden = !clips.length;
  if (!changed("unfinished", clips, phase)) return;
  $("unfinished-list").replaceChildren(...clips.map((clip) => {
    const row = el("article", "row");
    const summary = el("div", "row-text");
    summary.append(el("span", "row-open", `Recording from ${dateText(clip)}`), el("p", "helper", `${clockText(clip.audio_ms)} of audio, not transcribed yet`));
    const actions = el("div", "row-actions");
    const transcribe = iconButton("refresh", "Transcribe this recording", "transcribe_unfinished", { id: clip.id });
    transcribe.disabled = phase !== "idle";
    actions.append(transcribe, iconButton("trash", "Delete this recording", "delete_unfinished", { id: clip.id }));
    row.append(icon("mic", "row-leading"), summary, actions);
    return row;
  }));
}

function renderHistory(rows, query) {
  historyRows = rows;
  historyQuery = query;
  if (!changed("history", rows, query, state?.settings.save_history)) return;
  const filtered = rows;
  const list = $("history-list");
  $("history-count").hidden = !filtered.length || !query.trim();
  $("history-count").textContent = `${filtered.length} ${filtered.length === 1 ? "dictation" : "dictations"}`;
  const focused = list.contains(document.activeElement) ? { ...document.activeElement.dataset } : null;
  list.replaceChildren();
  let heading;
  let groups;
  for (const entry of filtered) {
    const date = new Date(entry.created_at);
    const next = Number.isNaN(date.getTime()) ? "Saved dictations" : historyDate.format(date);
    if (next !== heading) {
      heading = next;
      groups = el("div", "list");
      list.append(el("h2", "history-date", heading), groups);
    }
    groups.append(entryRow(entry, true));
  }
  if (!filtered.length) {
    const message = query.trim() ? ["search", "No matching dictations", "Try a different search or clear the search field."]
      : ["history", "No saved dictations yet", "Record a dictation with history on or transcribe a WAV file."];
    const panel = el("div", "list");
    panel.append(empty(...message));
    list.append(panel);
  }
  if (focused) [...list.querySelectorAll("button")].find((button) => button.dataset.action === focused.action && button.dataset.id === focused.id)?.focus({ preventScroll: true });
}

function renderDictionary() {
  const sort = $("dictionary-sort").value;
  const starred = new Set(state.starred);
  const uses = state.word_uses;
  if (!changed("dictionary", state.dictionary, state.starred, uses, sort)) return;
  const list = $("dictionary-list");
  $("dictionary-count").textContent = `${state.dictionary.length} / 50`;
  const words = [...state.dictionary];
  if (sort === "name") words.sort((a, b) => a.localeCompare(b));
  else if (sort === "used") words.sort((a, b) => (uses[b] || 0) - (uses[a] || 0));
  else if (sort === "starred") words.sort((a, b) => Number(starred.has(b)) - Number(starred.has(a)));
  list.replaceChildren(...words.map((word) => {
    const row = el("div", "row word-chip");
    const count = uses[word] || 0;
    if (count) row.title = `Used ${prettyNumber.format(count)} ${count === 1 ? "time" : "times"}`;
    const star = iconButton("star", starred.has(word) ? `Unstar ${word}` : `Star ${word}`, "star_word", { word });
    star.setAttribute("aria-pressed", String(starred.has(word)));
    const actions = el("div", "row-actions");
    actions.append(star, iconButton("trash", `Remove ${word}`, "remove_word", { word }));
    row.append(el("span", "row-text", word), ...(count ? [el("span", "word-uses", prettyNumber.format(count))] : []), actions);
    return row;
  }));
  if (!state.dictionary.length) list.append(empty("book", "Your dictionary is empty", "Add a name or phrase you want Hanasu to recognize."));
}

function resetSnippetForm() {
  editingSnippet = null;
  $("snippet-form").reset();
  $("snippet-text").style.height = "";
  $("save-snippet-label").textContent = "Add snippet";
  $("cancel-snippet").hidden = true;
}

function renderSnippets() {
  if (!changed("snippets", state.snippets)) return;
  const list = $("snippet-list");
  $("snippet-count").textContent = `${state.snippets.length} / 50`;
  list.replaceChildren(...state.snippets.map(({ trigger, expansion, inline, rich }) => {
    const row = el("article", "row");
    const text = el("div", "row-text");
    text.append(el("h3", "", trigger), el("p", "helper", expansion));
    const actions = el("div", "row-actions");
    // Options switch right on the row, so the form stays two fields and a button.
    for (const [flag, label, on, hint] of [["inline", "Inside sentences", inline, "Also expand inside sentences. Use two or more words."], ["rich", "Keep formatting", rich, "Bold, italic, links, and lists where the app supports them."]]) {
      const toggle = el("button", "snippet-flag", label);
      toggle.type = "button";
      toggle.title = hint;
      toggle.setAttribute("aria-pressed", String(on));
      Object.assign(toggle.dataset, { action: "toggle_snippet_flag", trigger, flag });
      actions.append(toggle);
    }
    actions.append(iconButton("pen", `Edit ${trigger}`, "edit_snippet", { trigger }), iconButton("trash", `Delete ${trigger}`, "delete_snippet", { trigger }));
    row.append(text, actions);
    return row;
  }));
  if (!state.snippets.length) list.append(empty("scissors", "No snippets yet", "Try a unique phrase such as “my email.”"));
}

function styleRow(value, name, text) {
  const row = el("label", "style-row");
  const radio = el("input");
  radio.type = "radio";
  radio.name = "style";
  radio.value = value;
  const copy = el("span", "row-text");
  const lock = el("small", "style-lock", "Needs ChatGPT or a cleanup model.");
  lock.hidden = true;
  copy.append(el("strong", "", name), el("small", "", text), lock);
  row.append(radio, copy);
  return row;
}

function renderStyles() {
  const settings = state.settings;
  const endpoint = settings.cleanup_endpoint;
  const canReuse = settings.provider === "custom" && Boolean(settings.custom_endpoint);
  $("reuse-cleanup-row").hidden = !canReuse;
  if (!cleanupDirty && !cleanupPending) {
    $("reuse-cleanup").checked = canReuse && !endpoint && Boolean(settings.custom_endpoint.cleanup_model);
    $("cleanup-url").value = endpoint?.base_url || "";
    $("cleanup-model").value = endpoint?.model || (canReuse ? settings.custom_endpoint.cleanup_model || "" : "");
  }
  const reuse = canReuse && $("reuse-cleanup").checked;
  $("cleanup-url-fields").hidden = reuse;
  $("cleanup-url").disabled = reuse;
  $("cleanup-key").disabled = reuse;
  // ChatGPT can clean up without an endpoint, so only a real connection can be disconnected.
  const ownCleanup = Boolean(endpoint) || (canReuse && Boolean(settings.custom_endpoint.cleanup_model));
  $("disconnect-cleanup").hidden = !ownCleanup;
  $("disconnect-cleanup").disabled = cleanupPending || phase !== "idle";
  $("remove-cleanup-key").hidden = !endpoint || !state.has_cleanup_key || $("cleanup-url").value.trim() !== endpoint.base_url;
  $("cleanup-key").placeholder = $("remove-cleanup-key").hidden ? "" : "Leave blank to keep your saved key";
  if (!cleanupShortcutDirty) {
    if (document.activeElement !== $("cleanup-shortcut")) $("cleanup-shortcut").value = shownShortcut(settings.cleanup_shortcut);
    $("cleanup-regular").checked = settings.clean_regular_dictation;
  }
  $("cleanup-shortcut").disabled = Boolean(state.shortcut_limit);
  $("cleanup-shortcut-hint").textContent = state.shortcut_limit || (settings.cleanup_shortcut && !state.cleanup_shortcut_available
    ? "This shortcut is unavailable. Choose another shortcut."
    : "Press a key combination here. Press Delete to clear the shortcut.");
  showSetting("cleanup-shortcut", !state.shortcut_limit);
  // Someone who transcribes with ChatGPT already has cleanup, so the choice starts closed.
  if (changed("cleanup-details", settings.provider)) $("cleanup-details").open = settings.provider !== "chatgpt" || Boolean(endpoint);
  $("style-explanation").textContent = state.can_clean_up
    ? "The model receives only the transcript text."
    : "Any OpenAI-compatible chat model works.";
  const options = $("style-options");
  // Someone who chose an earlier style keeps it, and sees it, until they pick another.
  const earlier = state.style !== "custom" && !styleText[state.style] ? state.style : null;
  if (changed("styles", settings.cleanup_prompts, earlier)) {
    options.replaceChildren(...Object.entries(styleText).map(([key, text]) => styleRow(key, promptNames[key], text)),
      ...(earlier ? [styleRow(earlier, promptNames[earlier], "An earlier style. It goes away when you choose another.")] : []),
      ...settings.cleanup_prompts.map(({ id, label }) => styleRow(`custom:${id}`, label, "Your prompt.")));
  }
  const chosen = settings.cleanup_prompt != null ? `custom:${settings.cleanup_prompt}` : state.style;
  options.querySelectorAll("input").forEach((radio) => {
    // Only Verbatim works without a text model: the rest rewrite the transcript.
    const locked = !state.can_clean_up && radio.value !== "verbatim";
    radio.checked = radio.value === chosen;
    radio.disabled = phase !== "idle" || locked;
    radio.closest(".style-row").classList.toggle("locked", locked);
    radio.closest(".style-row").querySelector(".style-lock").hidden = !locked;
  });
  if (!editingPrompt) showPrompt(settings.cleanup_prompts.find((prompt) => prompt.id === settings.cleanup_prompt));
  $("strength-fields").hidden = state.style !== "clean" || settings.cleanup_prompt != null;
  $("cleanup-strength").value = settings.cleanup_strength;
  $("cleanup-strength").disabled = phase !== "idle";
  renderTextModels();
  renderModes();
  renderAppStyles();
  renderAssist();
}

const assistShortcuts = [
  ["edit-shortcut", "edit_shortcut", "Select text and say what to change."],
  ["assistant-shortcut", "assistant_shortcut", "Ask a question. The answer is copied."],
  ["transform-shortcut", "transform_shortcut", "Applies the chosen style to selected text."],
];

function renderAssist() {
  const assist = state.settings.assist;
  const choice = $("transform-choice");
  if (changed("transforms", state.assist.transforms, state.settings.cleanup_prompts)) {
    choice.replaceChildren(...state.assist.transforms.map(({ id, label }) => new Option(label, id)),
      ...state.settings.cleanup_prompts.map(({ id, label }) => new Option(label, `custom:${id}`)));
  }
  if (changed("write-in", state.languages)) {
    $("write-in").replaceChildren(new Option("The language I speak", ""), ...state.languages.map(([code, name]) => new Option(name, code)));
  }
  if (!assistDirty) {
    for (const [id, key] of assistShortcuts) if (document.activeElement !== $(id)) $(id).value = shownShortcut(assist[key]);
    choice.value = assist.transform;
    $("assist-context").checked = assist.context;
    $("assist-coding").checked = assist.coding_help;
    $("write-in").value = assist.write_in || "";
  }
  // On Wayland, GNOME holds Rewrite by voice and Ask Hanasu for us. Selected text can't be read there.
  const limited = Boolean(state.shortcut_limit);
  const viaSystem = limited && state.system_shortcut !== null;
  assistShortcuts.forEach(([id, key, text], index) => {
    const transform = id === "transform-shortcut";
    $(id).disabled = limited && (!viaSystem || transform);
    $(`${id}-hint`).textContent = limited ? (viaSystem && !transform ? text : "")
      : (assist[key] && !state.assist.available[index] ? "This shortcut is unavailable. Choose another shortcut." : text);
  });
  for (const id of ["transform-label", "transform-row", "transform-shortcut-hint"]) $(id).hidden = limited;
  choice.disabled = phase !== "idle";
  const need = "Needs a cleanup model.";
  $("assist-hint").textContent = !state.can_clean_up ? need
    : limited && !viaSystem ? state.shortcut_limit : "";
  $("assist-options-hint").textContent = state.can_clean_up ? "" : need;
}

function saveAssist() {
  if (!state || document.activeElement?.matches("[data-shortcut]")) return;
  assistDirty = false;
  send("save_assist", {
    assist: {
      edit_shortcut: savedShortcut("edit-shortcut"),
      transform_shortcut: savedShortcut("transform-shortcut"),
      transform: $("transform-choice").value || "polish",
      assistant_shortcut: savedShortcut("assistant-shortcut"),
      context: $("assist-context").checked,
      coding_help: $("assist-coding").checked,
      write_in: $("write-in").value || null,
    },
  });
}

function styleOptions() {
  return [...Object.keys(styleText).map((key) => new Option(promptNames[key], key)),
    ...state.settings.cleanup_prompts.map(({ id, label }) => new Option(label, `custom:${id}`))];
}

function sendAppStyle(app, value, site = null) {
  const [style, id] = value.split(":");
  send("save_app_style", { app, style, custom_id: id ? Number(id) : null, site });
}

// Windows reports "slack.exe" and X11 reports "slack".
function appLabel(app) {
  const name = app.replace(/\.exe$/, "");
  return name.charAt(0).toUpperCase() + name.slice(1);
}

// Ready-made modes to start from: name, instructions, and output language.
const modeStarts = {
  email: ["Email", "Write it as a clear, friendly email with a greeting and a sign-off. Keep it short.", ""],
  message: ["Message", "Write it as a short, casual chat message with no greeting.", ""],
  prompt: ["AI prompt", "Turn it into a clear prompt for an AI assistant. Put the goal first, then the details as a short list.", ""],
  notes: ["Notes", "Turn it into short bullet points.", ""],
  translate: ["English", "", "en"],
  blank: ["", "", ""],
};
const modeStartNames = { email: "Email", message: "Chat message", prompt: "Prompt for an AI assistant", notes: "Bullet points", translate: "Translate to English", blank: "Blank" };
/** The mode being edited: its id, 0 for a new one, or null when the form is closed. */
let editingMode = null;

function renderModes() {
  const { modes } = state.settings;
  const open = editingMode !== null && state.pro;
  $("modes-title").hidden = $("modes-panel").hidden = Boolean(state.shortcut_limit);
  $("modes-hint").textContent = state.pro && !state.can_clean_up ? "Needs a cleanup model."
    : "Hold a mode’s shortcut and talk. Each one writes your words its own way.";
  $("modes-locked").hidden = state.pro;
  $("mode-new").hidden = !state.pro || open;
  $("mode-form").hidden = !open;
  if (changed("mode-language", state.languages)) {
    $("mode-language").replaceChildren(new Option("The language I speak", ""), ...state.languages.map(([code, name]) => new Option(name, code)));
  }
  const list = $("mode-list");
  list.hidden = !modes.length;
  if (!changed("modes", modes, state.modes_available, state.pro)) return;
  list.replaceChildren(...modes.map((mode) => {
    const row = el("div", "row");
    const text = el("div", "row-text");
    const available = !state.pro || state.modes_available.includes(mode.id);
    text.append(el("h3", "", mode.name), el("p", "helper", available ? shownShortcut(mode.shortcut) : "This shortcut is unavailable. Choose another one."));
    const actions = el("div", "row-actions");
    if (state.pro) actions.append(iconButton("pen", `Edit ${mode.name}`, "edit_mode", { id: mode.id }));
    actions.append(iconButton("trash", `Delete ${mode.name}`, "delete_mode", { id: mode.id }));
    row.append(text, actions);
    return row;
  }));
}

function fillMode([name, instructions, language], shortcut = "") {
  $("mode-name").value = name;
  $("mode-instructions").value = instructions;
  $("mode-language").value = language || "";
  $("mode-shortcut").value = shownShortcut(shortcut);
}

/** Opens the form for a saved mode, or for a new one when `mode` is undefined. */
function openMode(mode) {
  editingMode = mode?.id ?? 0;
  $("mode-start-fields").hidden = Boolean(mode);
  $("mode-start").value = "email";
  fillMode(mode ? [mode.name, mode.instructions, mode.language] : modeStarts.email, mode?.shortcut);
  renderModes();
  $(mode ? "mode-name" : "mode-start").focus();
}

function closeMode() {
  editingMode = null;
  renderModes();
}

function renderAppStyles() {
  const rules = state.settings.app_styles;
  const unlocked = state.pro;
  const supported = !state.shortcut_limit;
  $("app-style-title").hidden = $("app-style-form").hidden = !supported;
  $("app-style-hint").textContent = !unlocked ? "A different style for chat, email, and more."
    : state.can_clean_up ? ""
      : "Needs a cleanup model.";
  $("app-style-locked").hidden = unlocked;
  $("app-style-add").hidden = !unlocked;
  const picker = $("app-style-style");
  const chosen = picker.value;
  picker.replaceChildren(...styleOptions());
  picker.value = chosen;
  if (!picker.value) picker.value = "polish";
  renderOpenApps();
  const list = $("app-style-list");
  list.hidden = !rules.length;
  if (list.contains(document.activeElement) && document.activeElement.matches("select")) return;
  list.replaceChildren(...rules.map(({ app, style, prompt, site }) => {
    const row = el("div", "row");
    const name = site ? `Window title contains “${site}”` : appLabel(app);
    const select = document.createElement("select");
    select.setAttribute("aria-label", `Style for ${name}`);
    select.append(...styleOptions());
    // Earlier styles are no longer offered but still apply.
    if (style !== "custom" && !styleText[style]) select.append(new Option(promptNames[style], style));
    select.value = style === "custom" ? `custom:${prompt}` : style;
    select.disabled = !unlocked || phase !== "idle";
    select.addEventListener("change", () => { select.blur(); sendAppStyle(app, select.value, site ?? null); });
    const text = el("div", "row-text");
    text.append(el("h3", "", name));
    const actions = el("div", "row-actions");
    actions.append(select, iconButton("trash", `Remove the style for ${name}`, "delete_app_style", site ? { app, site } : { app }));
    row.append(text, actions);
    return row;
  }));
}

function renderOpenApps() {
  const used = new Set(state.settings.app_styles.map(({ app }) => app));
  const apps = openApps.filter((app) => !used.has(app));
  const select = $("app-style-app");
  const chosen = select.value;
  select.replaceChildren(new Option(apps.length ? "Choose an open app" : "Open an app to add it here", ""), ...apps.map((app) => new Option(appLabel(app), app)),
    new Option("A website, by window title", "site:"));
  select.value = apps.includes(chosen) || chosen === "site:" ? chosen : "";
  const site = select.value === "site:";
  $("app-style-site").hidden = !site;
  document.querySelector("#app-style-add button").disabled = !select.value || (site && !$("app-style-site").value.trim()) || phase !== "idle";
}

function renderLicense() {
  const license = state.license;
  const names = { pro: "Hanasu Pro", business: "Hanasu for Business" };
  const day = license?.expires && new Date(license.expires * 1000).toLocaleDateString(undefined, { dateStyle: "long" });
  const active = Boolean(license?.active);
  $("license-panel").hidden = !license;
  $("license-plan").textContent = license ? names[license.plan] : "";
  $("license-detail").textContent = !license ? ""
    : !active ? `This license expired on ${day}.`
      : day ? `Active until ${day}. Order ${license.order}.` : `Active. Order ${license.order}.`;
  $("pro-offer").hidden = active;
  $("license-form").hidden = active;
  const { trial } = state;
  const ends = trial && new Date(trial.ends * 1000).toLocaleDateString(undefined, { dateStyle: "long" });
  $("trial-status").hidden = !trial;
  $("trial-status").textContent = !trial ? ""
    : trial.active ? `Your free trial is on until ${ends}.`
      : "Your free trial has ended. Everything you set up is kept.";
  $("start-trial").hidden = Boolean(trial);
  $("buy-pro").className = `button ${trial ? "primary" : "outline"}`;
  document.querySelectorAll("[data-try-pro]").forEach((button) => {
    button.dataset.action = trial ? "open_pro" : "start_trial";
    button.textContent = trial ? "Get Hanasu Pro" : "Try Pro free for 14 days";
  });
  if (state.trial_just_ended && !document.querySelector("dialog[open]")) {
    askConfirmation("Your Pro trial has ended", "Everything you set up is kept, and the free features stay free. Get Hanasu Pro once for $29 to use your modes, app styles, and meeting templates again.",
      "Get Hanasu Pro", () => send("open_pro"), "primary");
    send("trial_end_shown");
  }
}

function showPrompt(prompt, editing = false) {
  promptId = prompt?.id ?? null;
  editingPrompt = editing;
  $("prompt-form").hidden = !prompt && !editing;
  $("prompt-label").value = prompt?.label || "";
  $("prompt-instructions").value = prompt?.instructions || "";
  $("delete-prompt").hidden = promptId === null;
  $("cancel-prompt").hidden = !editing;
  $("prompt-hint").hidden = !editing;
}

function populateDevices(select, items, selected, defaultId) {
  select.replaceChildren(
    new Option("System default", ""),
    ...items.map(({ name, id }) => new Option(id === defaultId ? `${name} (system default)` : name, id)),
  );
  if (selected && ![...select.options].some((option) => option.value === selected)) {
    select.add(new Option("Previously selected device (unavailable)", selected));
  }
  select.value = selected;
}

function renderChannels(selected = $("input-channel").value) {
  const { microphones, default_channels } = state.audio_devices;
  const id = $("microphone").value;
  const count = id ? microphones.find((device) => device.id === id)?.channels || 0 : default_channels;
  const select = $("input-channel");
  select.replaceChildren(new Option("Average all channels", ""), ...Array.from({ length: count }, (_, index) => new Option(`Channel ${index + 1}`, index + 1)));
  if (selected && Number(selected) <= count) select.value = selected;
  showSetting("input-channel", count > 1);
}

function selectedLanguages() {
  return [...$("language-options").querySelectorAll("input:checked")].map((input) => input.value);
}

function showSetting(id, visible) {
  $(id).closest(".setting-row").hidden = !visible;
}

// Settings that can't take effect right now are hidden. Their saved values stay.
function syncSettingsControls() {
  $("behavior-hint").textContent = shortcutText[$("shortcut-behavior").value][2];
  const languages = selectedLanguages();
  $("selected-languages").textContent = languages.length
    ? state.languages.filter(([code]) => languages.includes(code)).map(([, name]) => name).join(", ")
    : "Automatic detection";
  $("language-options").querySelectorAll("input").forEach((input) => { input.disabled = !input.checked && languages.length >= 5; });
  const shortcuts = !state.shortcut_limit;
  const feedback = $("audio-feedback").checked;
  $("start-hidden").disabled = !state.can_show_tray || !$("show-tray").checked;
  $("preview-sound").disabled = phase !== "idle";
  const system = state.system_shortcut;
  $("shortcut").hidden = !shortcuts;
  showSetting("shortcut", system === null);
  showSetting("system-shortcut", system !== null);
  $("system-shortcut-help").textContent = system
    ? "Press once to start, again to stop. Then paste."
    : "For example Ctrl + Alt + D. Works in any app.";
  if (document.activeElement !== $("system-shortcut")) $("system-shortcut").value = shownShortcut(system || "");
  $("languages-group").hidden = state.settings.provider === "chatgpt";
  showSetting("shortcut-behavior", shortcuts);
  showSetting("cancel-shortcut", shortcuts);
  showSetting("auto-paste", shortcuts);
  showSetting("paste-shortcut", shortcuts && $("auto-paste").checked);
  showSetting("output-device", feedback);
  showSetting("feedback-volume", feedback);
  showSetting("show-tray", state.can_show_tray);
  showSetting("start-hidden", !$("start-hidden").disabled);
  showSetting("show-overlay", state.can_float);
  showSetting("overlay-position", state.can_float && $("show-overlay").checked);
  showSetting("recording-days", $("save-recordings").checked || state.history.some((entry) => entry.has_recording));
  $("volume-label").textContent = `${$("feedback-volume").value}%`;
}

function renderSettings() {
  const editing = settingsDirty || settingsPending;
  const settings = state.settings;
  const { dictation, advanced } = settings;
  const { microphones, outputs } = state.audio_devices;
  populateDevices($("microphone"), microphones, editing ? $("microphone").value : settings.microphone || "", state.audio_devices.default_microphone);
  $("mouse-button-row").hidden = !state.can_use_mouse_button;
  populateDevices($("output-device"), outputs, editing ? $("output-device").value : dictation.output_device || "");
  renderChannels(editing ? $("input-channel").value : String(dictation.channel || ""));
  $("shortcut").placeholder = state.default_shortcut;
  $("shortcut-help").textContent = state.shortcut_limit || "Hold Ctrl, Alt, Shift, or Win (one or more) and press one other key, such as Ctrl + Shift + Space.";
  const options = $("language-options");
  if (!options.children.length) {
    for (const [code, name] of state.languages) {
      const label = el("label");
      const input = el("input");
      input.type = "checkbox";
      input.value = code;
      label.append(input, el("span", "", name));
      options.append(label);
    }
  }
  if (!editing) {
    if (document.activeElement !== $("shortcut")) $("shortcut").value = shownShortcut(settings.shortcut);
    $("shortcut-behavior").value = dictation.behavior;
    $("mouse-button").value = dictation.mouse_button || "";
    if (document.activeElement !== $("cancel-shortcut")) $("cancel-shortcut").value = shownShortcut(dictation.cancel_shortcut);
    options.querySelectorAll("input").forEach((input) => { input.checked = dictation.languages.includes(input.value); });
    $("audio-feedback").checked = dictation.audio_feedback;
    $("mute-while-recording").checked = dictation.mute_while_recording;
    $("feedback-volume").value = dictation.feedback_volume;
    $("live-preview").checked = dictation.live_preview;
    $("auto-paste").checked = settings.auto_paste;
    $("save-history").checked = settings.save_history;
    $("save-recordings").checked = settings.save_recordings;
    $("show-overlay").checked = settings.show_overlay;
    $("start-hidden").checked = settings.start_hidden;
    $("launch-at-login").checked = advanced.launch_at_login;
    $("show-tray").checked = advanced.show_tray;
    $("overlay-position").value = advanced.overlay_at_top ? "top" : "bottom";
    $("paste-shortcut").value = advanced.paste_shortcut;
    $("paste-in-terminals").checked = advanced.paste_in_terminals;
    $("trailing-space").checked = advanced.trailing_space;
    $("history-limit").value = advanced.history_limit;
    $("recording-days").value = advanced.recording_days ?? "";
  }
  syncSettingsControls();
}

function formatSize(bytes) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}

function selectedLocalModel() {
  return state.local_models.find((model) => model.id === state.settings.local_model);
}

function modelRow(model, chosen, group = "local-model") {
  const row = el("div", "row model-row");
  const label = el("label", "model-choice");
  const radio = el("input");
  radio.type = "radio";
  radio.name = group;
  radio.value = model.id;
  radio.checked = model.id === chosen;
  radio.disabled = !model.installed;
  const text = el("span", "row-text");
  const title = el("span", "model-title");
  title.append(el("strong", "", model.name));
  const languages = !model.languages.length ? "Many languages" : model.languages.length === 1 ? languageName(model.languages[0]) : `${model.languages.length} languages`;
  if (group === "text-model" ? model.recommended : model.id === recommendedModel()) title.append(el("span", "model-badge", "Recommended"));
  else if (group !== "text-model" && model.id === accurateModel()?.id) title.append(el("span", "model-badge", "More accurate"));
  const meta = `${formatSize(model.size)} · ${languages}`;
  // Downloaded: one line. To download: name over what it's good at, size by the button.
  text.append(title);
  if (model.installed) {
    row.classList.add("compact");
    title.append(el("span", "helper", model.engine === "tinyasr" ? `${meta}, each downloaded on first use` : meta));
  } else if (model.description) text.append(el("span", "helper model-description", model.description));
  label.append(radio, text);
  const actions = el("div", "row-actions");
  const download = state.model_download;
  if (download?.id === model.id) {
    const progress = el("span", "helper model-progress", `${Math.floor(download.received * 100 / download.size)}%`);
    progress.id = `model-progress-${model.id}`;
    const cancel = el("button", "button quiet", "Cancel");
    cancel.type = "button";
    cancel.dataset.action = "cancel_model_download";
    actions.append(progress, cancel);
  } else if (model.installed) {
    actions.append(iconButton("trash", `Delete ${model.name}`, "delete_model", { model: model.id }));
  } else {
    actions.append(el("span", "helper model-size", meta));
    const button = el("button", "button outline", "Download");
    button.type = "button";
    button.dataset.action = "download_model";
    button.dataset.model = model.id;
    button.disabled = Boolean(download);
    actions.append(button);
  }
  row.dataset.search = [model.name, model.description, ...model.languages.map(languageName)].join(" ").toLocaleLowerCase();
  row.append(label, actions);
  return row;
}

function systemLanguage() {
  const code = navigator.language.split("-")[0].toLowerCase();
  return { nb: "no", nn: "no", tl: "fil", iw: "he", in: "id" }[code] || code;
}

// Picked while setting up, and saved with the download. Empty means any language.
let setupLanguage = null;

// Languages that tinyasr took for another one in most of our recordings, or that we had none of.
const hardToHear = new Set(["ba", "ku", "ky", "my", "or", "pa", "si", "sq", "tk", "tt"]);

// The language to dictate in, or "" to detect it.
function speechLanguage() {
  const system = systemLanguage();
  const heard = state.local_models.some((model) => model.engine === "tinyasr" && model.languages.includes(system));
  return setupLanguage ?? state.settings.dictation.languages[0] ?? (heard && !hardToHear.has(system) ? "" : system);
}

function spokenLanguages() {
  const chosen = state.settings.dictation.languages;
  return setupLanguage === null && chosen.length ? chosen : [speechLanguage() || systemLanguage()];
}

const covers = (model) => !model.languages.length || spokenLanguages().every((code) => model.languages.includes(code));

// Languages where a bigger model makes clearly fewer mistakes than tinyasr, by tinyasr's own benchmark.
const biggerIsBetter = new Set(["de", "en", "es", "fr", "it", "ja", "nl", "pt", "ru", "uk"]);

// The best bigger model for the languages the user speaks.
// The catalog marks most models recommended, so that flag only narrows the field.
function biggerModel() {
  const models = state.local_models.filter((model) => model.recommended);
  const english = spokenLanguages().every((code) => code === "en") && models.find((model) => model.id === "parakeet-unified-en-0.6b");
  return english || models.find((model) => covers(model) && model.size < 1e9) || models.find(covers) || findModel("whisper-large-v3-turbo");
}

// One model to recommend, for the languages the user speaks (or the system's, when set to automatic):
// the small one that is ready in seconds, or a bigger one when it doesn't know them all.
function recommendedModel() {
  return (state.local_models.find((model) => model.engine === "tinyasr" && covers(model)) || biggerModel())?.id;
}

function accurateModel() {
  return spokenLanguages().every((code) => biggerIsBetter.has(code)) ? biggerModel() : undefined;
}

function languageName(code) {
  return state.languages.find(([value]) => value === code)?.[1] || new Intl.DisplayNames(["en"], { type: "language" }).of(code);
}

let autoPickedModel = null;
function renderLocalModels() {
  const checked = document.querySelector('input[name="local-model"]:checked')?.value;
  let chosen = (providerDirty || providerPending) && checked ? checked : state.settings.local_model;
  // Nothing usable chosen yet: preselect a downloaded model, the recommended one first.
  if (!state.local_models.some((model) => model.id === chosen && model.installed)) {
    const installed = state.local_models.filter((model) => model.installed);
    chosen = (installed.find((model) => model.id === recommendedModel()) || installed[0])?.id || chosen;
    if ($("provider").value === "local" && chosen && chosen !== autoPickedModel && !providerPending) {
      autoPickedModel = chosen;
      providerDirty = true;
      queueMicrotask(saveProvider);
    }
  }
  if (!changed("models", state.local_models, state.model_download?.id, spokenLanguages())) {
    document.querySelectorAll('input[name="local-model"]').forEach((radio) => { radio.checked = radio.value === chosen; });
    return;
  }
  const pick = recommendedModel();
  const accurate = accurateModel()?.id;
  const recommended = state.local_models.filter((model) => model.id === pick || model.id === accurate || model.installed);
  recommended.sort((a, b) => Number(b.id === pick) - Number(a.id === pick) || Number(b.installed) - Number(a.installed));
  // Models for the user's languages first, then smaller (faster) before bigger.
  const others = state.local_models.filter((model) => !recommended.includes(model))
    .sort((a, b) => Number(covers(b)) - Number(covers(a)) || Number(b.recommended) - Number(a.recommended) || a.size - b.size);
  $("local-models").replaceChildren(...recommended.map((model) => modelRow(model, chosen)));
  $("local-models-more").replaceChildren(...others.map((model) => modelRow(model, chosen)));
  $("local-more-label").textContent = `More models (${others.length})`;
  $("local-more").hidden = others.length === 0;
  if ($("model-search").value) $("model-search").dispatchEvent(new Event("input"));
}

function findModel(id) {
  return state.local_models.find((model) => model.id === id) || state.text_models.find((model) => model.id === id);
}

function cleanupEngine() {
  const { cleanup_engine: engine, provider, cleanup_endpoint: endpoint } = state.settings;
  if (engine === "chatgpt" || (engine === "on_device" && state.text_models.length > 0)) return engine;
  // Without an endpoint, transcribing with ChatGPT also cleans up with it.
  return provider === "chatgpt" && !endpoint && !cleanupEndpointChosen ? "chatgpt" : "endpoint";
}

function renderCleanupChatgpt(shown) {
  $("cleanup-chatgpt").hidden = !shown;
  if (!shown) return;
  const { status, message } = state.chatgpt;
  const step = chatgptSetup[status];
  const signedIn = status === "signed_in";
  $("cleanup-chatgpt-status").textContent = state.chatgpt_code ? "Enter this code on the OpenAI page. It works for 15 minutes."
    : signedIn ? `Connected${state.chatgpt_account?.email ? ` as ${state.chatgpt_account.email}` : ""}.`
      : step.description || message;
  const button = $("cleanup-chatgpt-action");
  // Signing out also stops transcription there, so that stays in Settings.
  button.hidden = signedIn ? state.settings.provider === "chatgpt" : !step.action;
  button.dataset.action = signedIn ? "logout_chatgpt" : step.action || "";
  button.textContent = signedIn ? "Sign out" : step.button || "";
  button.disabled = phase !== "idle";
}

function renderTextModels() {
  const available = state.text_models.length > 0;
  const engine = cleanupEngine();
  const onDevice = engine === "on_device";
  $("cleanup-engine").options[0].disabled = !available;
  if (document.activeElement !== $("cleanup-engine")) $("cleanup-engine").value = engine;
  $("cleanup-engine").disabled = phase !== "idle";
  $("text-model-fields").hidden = !onDevice;
  $("cleanup-form").hidden = engine !== "endpoint";
  renderCleanupChatgpt(engine === "chatgpt");
  const model = state.text_models.find((item) => item.id === state.settings.text_model);
  $("cleanup-engine-hint").textContent = !available
    ? "This processor can’t run cleanup models. Use ChatGPT or an online model instead."
    : !onDevice ? "If cleanup fails, the original text is kept."
    : !model ? "Download a model, then select it. Private and offline."
      : !model.installed ? `Download ${model.name} again to use it, or choose another model.`
        : `Using ${model.name}. Private and offline.`;
  if (!onDevice || !changed("text-models", state.text_models, state.model_download?.id, state.settings.text_model)) return;
  $("text-models").replaceChildren(...state.text_models.map((item) => modelRow(item, state.settings.text_model, "text-model")));
}

function providerStatus() {
  if (state.settings.provider === "local") {
    const model = selectedLocalModel();
    if (!model) return { label: "Choose a model" };
    if (!model.installed) return { label: "Download the model" };
    return { label: "Ready to dictate", ready: true };
  }
  if (state.settings.provider === "chatgpt") {
    return { ...chatgptSetup[state.chatgpt.status], error: state.chatgpt.message };
  }
  if (!state.settings.custom_endpoint) return { label: "Set up endpoint" };
  if (state.custom_key_error) return { label: "Key unavailable", error: state.custom_key_error };
  if (state.has_key) return { label: "Key saved", ready: true };
  return { label: "URL saved", ready: true };
}

// What is left to do before dictating, for Home and the welcome screens. Null when nothing is.
function setupStep() {
  if (providerStatus().ready || state.settings.provider === "custom") return null;
  if (state.settings.provider === "chatgpt") return { ...chatgptSetup[state.chatgpt.status], status: state.chatgpt.status };
  const download = state.model_download;
  const downloading = download && state.local_models.find((model) => model.id === download.id);
  if (downloading) return {
    status: "downloading", title: "Downloading your speech model…", description: "You can dictate as soon as it’s done.",
    action: "cancel_model_download", button: "Cancel", icon: "close", progress: `${Math.floor(download.received * 100 / download.size)}%`,
  };
  const model = (!setupLanguage && selectedLocalModel()) || findModel(recommendedModel());
  return {
    status: "download", title: "Download a speech model", description: "It turns your voice into text on this computer. Your audio stays here, and you don’t need an account.",
    action: "download_model", model: model.id, button: `Download (${formatSize(model.size)})`, icon: "download",
  };
}

function downloadModel(id) {
  const model = findModel(id);
  const tiny = model?.engine === "tinyasr";
  const language = speechLanguage();
  const save = setupLanguage !== null || (tiny && language && !state.settings.dictation.languages.length);
  const known = !language || (state.languages.some(([code]) => code === language) && (!model?.languages.length || model.languages.includes(language)));
  send("download_model", { id, ...(save && known && { language }), ...(tiny && { expected: systemLanguage() }) });
}

// Naming the language is surer than detecting it, so offer that before the first download.
function renderSpeechLanguage(step) {
  const language = speechLanguage();
  document.querySelectorAll("[data-speech-language]").forEach((label) => {
    label.hidden = step?.status !== "download" || state.settings.dictation.languages.length > 1;
    const select = label.querySelector("select");
    if (!select.options.length) select.append(new Option("any language", ""), ...state.languages.map(([code, name]) => new Option(name, code)));
    if (![...select.options].some((option) => option.value === language)) select.prepend(new Option(languageName(language), language));
    select.value = language;
  });
}

function renderSetup() {
  document.querySelectorAll("[data-sign-in-code]").forEach((node) => {
    node.textContent = state.chatgpt_code || "";
    node.hidden = !state.chatgpt_code;
  });
  $("chatgpt-code-help").hidden = !state.chatgpt_code;
  if (state.settings.dictation.languages.includes(setupLanguage)) setupLanguage = null;
  const step = setupStep();
  if (setupLanguage === "" && step?.status !== "download") setupLanguage = null;
  renderSpeechLanguage(step);
  const setup = Boolean(step);
  const panel = $("provider-setup");
  const primary = $("setup-action");
  const actionWasFocused = document.activeElement === primary;
  panel.hidden = !setup;
  $("dictation-hero").hidden = setup;
  $("first-dictation-hint").hidden = state.settings.provider === "custom" || setup || state.history.length > 0 || !$("dictation-preview").hidden;
  document.querySelector(".metrics").hidden = state.metrics.words === 0;
  $("recent-dictations").hidden = setup && state.history.length === 0;
    if (!setup) {
    if (currentView === "home" && (actionWasFocused || focusAfterChatgptSetup)) $("try-button").focus({ preventScroll: true });
    focusAfterChatgptSetup = false;
    return;
  }

  const { status, title } = step;
  const description = state.chatgpt_code
    ? "Enter this code on the OpenAI page that opened in your browser. It works for 15 minutes. If the page says codes are turned off, turn on device code sign-in in ChatGPT under Settings → Security."
    : step.description || state.chatgpt.message;
  if ($("setup-title").textContent !== title) $("setup-title").textContent = title;
  if ($("setup-description").textContent !== description) $("setup-description").textContent = description;
  $("setup-progress").hidden = !step.progress;
  $("setup-progress").textContent = step.progress || "";
  primary.dataset.model = step.model || "";
  primary.hidden = !step.action;
  const action = step.action || "";
  if (panel.dataset.state !== status || primary.dataset.action !== action) {
    primary.dataset.action = action;
    drawIcon($("setup-action-icon"), step.icon || "refresh");
  }
  $("setup-action-text").textContent = step.button || "";
  panel.dataset.state = status;
  const waiting = status === "signing_in" || status === "downloading";
  primary.classList.toggle("primary", !waiting);
  primary.classList.toggle("quiet", waiting);
  if (currentView === "home" && actionWasFocused && primary.hidden) {
    focusAfterChatgptSetup = true;
    $("content").focus({ preventScroll: true });
  } else if (currentView === "home" && !primary.hidden && focusAfterChatgptSetup && document.activeElement === $("content")) {
    primary.focus({ preventScroll: true });
    focusAfterChatgptSetup = false;
  }
}

function showProviderMessage(text = "", failed = false) {
  const message = $("provider-message");
  message.hidden = !text;
  if (message.textContent !== text) message.textContent = text;
  message.dataset.failed = String(failed);
}

function showCleanupMessage(text = "", failed = false) {
  const message = $("cleanup-message");
  message.hidden = !text;
  message.textContent = text;
  message.dataset.failed = String(failed);
}

// Text fields report a change when they lose focus or on Enter, and that saves them.
// A change made during a dictation or another save waits in the queue.
function submitCleanup(disconnect = false) {
  if (!state || (!cleanupDirty && !disconnect)) return;
  if (cleanupPending || phase !== "idle") {
    cleanupQueued = true;
    return;
  }
  const reuse = !disconnect && !$("reuse-cleanup-row").hidden && $("reuse-cleanup").checked;
  if (!disconnect && (!$("cleanup-model").value.trim() || (!reuse && !$("cleanup-url").value.trim()))) {
    showCleanupMessage(reuse ? "Enter a cleanup model to finish." : "Enter the API base URL and cleanup model to finish.");
    return;
  }
  cleanupPending = true;
  cleanupDirty = false;
  showCleanupMessage();
  sentCleanupKey = reuse || disconnect ? "" : $("cleanup-key").value;
  send("save_cleanup", {
    base_url: reuse || disconnect ? "" : $("cleanup-url").value,
    model: disconnect ? "" : $("cleanup-model").value,
    key: sentCleanupKey,
    use_transcription_endpoint: reuse,
  });
  renderStyles();
}

function saveCleanupShortcut() {
  if (!state || !cleanupShortcutDirty || phase !== "idle") return;
  cleanupShortcutDirty = false;
  send("save_cleanup_shortcut", { shortcut: savedShortcut("cleanup-shortcut"), apply_to_regular: $("cleanup-regular").checked });
}

function savePrompt() {
  if (!state || !editingPrompt) return;
  const label = $("prompt-label").value;
  const instructions = $("prompt-instructions").value;
  const complete = Boolean(label.trim() && instructions.trim());
  $("prompt-hint").hidden = complete;
  if (!complete) return;
  promptQueued = phase !== "idle";
  if (!promptQueued) send("save_prompt", { id: promptId, label, instructions });
}

function saveProvider() {
  if (!state || !providerDirty) return;
  if (providerPending || phase !== "idle" || ["checking", "signing_out"].includes(state.chatgpt.status)) {
    providerQueued = true;
    return;
  }
  const provider = $("provider").value;
  let update = { provider };
  if (provider === "custom") {
    update = { provider, url: $("endpoint-url").value, model: $("transcription-model").value };
    if (!update.url.trim() || !update.model.trim()) {
      showProviderMessage("Enter the transcription URL and model to finish.");
      return;
    }
  } else if (provider === "local") {
    update.model = document.querySelector('input[name="local-model"]:checked:not(:disabled)')?.value;
    if (!update.model) {
      showProviderMessage("Download a model, then select it.");
      return;
    }
  }
  if (provider === state.settings.provider && (provider === "chatgpt" || (provider === "local" && update.model === state.settings.local_model))) {
    providerDirty = false;
    renderProvider();
    return;
  }
  providerPending = true;
  providerDirty = false;
  showProviderMessage();
  sentProviderKey = provider === "custom" ? $("endpoint-key").value : "";
  send("save_provider", { update, key: sentProviderKey });
  renderProvider();
}

function saveQueued() {
  if (phase !== "idle") return;
  if (providerQueued) { providerQueued = false; saveProvider(); }
  if (cleanupQueued) { cleanupQueued = false; submitCleanup(); }
  if (promptQueued) savePrompt();
  if (!document.activeElement?.matches("[data-shortcut]")) saveCleanupShortcut();
}

function renderProvider() {
  const settings = state.settings;
  const endpoint = settings.custom_endpoint;
  if (!providerDirty && !providerPending) {
    $("provider").value = settings.provider;
    $("endpoint-url").value = endpoint?.url || "";
    $("transcription-model").value = endpoint?.model || "gpt-4o-transcribe";
  }
  const chatgpt = $("provider").value === "chatgpt";
  const local = $("provider").value === "local";
  const checking = ["checking", "signing_out"].includes(state.chatgpt.status);
  const chatgptBusy = checking || state.chatgpt.status === "signing_in";
  const busy = phase !== "idle";
  const sameEndpoint = settings.provider === "custom" && $("endpoint-url").value.trim() === endpoint?.url;
  $("provider").disabled = checking;
  document.querySelectorAll("[data-provider]").forEach((tab) => {
    tab.setAttribute("aria-checked", String(tab.dataset.provider === $("provider").value));
    tab.disabled = checking;
  });
  $("custom-fields").hidden = chatgpt || local;
  $("chatgpt-fields").hidden = !chatgpt;
  $("local-fields").hidden = !local;
  if (local) renderLocalModels();
  for (const id of ["endpoint-url", "transcription-model", "endpoint-key"]) {
    $(id).disabled = chatgpt || local;
  }
  $("remove-key").hidden = !sameEndpoint || (!state.has_key && !state.custom_key_error);
  $("remove-key").disabled = providerPending || busy;
  const savedChatgpt = chatgpt && settings.provider === "chatgpt";
  const step = chatgptSetup[state.chatgpt.status];
  const chatgptButton = $("provider-chatgpt-action");
  const showAction = savedChatgpt && step.action && step.action !== "check_chatgpt";
  chatgptButton.hidden = !showAction;
  chatgptButton.disabled = providerDirty || providerPending || busy;
  chatgptButton.dataset.action = step.action || "";
  chatgptButton.textContent = step.button || "";
  $("check-chatgpt").hidden = !savedChatgpt || ["signing_in", "signing_out", "signed_in"].includes(state.chatgpt.status);
  $("check-chatgpt").disabled = providerDirty || chatgptBusy || providerPending || busy;
  const signedIn = savedChatgpt && state.chatgpt.status === "signed_in";
  $("chatgpt-hint").hidden = signedIn;
  $("logout-chatgpt-row").hidden = !signedIn;
  $("logout-chatgpt").disabled = providerDirty || providerPending || chatgptBusy || busy;
  $("key-hint").textContent = sameEndpoint && state.has_key
    ? `A key is saved in ${state.key_store}. Leave this blank to keep it.`
    : `Hanasu uses ${state.key_store} to store keys for the exact transcription URL.`;

  const status = providerStatus();
  const account = state.chatgpt_account;
  const offline = settings.provider === "local" && status.ready;
  $("profile-name").textContent = offline ? "Offline" : account?.name || { chatgpt: "ChatGPT", local: "On-device" }[settings.provider] || "Custom endpoint";
  $("profile-email").textContent = offline ? "" : account?.email || status.label;
  $("profile-email").hidden = offline;
  const profile = $("profile-button");
  const waiting = settings.provider === "chatgpt" && ["unchecked", "checking", "signing_in", "signing_out"].includes(state.chatgpt.status);
  document.querySelector(".sidebar-footer").dataset.connection = status.ready ? "ready" : waiting ? "waiting" : "action";
  profile.title = [$("profile-name").textContent, account?.email].filter(Boolean).join(" · ");
  const profileLabel = `${profile.title} · ${status.label}`;
  if (profile.getAttribute("aria-label") !== profileLabel) profile.setAttribute("aria-label", profileLabel);
  const tag = $("provider-status");
  const label = providerPending ? "Saving…" : providerDirty ? "Not finished" : status.label;
  tag.hidden = Boolean(status.ready) && !providerDirty && !providerPending;
  if (tag.textContent !== label) tag.textContent = label;
}

function updateActionDisabled() {
  const { checking, installing, available, can_install } = state.updates;
  return checking || installing || Boolean(available && (!can_install || phase !== "idle"));
}

function renderAbout() {
  const { color_theme: theme, show_whats_new } = state.settings;
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  $("app-version").textContent = `v${state.version}`;
  $("app-theme").value = theme;
  $("app-theme").disabled = false;
  $("show-whats-new").checked = show_whats_new;
  $("show-whats-new").disabled = false;
  const updates = state.updates;
  const updateButton = $("app-update-action");
  $("automatic-update-row").hidden = !updates?.supported;
  $("app-update-row").hidden = !updates?.supported;
  if (updates?.supported) {
    $("automatic-update-checks").checked = state.settings.check_updates_automatically;
    $("app-update-status").textContent = updates.message || (updates.available ? `${updates.available} is available. ${updateSteps()}` : "Get new versions without leaving Hanasu.");
    updateButton.textContent = !updates.available ? "Check for updates" : isMac ? "Download update" : "Install update";
    updateButton.dataset.action = updates.available ? "install_update" : "check_for_updates";
    updateButton.disabled = updateActionDisabled();
  }
  $("app-data-path").textContent = state.data_dir;
  $("app-log-path").textContent = state.log_dir;
  if (!updateShown && state.update_from !== null && !document.hidden) {
    updateShown = true;
    $("update-title").textContent = `What’s new in Hanasu ${state.version}`;
    $("update-description").textContent = state.update_from
      ? `Updated from ${state.update_from} to ${state.version}.`
      : `You’re now running Hanasu ${state.version}.`;
    $("update-items").replaceChildren(...state.release_notes.map((text) => el("li", "", text)));
    $("update-items").hidden = !state.release_notes.length;
    $("update-dialog").showModal();
  }
  renderOffer();
}

function updateSteps() {
  if (isMac) return "Your browser downloads it. Then quit Hanasu and drag the new one into Applications.";
  return `Hanasu downloads and installs it, then restarts.${state.platform === "Linux" ? " Ubuntu asks for your password." : ""}`;
}

// The popup for a new version. It waits for other dialogs, and closing it means not now.
function renderOffer() {
  const dialog = $("offer-dialog");
  const { offer, available, installing, message } = state.updates || {};
  if (!dialog.open) {
    if (!offer || offeredUpdate === available || document.hidden || state.welcome || document.querySelector("dialog[open]")) return;
    offeredUpdate = available;
    dialog.showModal();
  } else if (!offer) {
    dialog.close();
    return;
  }
  $("offer-title").textContent = `Hanasu ${available.replace(/^v/, "")} is out`;
  $("offer-description").textContent = message || `You have ${state.version}. ${updateSteps()} Your settings and history are kept.`;
  $("offer-install").textContent = installing ? "Updating…" : message ? "Try again" : isMac ? "Download" : "Update now";
  $("offer-install").disabled = updateActionDisabled();
  $("offer-skip").hidden = installing;
}

function renderState(next) {
  state = next;
  $("library-error").hidden = !state.library_error;
  $("library-error").textContent = state.library_error || "";
  const system = state.system_shortcut;
  $("hero-shortcut").hidden = !state.shortcut_available && !system;
  $("hero-manual").hidden = state.shortcut_available || Boolean(system);
  $("hero-manual").textContent = state.shortcut_limit ? "Record here and paste the transcript from your clipboard." : "Record here or choose an available shortcut in Settings.";
  $("shortcut-link").hidden = Boolean(state.shortcut_limit) && system === null;
  $("shortcut-link").dataset.scroll = system === null ? "shortcut" : "system-shortcut";
  $("shortcut-link").firstChild.textContent = system === "" ? "Set a shortcut " : "Change shortcut ";
  $("hotkey-label").textContent = shownShortcut(system || state.settings.shortcut).replaceAll("+", " + ");
  const [prefix, suffix] = system ? ["Press", " in any app. Press it again to stop, then paste."] : shortcutText[state.settings.dictation.behavior];
  $("shortcut-prefix").textContent = prefix;
  $("shortcut-suffix").textContent = suffix;
  $("words").textContent = prettyNumber.format(state.metrics.words);
  $("speed").textContent = state.metrics.words_per_minute ? prettyNumber.format(state.metrics.words_per_minute) : "—";
  const minutes = state.metrics.saved_minutes;
  $("saved").textContent = minutes >= 60 ? `${(minutes / 60).toFixed(1)} hr` : minutes > 0 && minutes < 1 ? "<1 min" : `${Math.floor(minutes)} min`;
  const recent = $("recent-list");
  const recentChanged = changed("recent", state.history.slice(0, 3), state.settings.save_history, new Date().toDateString());
  if (recentChanged) recent.replaceChildren(...state.history.slice(0, 3).map(recentRow));
  if (recentChanged && !state.history.length) {
    recent.append(state.settings.save_history
      ? empty("wave", "Your dictations will appear here", "Try the microphone above, or use your shortcut in another app.")
      : empty("history", "History is turned off", "You can turn it back on in Settings."));
  }
  $("clear-history").disabled = !state.history.length;
  const { save_history, save_recordings } = state.settings;
  $("history-description").textContent = !save_history ? "History is off. Turn it on in Settings → Advanced."
    : save_recordings ? "Text and audio, saved on this computer." : "";
  $("open-recordings").hidden = !(save_history && save_recordings) && !state.history.some((entry) => entry.has_recording);
  const query = $("history-search").value;
  if (query.trim()) send("search_history", { query });
  else renderHistory(state.history, "");
  renderUnfinished();
  renderDictionary();
  renderSnippets();
  renderStyles();
  renderSettings();
  renderProvider();
  renderAbout();
  renderLicense();
  if (!providerDirty && !providerPending) {
    const error = providerStatus().error;
    showProviderMessage(error, Boolean(error));
  }
  updateRecordButton();
  renderSetup();
  window.renderWords?.();
  saveQueued();
}


function updateRecordButton() {
  const button = $("try-button");
  const checking = state?.settings.provider === "chatgpt" && state.chatgpt.status === "checking";
  button.disabled = !state || phase === "processing" || phase === "opening" || (phase === "recording" && !canStopRecording) || (phase === "idle" && checking);
  const labels = { idle: "Try dictation", opening: "Opening microphone…", recording: "Stop recording", processing: "Transcribing…" };
  $("try-label").textContent = phase === "idle" && state && !providerStatus().ready
    ? checking ? "Checking sign-in…" : "Set up dictation"
    : labels[phase];
  drawIcon(button.querySelector("[data-icon]"), phase === "recording" ? "stop" : "mic");
  document.querySelector(".hero").dataset.phase = phase;
  document.querySelector(".hero").dataset.ready = String(Boolean(state && providerStatus().ready));
  $("cancel-recording").hidden = phase !== "recording" && phase !== "opening";
  document.querySelector('[data-action="transcribe_file"]').disabled = !state || phase !== "idle";
}

function updatePhase({ state: nextPhase, text, can_stop = true }) {
  if (nextPhase === "recording" && phase !== "recording") startSignal();
  if (nextPhase !== "recording" && phase === "recording") stopSignal();
  phase = nextPhase;
  $("record-clock").hidden = phase !== "recording";
  if (phase === "opening") $("dictation-preview").hidden = true;
  canStopRecording = can_stop;
  if (state) {
    renderProvider();
    renderStyles();
    renderUnfinished();
    syncSettingsControls();
    if (state.updates?.supported) $("app-update-action").disabled = $("offer-install").disabled = updateActionDisabled();
  }
  updateRecordButton();
  const message = $("record-message");
  const homeVisible = currentView === "home" && !$("dictation-hero").hidden;
  const showOnHome = Boolean(text) && text !== $("try-label").textContent && (phase !== "idle" || homeVisible);
  message.hidden = !showOnHome;
  message.textContent = showOnHome ? text : "";
  const needsHelp = showOnHome && phase === "idle" && !/^(Copied|Pasted|Recording cancelled|Transcript saved)/.test(text);
  $("help-microphone").hidden = !needsHelp;
  $("help-provider").hidden = !needsHelp || text.startsWith("No text");
  clearTimeout(recordMessageTimer);
  if (phase === "idle") {
    saveSettings();
    saveQueued();
    if (text && !homeVisible) showToast(text, !/^(Copied|Pasted|No text|Recording cancelled|Transcript saved)/.test(text));
    if (!needsHelp) recordMessageTimer = setTimeout(() => { message.hidden = true; }, 4600);
  }
  $("history-status").hidden = phase === "idle" || !text;
  $("history-status").textContent = text;
}

function showEntry(entry) {
  currentEntry = entry;
  const words = `${prettyNumber.format(entry.words)} ${entry.words === 1 ? "word" : "words"}`;
  const length = entry.audio_ms >= 1000 ? `${Math.round(entry.audio_ms / 1000)} sec` : "Under a second";
  $("entry-title").textContent = dateText(entry);
  $("entry-meta").replaceChildren(...[words, length, promptNames[entry.style]].filter(Boolean).map((text) => el("span", "entry-tag", text)));
  $("entry-text").value = entry.text;
  // The app drops messages over 16 KB, so a very long dictation stays read-only.
  const size = new TextEncoder().encode(JSON.stringify(entry.text)).length;
  $("entry-text").readOnly = size > 14000;
  // A character takes up to three bytes.
  $("entry-text").maxLength = entry.text.length + Math.max(0, Math.floor((16000 - size) / 3));
  if (!$("entry-dialog").open) $("entry-dialog").showModal();
  fitEntryText();
}

function fitEntryText() {
  const field = $("entry-text");
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight + 2}px`;
}

let entryEcho = null;
let entrySaveTimer = 0;

function saveEntry() {
  clearTimeout(entrySaveTimer);
  const text = $("entry-text").value.trim();
  if (!currentEntry || !text || text === currentEntry.text.trim()) return;
  currentEntry.text = text;
  entryEcho = currentEntry.id;
  send("edit_entry", { id: currentEntry.id, text });
}

function askConfirmation(title, description, buttonLabel, action, kind = "danger") {
  if ($("confirm-dialog").open) return;
  confirmAction = action;
  $("confirm-title").textContent = title;
  $("confirm-description").textContent = description;
  $("confirm-action").textContent = buttonLabel;
  $("confirm-action").className = `button ${kind}`;
  $("confirm-cancel").textContent = kind === "danger" ? "Cancel" : "Not now";
  $("confirm-dialog").returnValue = "cancel";
  $("confirm-dialog").showModal();
}

function handleAction(button) {
  const { action, id, word, trigger, app } = button.dataset;
  switch (action) {
    case "record":
      if (phase === "idle" && !providerStatus().ready) {
        showView("settings");
        $("provider").focus();
      }
      else send("toggle_recording");
      break;
    case "read_entry": send("read_entry", { id: Number(id) }); break;
    case "download_model": downloadModel(button.dataset.model); break;
    case "cancel_model_download": send("cancel_model_download"); break;
    case "delete_model": {
      const model = findModel(button.dataset.model);
      if (model) askConfirmation(`Delete ${model.name}?`, `This frees ${formatSize(model.size)}. Other apps that use the same Hugging Face model cache${state.local_models.includes(model) ? ", such as Handy," : ""} lose their copy too.`, "Delete model", () => send("delete_model", { id: model.id }));
      break;
    }
    case "copy": send("copy", { id: Number(id) }); break;
    case "play_recording":
    case "retranscribe":
    case "transcribe_unfinished": send(action, { id: Number(id) }); break;
    case "delete_unfinished":
      askConfirmation("Delete this recording?", "Its audio will be removed from this device without being transcribed.", "Delete recording", () => send(action, { id: Number(id) }));
      break;
    case "delete_entry":
      askConfirmation("Delete this dictation?", "Its transcript and any saved recording will be removed from this device.", "Delete dictation", () => send(action, { id: Number(id) }));
      break;
    case "close_entry": $("entry-dialog").close(); break;
    case "copy_open_entry":
      saveEntry();
      if (currentEntry) send("copy", { id: currentEntry.id });
      // The "Copied" message shows on the page behind.
      $("entry-dialog").close();
      break;
    case "delete_open_entry": {
      if (!currentEntry) break;
      const entryId = currentEntry.id;
      askConfirmation("Delete this dictation?", "Its transcript and any saved recording will be removed from this device.", "Delete dictation", () => {
        send("delete_entry", { id: entryId });
        currentEntry = null; // Closing must not save an edit to a deleted entry.
        $("entry-dialog").close();
      });
      break;
    }
    case "clear_history":
      askConfirmation("Clear dictation history?", "All transcripts and saved recordings will be removed from this device.", "Clear history", () => send("clear_history"));
      break;
    case "remove_key": {
      const endpoint = state.settings.custom_endpoint.url;
      askConfirmation("Remove the saved API key?", "Hanasu will stop using this key for the saved transcription URL.", "Remove key", () => send("remove_key", { endpoint }));
      break;
    }
    case "remove_word": send("remove_word", { word }); break;
    case "edit_snippet": {
      const snippet = state.snippets.find((item) => item.trigger === trigger);
      if (!snippet) break;
      editingSnippet = snippet.trigger;
      $("snippet-trigger").value = snippet.trigger;
      $("snippet-text").value = snippet.expansion;
      $("snippet-text").dispatchEvent(new Event("input"));
      $("snippet-inline").checked = snippet.inline;
      $("snippet-rich").checked = snippet.rich;
      $("save-snippet-label").textContent = "Update snippet";
      $("cancel-snippet").hidden = false;
      $("snippet-trigger").focus();
      break;
    }
    case "delete_snippet":
      askConfirmation("Delete this snippet?", `Hanasu will stop expanding “${trigger}.”`, "Delete snippet", () => send("delete_snippet", { trigger }));
      break;
    case "cancel_snippet": resetSnippetForm(); break;
    case "toggle_snippet_flag": {
      const snippet = state.snippets.find((item) => item.trigger === trigger);
      if (snippet) send("save_snippet", { previous: snippet.trigger, snippet: { ...snippet, [button.dataset.flag]: !snippet[button.dataset.flag] } });
      break;
    }
    case "window_minimize": send("window", { action: "minimize" }); break;
    case "window_maximize": send("window", { action: "toggle_maximize" }); break;
    case "window_close": send("window", { action: "close" }); break;
    case "new_prompt":
      showPrompt(null, true);
      renderStyles();
      $("prompt-label").focus();
      break;
    case "cancel_prompt":
      editingPrompt = false;
      renderStyles();
      $("style-options").querySelector("input:checked")?.focus();
      break;
    case "delete_prompt": {
      const selectedId = promptId;
      askConfirmation("Delete this prompt?", "The saved instructions will be removed.", "Delete prompt", () => send(action, { id: selectedId }));
      break;
    }
    case "remove_cleanup_key":
      askConfirmation("Remove the saved cleanup API key?", "Hanasu will stop using this key for the cleanup endpoint.", "Remove key", () => send(action));
      break;
    case "logout_chatgpt":
      askConfirmation("Sign out of ChatGPT?", "Hanasu will forget this ChatGPT sign-in. Sign in again to use ChatGPT.", "Sign out", () => send(action));
      break;
    case "disconnect_cleanup":
      askConfirmation("Disconnect the cleanup endpoint?", "Your prompts will stay saved. Dictation will use the original transcript.", "Disconnect", () => submitCleanup(true));
      break;
    case "remove_license":
      askConfirmation("Remove this license?", "Pro features stop working on this computer. You can enter the key again later.", "Remove license", () => send(action));
      break;
    case "start_trial": send(action); break;
    case "new_mode": openMode(); break;
    case "edit_mode": openMode(state.settings.modes.find((mode) => mode.id === Number(id))); break;
    case "cancel_mode": closeMode(); break;
    case "delete_mode":
      askConfirmation("Delete this mode?", "Its shortcut stops working.", "Delete mode", () => {
        if (editingMode === Number(id)) closeMode();
        send(action, { id: Number(id) });
      });
      break;
    case "delete_app_style": send(action, { app, site: button.dataset.site ?? null }); break;
    case "close_answer": $("assistant-answer").hidden = true; break;
    case "enter_license":
      showView("pro", false);
      $("license-key").focus();
      break;
    case "dismiss_update": $("update-dialog").close(); break;
    case "close_offer": $("offer-dialog").close(); break;
    case "skip_update": send("skip_update"); break;
    case "preview_sound": send(action, { output_device: $("output-device").value || null, volume: Number($("feedback-volume").value) }); break;
    case "refresh_microphones": send("refresh_microphones"); break;
    case "check_chatgpt":
    case "check_for_updates":
    case "install_update":
    case "sign_in_chatgpt":
    case "open_source":
    case "open_releases":
    case "open_license":
    case "open_issues":
    case "open_pro":
    case "open_app_data":
    case "open_logs":
    case "open_recordings":
    case "transcribe_file":
    case "cancel_recording":
    case "quit":
    case "cancel_chatgpt_sign_in": send(action); break;
  }
}

document.querySelectorAll("[data-icon]").forEach((node) => drawIcon(node, node.dataset.icon));

// Dictionary shows one of its three lists at a time.
document.querySelectorAll(".tabs").forEach((tabs) => tabs.addEventListener("click", (event) => {
  const tab = event.target.closest("[data-tab]");
  if (!tab) return;
  tabs.querySelectorAll("[data-tab]").forEach((item) => item.setAttribute("aria-selected", String(item === tab)));
  tabs.parentElement.querySelectorAll("[data-panel]").forEach((panel) => { panel.hidden = panel.dataset.panel !== tab.dataset.tab; });
}));

// WebKitGTK shows a <select> list as a system window that can run off the app and ignores its theme,
// so every list opens inside the page instead.
const selectMenu = el("div", "select-menu");
selectMenu.popover = "auto";
selectMenu.setAttribute("role", "listbox");
let menuSelect = null;
let menuClosedAt = 0;
selectMenu.addEventListener("toggle", (event) => { if (event.newState === "closed") menuClosedAt = performance.now(); });

function openSelectMenu(select) {
  menuSelect = select;
  selectMenu.replaceChildren(...[...select.options].filter((option) => !option.hidden).map((option) => {
    const item = el("button", "select-option", option.text);
    item.type = "button";
    item.setAttribute("role", "option");
    item.disabled = option.disabled;
    item.dataset.value = option.value;
    item.setAttribute("aria-selected", String(option.selected));
    return item;
  }));
  // A modal dialog makes the rest of the page inert, so the list goes inside it.
  (select.closest("dialog") || document.body).append(selectMenu);
  const box = select.getBoundingClientRect();
  const below = innerHeight - box.bottom - 8;
  const above = box.top - 8;
  const down = below >= 200 || below >= above;
  Object.assign(selectMenu.style, {
    minWidth: `${box.width}px`,
    maxHeight: `${Math.max(120, down ? below : above)}px`,
    top: down ? `${box.bottom + 4}px` : "auto",
    bottom: down ? "auto" : `${innerHeight - box.top + 4}px`,
    left: `${box.left}px`,
  });
  selectMenu.showPopover();
  selectMenu.style.left = `${Math.max(8, Math.min(box.left, innerWidth - selectMenu.offsetWidth - 8))}px`;
  const current = selectMenu.querySelector('[aria-selected="true"]') || selectMenu.querySelector("button:not(:disabled)");
  current?.focus();
  current?.scrollIntoView({ block: "nearest" });
}

function chooseSelectOption(item) {
  const select = menuSelect;
  selectMenu.hidePopover();
  select.focus();
  if (!item || item.disabled || select.value === item.dataset.value) return;
  select.value = item.dataset.value;
  select.dispatchEvent(new Event("input", { bubbles: true }));
  select.dispatchEvent(new Event("change", { bubbles: true }));
}

const listSelect = (event) => {
  const select = event.target.closest?.("select");
  return select && !select.disabled && !select.multiple && event.button === 0 ? select : null;
};
// Stopping mousedown keeps the system list closed. The list opens on click, after the button is
// released, because a release outside an open popover would close it again.
document.addEventListener("mousedown", (event) => {
  const select = listSelect(event);
  if (!select) return;
  event.preventDefault();
  select.focus();
}, true);
document.addEventListener("click", (event) => {
  const select = listSelect(event);
  if (!select) return;
  // A click on the open field closes the list rather than opening it again.
  if (menuSelect === select && performance.now() - menuClosedAt < 400) return;
  openSelectMenu(select);
}, true);
document.addEventListener("keydown", (event) => {
  const select = event.target;
  if (!(select instanceof HTMLSelectElement) || select.disabled || select.multiple) return;
  if ([" ", "Enter", "ArrowDown", "ArrowUp"].includes(event.key)) {
    event.preventDefault();
    openSelectMenu(select);
  }
});
selectMenu.addEventListener("click", (event) => {
  const item = event.target.closest(".select-option");
  if (item) chooseSelectOption(item);
});
selectMenu.addEventListener("keydown", (event) => {
  const items = [...selectMenu.querySelectorAll("button:not(:disabled)")];
  const index = items.indexOf(document.activeElement);
  const next = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: items.length - 1 }[event.key];
  if (next !== undefined) {
    event.preventDefault();
    items[Math.max(0, Math.min(items.length - 1, next))]?.focus();
  } else if (event.key === "Tab") {
    event.preventDefault();
    selectMenu.hidePopover();
    menuSelect.focus();
  }
});
for (const target of [window, $("content")]) {
  target.addEventListener(target === window ? "resize" : "scroll", () => {
    if (selectMenu.matches(":popover-open")) selectMenu.hidePopover();
  });
}
// Popups open focused on themselves, so no button shows a focus ring until Tab is pressed.
document.querySelectorAll("dialog").forEach((dialog) => { dialog.tabIndex = -1; });
const showModal = HTMLDialogElement.prototype.showModal;
HTMLDialogElement.prototype.showModal = function () { showModal.call(this); this.focus(); };
document.querySelectorAll("[data-shortcut]").forEach((field) => {
  let saved;
  let capturedKey;
  let held = 0;
  const keyName = (code) => code.replace(/^(Key(?=[A-Z]$)|Digit(?=[0-9]$))/, "");
  const kind = field.dataset.shortcut;

  const commit = () => {
    saved = field.value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.blur();
    field.dispatchEvent(new Event("change", { bubbles: true }));
  };
  field.addEventListener("focus", () => {
    saved = field.value;
    capturedKey = undefined;
    held = 0;
    send("capture_shortcut", { active: true });
  });
  field.addEventListener("blur", () => {
    field.value = saved;
    send("capture_shortcut", { active: false });
    queueMicrotask(saveSettings);
  });
  window.addEventListener("blur", () => {
    if (document.activeElement === field) field.blur();
  });
  field.addEventListener("keydown", (event) => {
    const { code, key, ctrlKey, altKey, shiftKey, metaKey } = event;
    const modifiers = [ctrlKey && "Ctrl", altKey && altName, shiftKey && "Shift", metaKey && superName].filter(Boolean);
    if (key === "Tab" && !ctrlKey && !altKey && !metaKey) return;
    event.preventDefault();
    if (event.repeat || event.isComposing) return;
    if (key === "Escape" && !modifiers.length && kind !== "cancel") {
      field.blur();
      return;
    }
    if (/^(Control|Alt|Shift|Meta)(Left|Right)$/.test(code)) {
      // Keys count in any order until one is released, so Ctrl+Space then Shift works.
      held = modifiers.length;
      if (!capturedKey || field.value) field.value = [...modifiers, capturedKey && keyName(capturedKey)].filter(Boolean).join("+");
      return;
    }
    if (capturedKey) {
      showToast(`A shortcut can use Ctrl, ${altName}, Shift, and ${superName} with only one other key.`, true);
      return;
    }
    if (!modifiers.length && (key === "Delete" || key === "Backspace") && kind) {
      field.value = "";
    } else if (code && code !== "Unidentified" && (modifiers.length || (key === "Escape" && kind === "cancel"))) {
      field.value = [...modifiers, keyName(code)].join("+");
    } else {
      return;
    }
    capturedKey = code;
  });
  field.addEventListener("keyup", (event) => {
    if (!capturedKey) {
      // Ctrl+Win alone arrives from windows_hook.rs as "captured" once it's released.
      if (superName === "Win" && field.value === "Ctrl+Win") {
        held = 0;
        return;
      }
      if (held > 1) showToast("Add a letter, number, Space, or function key to that combination.", true);
      held = 0;
      field.value = saved;
      return;
    }
    event.preventDefault();
    commit();
  });
  // Windows never shows these keys to the page; see windows_hook.rs.
  field.addEventListener("captured", ({ detail }) => {
    field.value = [detail.ctrl && "Ctrl", detail.alt && "Alt", detail.shift && "Shift", superName, keyName(detail.key)].filter(Boolean).join("+");
    commit();
  });
});
navLinks.forEach((button) => {
  const name = button.textContent.trim();
  button.setAttribute("aria-label", name);
  button.title = name;
});

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled) return;
  const view = button.dataset.view || button.dataset.go;
  if (view && view !== currentView) focusAfterChatgptSetup = false;
  if (view && (currentView !== view || button.dataset.go)) showView(view);
  if (button.dataset.scroll) $(button.dataset.scroll).scrollIntoView({ block: "center" });
  if (button.dataset.action) handleAction(button);
});

$("history-search").addEventListener("input", () => {
  clearTimeout(searchTimer);
  const query = $("history-search").value;
  if (!query.trim()) renderHistory(state?.history || [], "");
  else searchTimer = setTimeout(() => send("search_history", { query }), 130);
});

$("dictionary-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("add_word", { word: $("dictionary-word").value });
});
$("snippet-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("save_snippet", { previous: editingSnippet, snippet: { trigger: $("snippet-trigger").value, expansion: $("snippet-text").value, inline: $("snippet-inline").checked, rich: $("snippet-rich").checked } });
});
// Filtering the language list is not a setting: keep it away from the form's save handlers.
for (const type of ["input", "change"]) $("language-search").addEventListener(type, (event) => event.stopPropagation());
$("language-search").addEventListener("input", () => {
  const query = $("language-search").value.trim().toLocaleLowerCase();
  $("language-options").querySelectorAll("label").forEach((label) => { label.hidden = Boolean(query) && !label.textContent.toLocaleLowerCase().includes(query); });
});
document.querySelector(".language-picker").addEventListener("toggle", (event) => {
  if (event.target.open) $("language-search").focus();
  else { $("language-search").value = ""; $("language-options").querySelectorAll("label").forEach((label) => { label.hidden = false; }); }
});
document.addEventListener("click", (event) => {
  const picker = document.querySelector(".language-picker");
  if (picker.open && !picker.contains(event.target)) picker.open = false;
});
// Searching models is not a provider change: keep it away from the form's handlers.
for (const type of ["input", "change"]) $("model-search").addEventListener(type, (event) => event.stopPropagation());
$("model-search").addEventListener("keydown", (event) => { if (event.key === "Enter") event.preventDefault(); });
$("model-search").addEventListener("input", () => {
  const words = $("model-search").value.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  $("local-models-more").querySelectorAll(".model-row").forEach((row) => { row.hidden = !words.every((word) => row.dataset.search.includes(word)); });
});
$("settings-form").addEventListener("input", (event) => {
  if (!state) return;
  if (event.target.id === "microphone") renderChannels("");
  if (event.target.id === "show-tray" && !event.target.checked) $("start-hidden").checked = false;
  syncSettingsControls();
});
// The system stores this shortcut, so it is not part of the saved settings.
$("system-shortcut").addEventListener("change", (event) => {
  event.stopPropagation();
  send("set_system_shortcut", { shortcut: savedShortcut("system-shortcut") });
});
// Styles holds the settings that shape the finished text. They save with the rest.
for (const id of ["settings-form", "output-form"]) {
  $(id).addEventListener("submit", (event) => event.preventDefault());
  $(id).addEventListener("change", () => {
    settingsDirty = true;
    syncSettingsControls();
    saveSettings();
  });
}

function saveSettings() {
  if (!state || !settingsDirty || settingsPending || phase !== "idle"
      || document.activeElement?.matches("[data-shortcut]")) return;
  settingsPending = true;
  settingsDirty = false;
  $("settings-status").textContent = "Saving changes…";
  send("save_settings", {
    shortcut: savedShortcut("shortcut"),
    microphone: $("microphone").value || null,
    auto_paste: $("auto-paste").checked,
    save_history: $("save-history").checked,
    save_recordings: $("save-recordings").checked,
    show_overlay: $("show-overlay").checked,
    start_hidden: !$("start-hidden").disabled && $("start-hidden").checked,
    dictation: {
      behavior: $("shortcut-behavior").value,
      cancel_shortcut: savedShortcut("cancel-shortcut"),
      languages: selectedLanguages(),
      channel: Number($("input-channel").value) || null,
      mute_while_recording: $("mute-while-recording").checked,
      audio_feedback: $("audio-feedback").checked,
      output_device: $("output-device").value || null,
      feedback_volume: Number($("feedback-volume").value),
      mouse_button: $("mouse-button").value || null,
      live_preview: $("live-preview").checked,
    },
    advanced: {
      launch_at_login: $("launch-at-login").checked,
      show_tray: $("show-tray").checked,
      overlay_at_top: $("overlay-position").value === "top",
      paste_shortcut: $("paste-shortcut").value,
      paste_in_terminals: $("paste-in-terminals").checked,
      trailing_space: $("trailing-space").checked,
      history_limit: Number($("history-limit").value),
      recording_days: Number($("recording-days").value) || null,
    },
  });
}
document.querySelectorAll("[data-provider]").forEach((tab) => tab.addEventListener("click", () => {
  if ($("provider").value === tab.dataset.provider) return;
  $("provider").value = tab.dataset.provider;
  $("provider").dispatchEvent(new Event("input", { bubbles: true }));
  $("provider").dispatchEvent(new Event("change", { bubbles: true }));
}));
$("provider-form").addEventListener("input", (event) => {
  if (!state) return;
  providerDirty = true;
  if (event.target.id === "provider") $("endpoint-key").value = "";
  showProviderMessage();
  renderProvider();
});
$("provider-form").addEventListener("change", saveProvider);
$("provider-form").addEventListener("submit", (event) => event.preventDefault());

$("cleanup-form").addEventListener("input", (event) => {
  if (!state) return;
  cleanupDirty = true;
  if (event.target.id === "reuse-cleanup") $("cleanup-key").value = "";
  showCleanupMessage();
  renderStyles();
});
$("cleanup-form").addEventListener("change", () => submitCleanup());
$("cleanup-form").addEventListener("submit", (event) => event.preventDefault());
$("cleanup-shortcut-form").addEventListener("input", () => { cleanupShortcutDirty = true; });
$("cleanup-shortcut-form").addEventListener("change", saveCleanupShortcut);
$("cleanup-shortcut-form").addEventListener("submit", (event) => event.preventDefault());
$("style-options").addEventListener("change", (event) => {
  const [style, id] = event.target.value.split(":");
  send("select_prompt", { style, custom_id: id ? Number(id) : null });
});
$("cleanup-engine").addEventListener("change", () => {
  cleanupEndpointChosen = $("cleanup-engine").value === "endpoint";
  send("save_cleanup_engine", { engine: $("cleanup-engine").value });
});
$("cleanup-strength").addEventListener("change", () => send("save_cleanup_strength", { strength: $("cleanup-strength").value }));
$("text-models").addEventListener("change", (event) => {
  if (event.target.name === "text-model") send("select_text_model", { id: event.target.value });
});
$("app-style-app").addEventListener("change", renderOpenApps);
$("app-style-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const app = $("app-style-app").value;
  if (app === "site:") sendAppStyle("", $("app-style-style").value, $("app-style-site").value);
  else if (app) sendAppStyle(app, $("app-style-style").value);
});
$("app-style-site").addEventListener("input", renderOpenApps);
for (const id of ["assist-form", "assist-options-form"]) {
  $(id).addEventListener("input", () => { assistDirty = true; });
  $(id).addEventListener("change", saveAssist);
  $(id).addEventListener("submit", (event) => event.preventDefault());
}
$("mode-start").replaceChildren(...Object.entries(modeStartNames).map(([key, name]) => new Option(name, key)));
$("mode-start").addEventListener("change", () => fillMode(modeStarts[$("mode-start").value], savedShortcut("mode-shortcut")));
$("mode-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("save_mode", {
    mode: {
      id: editingMode,
      name: $("mode-name").value,
      shortcut: savedShortcut("mode-shortcut"),
      instructions: $("mode-instructions").value,
      language: $("mode-language").value || null,
    },
  });
});
$("license-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("activate_license", { key: $("license-key").value });
});
$("prompt-form").addEventListener("input", () => { editingPrompt = true; });
$("prompt-form").addEventListener("change", savePrompt);
$("prompt-form").addEventListener("submit", (event) => event.preventDefault());
for (const id of ["app-theme", "show-whats-new"]) {
  $(id).addEventListener("change", () => {
    send("save_appearance", { theme: $("app-theme").value, show_whats_new: $("show-whats-new").checked });
  });
}
window.addEventListener("focus", () => { if (currentView === "styles") send("list_apps"); });
document.addEventListener("visibilitychange", () => { if (state && !document.hidden) renderAbout(); });
$("automatic-update-checks").addEventListener("change", (event) => {
  send("set_automatic_update_checks", { enabled: event.target.checked });
});
// Press, not click: selecting text and letting go outside must not close the popup.
document.querySelectorAll("dialog").forEach((dialog) => dialog.addEventListener("pointerdown", (event) => {
  const box = dialog.getBoundingClientRect();
  const inside = event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
  if (event.target === dialog && !inside) dialog.close();
}));
$("update-dialog").addEventListener("close", () => send("dismiss_update"));
$("confirm-dialog").addEventListener("close", () => {
  if ($("confirm-dialog").returnValue === "confirm") confirmAction?.();
  confirmAction = null;
});
$("entry-text").addEventListener("input", () => {
  fitEntryText();
  // Saving on a pause lets correction suggestions appear while the dictation is open.
  clearTimeout(entrySaveTimer);
  entrySaveTimer = setTimeout(saveEntry, 1200);
});
$("entry-dialog").addEventListener("close", () => {
  saveEntry();
  currentEntry = null;
});

document.querySelectorAll("[data-speech-language] select").forEach((select) => select.addEventListener("change", () => {
  setupLanguage = select.value;
  renderSetup();
  renderWelcome();
}));

// Onboarding on a fresh install: welcome, speech model (or sign-in), plan, shortcut.
let welcomeStep = 0;
let welcomeShown = false;
let welcomeWasReady = null;
const welcomeSteps = [...document.querySelectorAll(".welcome-step")];

let welcomePlan = "free";
let welcomeNext = () => {};

function renderWelcome() {
  if (!state) return;
  if (state.welcome && !welcomeShown && !$("update-dialog").open) {
    welcomeShown = true;
    $("welcome-dialog").showModal();
  }
  if (!$("welcome-dialog").open) return;
  const status = providerStatus();
  // Finishing the setup step moves on to the plans.
  if (welcomeStep === 1 && status.ready && welcomeWasReady === false) welcomeStep = 2;
  welcomeWasReady = Boolean(status.ready);
  const last = welcomeSteps.length - 1;
  welcomeSteps.forEach((step, index) => { step.hidden = index !== welcomeStep; });
  document.querySelectorAll(".welcome-dots i").forEach((dot, index) => dot.toggleAttribute("data-on", index === welcomeStep));
  $("welcome-back").hidden = welcomeStep === 0;
  // Setup can't be skipped.
  $("welcome-skip").hidden = !status.ready || welcomeStep === last;
  const advance = () => { welcomeStep += 1; renderWelcome(); };
  const chatgpt = state.settings.provider === "chatgpt";
  const local = state.settings.provider === "local";
  const step = setupStep();
  const name = chatgpt && (state.chatgpt_account?.name || state.chatgpt_account?.email);
  $("welcome-setup-eyebrow").textContent = "You can switch any time in Settings.";
  $("welcome-sign-title").textContent = status.ready ? local ? "You’re ready." : "You’re in." : "Choose how your speech becomes text.";
  $("welcome-providers").hidden = Boolean(status.ready);
  document.querySelectorAll("[data-welcome-provider]").forEach((card) => {
    card.setAttribute("aria-checked", String(card.dataset.welcomeProvider === state.settings.provider));
    card.disabled = providerPending || ["checking", "signing_out"].includes(state.chatgpt.status);
  });
  const connect = $("welcome-connect-text");
  if (status.ready && name) connect.replaceChildren("Signed in as ", el("strong", "", name), ".");
  else if (local) connect.textContent = status.ready ? "Hanasu turns speech into text on this computer."
    : step.progress ? `Downloading… ${step.progress}. You can carry on while it finishes.`
      : "";
  else connect.textContent = status.ready ? "Your transcription service is ready."
    : chatgpt ? step?.status === "sign_in_required" ? "" : status.error || step?.description || "" : "Finish setting up your transcription service in Settings.";
  connect.hidden = !connect.textContent;
  document.querySelectorAll("[data-plan]").forEach((plan) => plan.setAttribute("aria-checked", String(plan.dataset.plan === welcomePlan)));
  let label = "Continue";
  welcomeNext = advance;
  if (welcomeStep === 0) label = "Get started";
  else if (welcomeStep === 1 && step?.status === "download") {
    label = step.button;
    welcomeNext = () => downloadModel(step.model);
  } else if (welcomeStep === 1 && !status.ready && step?.status !== "downloading") {
    label = chatgpt && status.action ? status.button : "Open Settings";
    welcomeNext = () => {
      if (chatgpt && status.action) send(status.action);
      else { $("welcome-dialog").close(); showView("settings"); }
    };
  } else if (welcomeStep === 2 && welcomePlan === "pro") {
    label = state.pro ? "Continue" : "Start free trial";
    welcomeNext = () => { if (!state.pro) send("start_trial"); advance(); };
  } else if (welcomeStep === last) {
    label = "Start dictating";
    welcomeNext = () => $("welcome-dialog").close();
  }
  $("welcome-next").textContent = label;
  const system = state.system_shortcut;
  const key = system || state.settings.shortcut;
  $("welcome-shortcut").parentElement.hidden = !key || (Boolean(state.shortcut_limit) && !system);
  $("welcome-login").hidden = !state.settings.advanced.launch_at_login;
  $("welcome-change-shortcut").hidden = Boolean(state.shortcut_limit) && system === null;
  $("welcome-shortcut").textContent = shownShortcut(key || "").replaceAll("+", " + ");
  $("welcome-shortcut-text").textContent = state.shortcut_limit && !system
    ? "Shortcuts don’t work in this desktop session. Record from Home, then paste."
    : system ? "Press it in any app to start, and again to stop."
    : shortcutText[state.settings.dictation.behavior][2];
}

$("welcome-next").addEventListener("click", () => welcomeNext());
$("welcome-back").addEventListener("click", () => { welcomeStep = Math.max(0, welcomeStep - 1); renderWelcome(); });
$("welcome-skip").addEventListener("click", () => $("welcome-dialog").close());
document.querySelectorAll("[data-plan]").forEach((plan) => plan.addEventListener("click", () => { welcomePlan = plan.dataset.plan; renderWelcome(); }));
document.querySelectorAll("[data-welcome-provider]").forEach((card) => card.addEventListener("click", () => {
  const provider = card.dataset.welcomeProvider;
  if (providerPending || provider === state.settings.provider) return;
  providerPending = true;
  send("save_provider", { update: provider === "local" ? { provider, model: selectedLocalModel()?.id || recommendedModel() } : { provider }, key: "" });
  renderWelcome();
}));
// Leaving for another page or a license key ends onboarding there.
$("welcome-dialog").addEventListener("click", (event) => {
  if (event.target.closest('[data-go], [data-action="enter_license"]')) $("welcome-dialog").close();
});
$("welcome-dialog").addEventListener("close", () => {
  send("dismiss_welcome");
  // An update found during setup waited for it to finish.
  state.welcome = false;
  renderOffer();
});
// Esc can't skip setup.
$("welcome-dialog").addEventListener("cancel", (event) => { if (!providerStatus().ready) event.preventDefault(); });

window.hanasuReceive = ({ type, data }) => {
  switch (type) {
    case "state":
      renderState(data);
      renderWelcome();
      break;
    case "dictation_preview":
      $("dictation-preview-text").textContent = data;
      // With history on, the transcript is already the first recent dictation.
      $("dictation-preview").hidden = state.settings.save_history;
      $("first-dictation-hint").hidden = true;
      break;
    case "phase": updatePhase(data); break;
    case "level":
      level = data;
      peak = Math.max(peak, level);
      break;
    case "model_progress": {
      if (state?.model_download) state.model_download.received = data.received;
      const progress = $(`model-progress-${data.id}`);
      if (state?.model_download && progress) progress.textContent = `${Math.floor(data.received * 100 / state.model_download.size)}%`;
      if (state) {
        renderSetup();
        renderWelcome();
      }
      break;
    }
    case "entry":
      // The app sends a saved edit back; keep what is being typed and keep a closed dialog closed.
      if (data.id === entryEcho && (!$("entry-dialog").open || currentEntry?.id === data.id)) {
        if ($("entry-dialog").open) currentEntry = data;
        break;
      }
      showEntry(data);
      break;
    case "shortcut_captured":
      if (document.activeElement?.matches("[data-shortcut]")) document.activeElement.dispatchEvent(new CustomEvent("captured", { detail: data }));
      break;
    case "history_results":
      if (data.query === $("history-search").value) renderHistory(data.rows, data.query);
      break;
    case "open_apps":
      openApps = data;
      if (state) renderOpenApps();
      break;
    case "playback":
      playback = data.playing ? data : null;
      document.querySelectorAll(`.recording-controls:has(input[data-recording="${data.id}"])`).forEach((controls) => updatePlaybackControls(controls, data));
      break;
    case "provider_saved": {
      providerPending = false;
      if (data.error) providerDirty = true;
      else if ($("endpoint-key").value === sentProviderKey) $("endpoint-key").value = "";
      sentProviderKey = "";
      renderProvider();
      const error = data.error || providerStatus().error;
      showProviderMessage(error, Boolean(error));
      if (!data.error) showToast("Transcription settings saved.");
      saveQueued();
      break;
    }
    case "cleanup_saved":
      cleanupPending = false;
      if (data.error) cleanupDirty = true;
      else if ($("cleanup-key").value === sentCleanupKey) $("cleanup-key").value = "";
      sentCleanupKey = "";
      renderStyles();
      showCleanupMessage(data.error || "Cleanup settings saved.", Boolean(data.error));
      saveQueued();
      break;
    case "settings_saved":
      settingsPending = false;
      if (data.busy) settingsDirty = true;
      if (data.error && currentView !== "settings") showToast(data.error, true);
      $("settings-status").textContent = data.error || (data.busy ? "Changes will save after dictation." : "Changes saved.");
      renderSettings();
      if (!data.busy) saveSettings();
      break;
    case "assistant_answer":
      $("assistant-question").textContent = data.question || "";
      $("assistant-answer-text").textContent = data.answer;
      $("assistant-answer").hidden = false;
      showView("home");
      break;
    case "notice":
      if (data.text === "App style saved.") $("app-style-site").value = "";
      if (data.text === "Dictionary hint added.") $("dictionary-form").reset();
      if (data.text === "Mode saved.") closeMode();
      if (data.text === "Snippet saved.") resetSnippetForm();
      if (data.text.startsWith("License activated.")) $("license-form").reset();
      // A rejected shortcut goes back to the saved one.
      if (data.failed && state) renderStyles();
      if (["Prompt saved.", "Prompt deleted.", "Style changed."].includes(data.text)) {
        editingPrompt = false;
        renderStyles();
      }
      showToast(data.text, data.failed);
      break;
  }
};

// Windows draws no title bar of its own; see window_action() in dashboard.rs.
if (navigator.userAgent.includes("Windows")) {
  document.documentElement.dataset.titlebar = "";
  $("titlebar").addEventListener("mousedown", (event) => {
    if (event.button !== 0 || event.target.closest("button")) return;
    event.preventDefault();
    document.activeElement?.blur();
    const action = event.target.id === "titlebar-resize" ? "resize_top" : event.detail === 2 ? "toggle_maximize" : "drag";
    send("window", { action });
  });
}

if (isMac) {
  const [paste, plain, insert] = $("paste-shortcut").options;
  paste.textContent = "Cmd+V";
  plain.textContent = "Cmd+Shift+V";
  insert.hidden = true;
}

updateRecordButton();
send("ready");

// The snippet text box grows with what's typed, from one line.
$("snippet-text").addEventListener("input", (event) => {
  event.target.style.height = "";
  event.target.style.height = `${Math.min(event.target.scrollHeight, 160)}px`;
});
