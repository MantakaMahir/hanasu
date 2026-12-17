"use strict";

const icons = {
  wave: '<path d="M3 10v4m4-7v10m5-14v18m5-13v8m4-6v4"/>',
  home: '<path d="m3 10 9-7 9 7v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 21v-7h6v7"/>',
  history: '<path d="M3 11a9 9 0 1 1 2.7 6.5M3 4v7h7m2-4v5l3 2"/>',
  book: '<path d="M12 5c-3-2-6-2-9-1v15c3-1 6-1 9 1 3-2 6-2 9-1V4c-3-1-6-1-9 1zm0 0v15M6 8h3m-3 4h3m6-4h3m-3 4h3"/>',
  scissors: '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="m8 8 13 13M8 16l5-5m3-3 5-5"/>',
  pen: '<path d="m16 3 5 5-12 12-6 1 1-6zm-2 2 5 5M4 15l5 5"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M20 10l1-2-2-2-2 1-2-1-1-3h-4L9 6 7 7 5 6 3 8l1 2v4l-1 2 2 2 2-1 2 1 1 3h4l1-3 2-1 2 1 2-2-1-2z"/>',
  minimize: '<path d="M5 12h14"/>',
  maximize: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  arrow: '<path d="M4 12h15m-6-6 6 6-6 6"/>',
  mic: '<rect x="9" y="3" width="6" height="12" rx="3"/><path d="M5 11v1a7 7 0 0 0 14 0v-1m-7 8v3m-3 0h6"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
  text: '<path d="M5 4h14M12 4v16m-4 0h8M5 4v4m14-4v4"/>',
  speed: '<path d="M4 18a9 9 0 1 1 16 0M12 12l4-4M5 18h14"/><circle cx="12" cy="12" r="1"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  trash: '<path d="M4 7h16m-10-3h4m-8 3 1 13h10l1-13M10 10v7m4-7v7"/>',
  search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5m0-8h.01"/>',
  refresh: '<path d="M20 8a8 8 0 0 0-14-2L4 8m0-4v4h4m-4 8a8 8 0 0 0 14 2l2-2m0 4v-4h-4"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M15 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  check: '<path d="m5 12 4 4L19 6"/>',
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

const promptNames = { verbatim: "Verbatim", polish: "Polish", improve: "Improve Transcriptions", clean: "Clean", casual: "Conversational", professional: "Professional", custom: "Custom prompt" };
const shortcutText = {
  hold: ["Hold", " to record. Release to transcribe.", "Record while you hold the shortcut. Double-tap it to keep recording hands-free until you press it again."],
  toggle: ["Press", " to start. Press it again to transcribe.", "Press once to record and again to stop. Double-tap to keep recording hands-free until you press it again."],
  auto: ["Hold or tap", " to record.", "Hold for push-to-talk, or tap once to start and again to stop. Double-tap to keep recording hands-free."],
};

const $ = (id) => document.getElementById(id);
const prettyNumber = new Intl.NumberFormat();
const shortDate = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const historyDate = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });
const navLinks = [...document.querySelectorAll("[data-view]")];
const chatgptSetup = {
  unchecked: { label: "Not checked", title: "Connect ChatGPT", description: "Hanasu will check for a saved ChatGPT sign-in.", action: "check_chatgpt", button: "Check sign-in" },
  checking: { label: "Checking…", title: "Checking your ChatGPT sign-in…", description: "Hanasu is checking for a saved ChatGPT sign-in." },
  sign_in_required: { label: "Sign-in required", title: "Connect ChatGPT", description: "Sign in with your ChatGPT account in your browser. Hanasu finishes setup when you return.", action: "sign_in_chatgpt", button: "Sign in with ChatGPT", icon: "arrow" },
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
let openApps = [];
let promptQueued = false;
let sentProviderKey = "";
let sentCleanupKey = "";
let assistDirty = false;
const rendered = {};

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
  if (!navLinks.some((button) => button.dataset.view === view)) return;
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

function rowMeta(entry) {
  const words = `${prettyNumber.format(entry.words)} ${entry.words === 1 ? "word" : "words"}`;
  const length = entry.audio_ms >= 1000 ? `${Math.round(entry.audio_ms / 1000)} sec` : "Under a second";
  return `${dateText(entry)} · ${words} · ${length}`;
}

function entryRow(entry, full = false) {
  const row = el("article", "row");
  const summary = el("div", "row-text");
  const open = el("button", "row-open row-preview", entry.preview);
  open.type = "button";
  open.dataset.action = "read_entry";
  open.dataset.id = entry.id;
  const style = promptNames[entry.style];
  summary.append(open, el("p", "helper", full && style ? `${rowMeta(entry)} · ${style}` : rowMeta(entry)));
  const actions = el("div", "row-actions");
  actions.append(iconButton("copy", "Copy transcript", "copy", { id: entry.id }));
  if (full) {
    const favorite = iconButton("star", "Favorite dictation", "favorite_entry", { id: entry.id });
    favorite.setAttribute("aria-pressed", String(entry.favorite));
    actions.append(favorite);
    if (entry.has_recording) {
      actions.append(iconButton("refresh", "Transcribe recording again", "retranscribe", { id: entry.id }));
      summary.append(recordingControls(entry));
    }
    actions.append(iconButton("trash", "Delete dictation", "delete_entry", { id: entry.id }));
  }
  row.append(icon("text", "row-leading"), summary, actions);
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
  const favorites = $("history-favorites").getAttribute("aria-pressed") === "true";
  if (!changed("history", rows, query, favorites, state?.settings.save_history)) return;
  const filtered = favorites ? rows.filter((entry) => entry.favorite) : rows;
  const list = $("history-list");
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
      : favorites ? ["star", "No favorites yet", "Star a dictation to keep it here."]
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
    const row = el("div", "row");
    const count = uses[word] || 0;
    const star = iconButton("star", starred.has(word) ? `Unstar ${word}` : `Star ${word}`, "star_word", { word });
    star.setAttribute("aria-pressed", String(starred.has(word)));
    const actions = el("div", "row-actions");
    if (count) actions.append(el("span", "word-uses", `Used ${prettyNumber.format(count)} ${count === 1 ? "time" : "times"}`));
    actions.append(star, iconButton("trash", `Remove ${word}`, "remove_word", { word }));
    row.append(icon("book", "row-leading"), el("span", "row-text", word), actions);
    return row;
  }));
  if (!state.dictionary.length) list.append(empty("book", "Your dictionary is empty", "Add a name or phrase you want Hanasu to recognize."));
}

function resetSnippetForm() {
  editingSnippet = null;
  $("snippet-form").reset();
  $("snippet-form-title").textContent = "Create a snippet";
  $("save-snippet").textContent = "Add snippet";
  $("cancel-snippet").hidden = true;
}

function renderSnippets() {
  if (!changed("snippets", state.snippets)) return;
  const list = $("snippet-list");
  list.replaceChildren(...state.snippets.map(({ trigger, expansion, inline, rich }) => {
    const row = el("article", "row");
    const text = el("div", "row-text");
    text.append(el("h3", "", trigger), el("p", "helper", expansion));
    if (inline || rich) {
      const tags = el("div", "snippet-tags");
      if (inline) tags.append(el("span", "tag", "Inside sentences"));
      if (rich) tags.append(el("span", "tag", "Formatted"));
      text.append(tags);
    }
    const actions = el("div", "row-actions");
    actions.append(iconButton("pen", `Edit ${trigger}`, "edit_snippet", { trigger }), iconButton("trash", `Delete ${trigger}`, "delete_snippet", { trigger }));
    row.append(icon("scissors", "row-leading"), text, actions);
    return row;
  }));
  if (!state.snippets.length) list.append(empty("scissors", "No snippets yet", "Try a unique phrase such as “my email.”"));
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
  const onDevice = settings.cleanup_engine === "on_device";
  $("style-explanation").textContent = onDevice
    ? "The model runs on this computer, so the transcript stays here. If cleanup fails, Hanasu keeps the original."
    : !ownCleanup && state.can_clean_up
    ? "Without an endpoint, styles use your ChatGPT sign-in, which receives the transcript as text. If cleanup fails, Hanasu keeps the original."
    : state.can_clean_up
    ? "The cleanup model receives the transcript as text. If cleanup fails, Hanasu keeps the original."
    : "Connect an OpenAI-compatible chat model to use a cleanup prompt. You can still dictate with Verbatim.";
  const selected = $("selected-prompt");
  selected.replaceChildren(...styleOptions());
  selected.value = settings.cleanup_prompt != null ? `custom:${settings.cleanup_prompt}` : state.style;
  if (!selected.value) selected.value = "verbatim";
  selected.disabled = phase !== "idle";
  $("copy-prompt-row").hidden = state.style !== "improve" || editingPrompt;
  $("polish-hint").hidden = selected.value !== "polish";
  $("polish-hint").textContent = !state.can_clean_up
    ? "Polish works only when ChatGPT is your provider or a cleanup model is set up."
    : onDevice ? "Polish runs on this computer. It carries out spoken corrections such as “scratch that” and removes filler words. Small models can miss some."
    : `Polish sends the transcript text to ${ownCleanup ? "your cleanup model" : "ChatGPT"}, which carries out spoken corrections such as “scratch that” and removes filler words.`;
  if (!editingPrompt) showPrompt(settings.cleanup_prompts.find((prompt) => prompt.id === settings.cleanup_prompt));
  $("strength-fields").hidden = state.style !== "clean" || settings.cleanup_prompt != null;
  $("cleanup-strength").value = settings.cleanup_strength;
  $("cleanup-strength").disabled = phase !== "idle";
  renderTextModels();
  renderAppStyles();
  renderAssist();
}

const assistShortcuts = [
  ["edit-shortcut", "edit_shortcut", "Use it like your dictation shortcut and say what to change. Press Delete here to clear it."],
  ["assistant-shortcut", "assistant_shortcut", "Ask a question while you use it. The answer appears on Home and is copied. It isn’t typed into your app."],
  ["transform-shortcut", "transform_shortcut", "Select text and press this shortcut to apply the edit chosen on the right, without speaking. Add your own edits with New prompt above."],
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
  assistShortcuts.forEach(([id, key, text], index) => {
    $(id).disabled = Boolean(state.shortcut_limit);
    $(`${id}-hint`).textContent = state.shortcut_limit
      || (assist[key] && !state.assist.available[index] ? "This shortcut is unavailable. Choose another shortcut." : text);
  });
  choice.disabled = phase !== "idle";
  const need = "These need a cleanup model. Set one up above.";
  $("assist-hint").textContent = "Select text in any app, hold the edit shortcut, and say what to change, such as “make this shorter” or “fix the grammar.” Hanasu replaces the selection. With nothing selected, say what to write and Hanasu types it."
    + (state.can_clean_up ? "" : ` ${need}`);
  $("assist-options-hint").textContent = state.can_clean_up
    ? "Context and coding help refine the style you chose above. Write in works with any style, including Verbatim."
    : need;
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
  return [...Object.entries(promptNames).filter(([key]) => key !== "custom").map(([key, label]) => new Option(label, key)),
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

function renderAppStyles() {
  const rules = state.settings.app_styles;
  const unlocked = Boolean(state.license?.active);
  const supported = !state.shortcut_limit;
  $("app-style-hint").textContent = !supported
    ? "This needs global shortcuts, which aren’t available in this desktop session."
    : !unlocked ? "Use one style in your chat app and another in your email. Hanasu picks it from the app you dictate into."
      : state.can_clean_up ? "These styles apply when you use the main shortcut. For a website, add a rule for words in its window title, such as Gmail."
        : "Set up a cleanup model above to use these styles. Until then, Hanasu keeps the original transcript.";
  $("app-style-locked").hidden = unlocked || !supported;
  $("app-style-add").hidden = !unlocked || !supported;
  const picker = $("app-style-style");
  const chosen = picker.value;
  picker.replaceChildren(...styleOptions());
  picker.value = chosen;
  if (!picker.value) picker.value = "clean";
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
  $("license-plan").textContent = license ? names[license.plan] : "Not activated";
  $("license-detail").textContent = !license ? "Everything else in Hanasu stays free."
    : !license.active ? `This license expired on ${day}.`
      : day ? `Active until ${day}. Order ${license.order}.` : `Active. Order ${license.order}.`;
  $("license-pro").hidden = Boolean(license?.active);
  $("license-remove").hidden = !license;
  $("license-entry").hidden = Boolean(license?.active);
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
  select.disabled = count < 2;
}

function selectedLanguages() {
  return [...$("language-options").querySelectorAll("input:checked")].map((input) => input.value);
}

function syncSettingsControls() {
  $("behavior-hint").textContent = shortcutText[$("shortcut-behavior").value][2];
  const languages = selectedLanguages();
  $("selected-languages").textContent = languages.length
    ? state.languages.filter(([code]) => languages.includes(code)).map(([, name]) => name).join(", ")
    : "Automatic detection";
  $("language-options").querySelectorAll("input").forEach((input) => { input.disabled = !input.checked && languages.length >= 5; });
  $("start-hidden").disabled = !state.can_show_tray || !$("show-tray").checked;
  $("overlay-position").disabled = !state.can_float || !$("show-overlay").checked;
  $("paste-shortcut").disabled = Boolean(state.shortcut_limit) || !$("auto-paste").checked;
  $("feedback-volume").disabled = !$("audio-feedback").checked;
  $("output-device").disabled = !$("audio-feedback").checked;
  $("preview-sound").disabled = !$("audio-feedback").checked || phase !== "idle";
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
  $("shortcut").disabled = Boolean(state.shortcut_limit);
  $("shortcut-behavior").disabled = Boolean(state.shortcut_limit);
  $("cancel-shortcut").disabled = Boolean(state.shortcut_limit);
  $("cancel-shortcut-hint").textContent = state.shortcut_limit ? "Use Cancel recording on Home." : "Press a key combination or Escape. Press Delete to clear.";
  // GNOME on Wayland holds this shortcut for Hanasu; null means the system can't.
  const system = state.system_shortcut;
  $("system-shortcut-row").hidden = system == null;
  $("system-shortcut-help").textContent = system
    ? "Press it in any app to start recording and again to stop, then paste. Press Delete here to remove it."
    : "Choose keys such as Ctrl + Alt + D to start and stop dictation from any app. Hanasu adds them to your system’s keyboard shortcuts.";
  if (document.activeElement !== $("system-shortcut")) $("system-shortcut").value = shownShortcut(system || "");
  $("shortcut-help").textContent = state.shortcut_limit || "Hold Ctrl, Alt, Shift, or Win (one or more) and press one other key, such as Ctrl + Shift + Space.";
  $("auto-paste").disabled = Boolean(state.shortcut_limit);
  $("show-tray").disabled = !state.can_show_tray;
  $("tray-hint").textContent = state.can_show_tray ? "Closing the window leaves Hanasu running when the tray icon is visible." : "A system tray isn’t available in this session.";
  $("show-overlay").disabled = !state.can_float;
  $("overlay-hint").textContent = state.can_float
    ? "Display listening and processing status without taking focus."
    : "Recording status appears on Home in this desktop session.";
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
  if (model.recommended) title.append(el("span", "tag model-tag", "Recommended"));
  if (model.installed) title.append(el("span", "tag", "Downloaded"));
  const languages = !model.languages.length ? "Many languages" : model.languages.length === 1 ? languageName(model.languages[0]) : `${model.languages.length} languages`;
  text.append(title, el("span", "helper model-meta", `${formatSize(model.size)} · ${languages} · ${model.parameters} parameters · ${model.license}`));
  if (model.description) text.append(el("span", "helper model-description", model.description));
  label.append(radio, text);
  const actions = el("div", "row-actions");
  const download = state.model_download;
  if (download?.id === model.id) {
    const progress = el("span", "helper model-progress", `${Math.floor(download.received * 100 / model.size)}%`);
    progress.id = `model-progress-${model.id}`;
    const cancel = el("button", "button quiet", "Cancel");
    cancel.type = "button";
    cancel.dataset.action = "cancel_model_download";
    actions.append(progress, cancel);
  } else if (model.installed) {
    actions.append(iconButton("trash", `Delete ${model.name}`, "delete_model", { model: model.id }));
  } else {
    const button = el("button", "button outline", "Download");
    button.type = "button";
    button.dataset.action = "download_model";
    button.dataset.model = model.id;
    button.disabled = Boolean(download);
    actions.append(button);
  }
  row.append(label, actions);
  return row;
}

function languageName(code) {
  return state.languages.find(([value]) => value === code)?.[1] || code.toUpperCase();
}

function renderLocalModels() {
  const checked = document.querySelector('input[name="local-model"]:checked')?.value;
  const chosen = (providerDirty || providerPending) && checked ? checked : state.settings.local_model;
  if (!changed("models", state.local_models, state.model_download?.id)) {
    document.querySelectorAll('input[name="local-model"]').forEach((radio) => { radio.checked = radio.value === chosen; });
    return;
  }
  const recommended = state.local_models.filter((model) => model.recommended || model.installed);
  recommended.sort((a, b) => Number(b.installed) - Number(a.installed));
  const others = state.local_models.filter((model) => !model.recommended && !model.installed);
  $("local-models").replaceChildren(...recommended.map((model) => modelRow(model, chosen)));
  $("local-models-more").replaceChildren(...others.map((model) => modelRow(model, chosen)));
  $("local-more-label").textContent = `${others.length} more models`;
  $("local-more").hidden = others.length === 0;
}

function findModel(id) {
  return state.local_models.find((model) => model.id === id) || state.text_models.find((model) => model.id === id);
}

function renderTextModels() {
  const available = state.text_models.length > 0;
  const onDevice = available && state.settings.cleanup_engine === "on_device";
  $("cleanup-engine").options[0].disabled = !available;
  if (document.activeElement !== $("cleanup-engine")) $("cleanup-engine").value = onDevice ? "on_device" : "endpoint";
  $("cleanup-engine").disabled = phase !== "idle";
  $("text-model-fields").hidden = !onDevice;
  $("cleanup-form").hidden = onDevice;
  const model = state.text_models.find((item) => item.id === state.settings.text_model);
  $("cleanup-engine-hint").textContent = !available
    ? "Models on this computer need an ARM processor with half-precision math (ARMv8.2 or newer). Use an endpoint instead. If cleanup fails, Hanasu keeps the original transcript."
    : !onDevice ? "Choose what cleans up your transcripts. If cleanup fails, Hanasu keeps the original transcript."
    : !model ? "Download a model below, then choose it. The recommended model suits this computer’s memory."
      : !model.installed ? `Download ${model.name} again to use it, or choose another model.`
        : `Cleanup runs with ${model.name} on this computer. If it fails or takes too long, Hanasu keeps the original transcript.`;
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

function renderChatgptSetup() {
  document.querySelectorAll("[data-sign-in-code]").forEach((node) => {
    node.textContent = state.chatgpt_code || "";
    node.hidden = !state.chatgpt_code;
  });
  $("chatgpt-code-help").hidden = !state.chatgpt_code;
  const status = state.chatgpt.status;
  const chatgpt = state.settings.provider === "chatgpt";
  const setup = chatgpt && status !== "signed_in";
  const panel = $("chatgpt-setup");
  const primary = $("setup-action");
  const actionWasFocused = document.activeElement === primary;
  panel.hidden = !setup;
  $("dictation-hero").hidden = setup;
  $("chatgpt-ready").hidden = !chatgpt || setup;
  $("first-dictation-hint").hidden = !chatgpt || setup || state.history.length > 0 || !$("dictation-preview").hidden;
  document.querySelector(".metrics").hidden = setup && state.history.length === 0;
  $("recent-dictations").hidden = setup && state.history.length === 0;
  $("home-title").textContent = setup ? "Set up dictation" : "Home";
  if (!setup) {
    if (currentView === "home" && (actionWasFocused || focusAfterChatgptSetup)) $("try-button").focus({ preventScroll: true });
    focusAfterChatgptSetup = false;
    return;
  }

  const step = chatgptSetup[status];
  const title = step.title;
  const description = state.chatgpt_code
    ? "Enter this code on the OpenAI page that opened in your browser. It works for 15 minutes. If the page says codes are turned off, turn on device code sign-in in ChatGPT under Settings → Security."
    : step.description || state.chatgpt.message;
  if ($("setup-title").textContent !== title) $("setup-title").textContent = title;
  if ($("setup-description").textContent !== description) $("setup-description").textContent = description;
  primary.hidden = !step.action;
  const action = step.action || "";
  if (panel.dataset.state !== status || primary.dataset.action !== action) {
    primary.dataset.action = action;
    $("setup-action-text").textContent = step.button || "";
    drawIcon($("setup-action-icon"), step.icon || "refresh");
  }
  panel.dataset.state = status;
  primary.classList.toggle("primary", status !== "signing_in");
  primary.classList.toggle("quiet", status === "signing_in");
  $("setup-help").hidden = !["failed", "sign_in_required"].includes(status);
  $("setup-diagnostic").textContent = state.chatgpt.message || "If your browser didn't open, select Sign in with ChatGPT again. Sign-in needs an internet connection.";
  $("setup-recheck").hidden = status === "failed";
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
  $("check-chatgpt").hidden = !savedChatgpt || ["signing_in", "signing_out"].includes(state.chatgpt.status);
  $("check-chatgpt").disabled = providerDirty || chatgptBusy || providerPending || busy;
  const signedIn = savedChatgpt && state.chatgpt.status === "signed_in";
  $("chatgpt-account").hidden = !(signedIn && state.chatgpt_account);
  $("chatgpt-account-name").textContent = signedIn ? state.chatgpt_account || "" : "";
  $("logout-chatgpt").hidden = !signedIn;
  $("logout-chatgpt").disabled = providerDirty || providerPending || chatgptBusy || busy;
  $("key-hint").textContent = sameEndpoint && state.has_key
    ? `A key is saved in ${state.key_store}. Leave this blank to keep it.`
    : `Hanasu uses ${state.key_store} to store keys for the exact transcription URL.`;

  const status = providerStatus();
  const tag = $("provider-status");
  const label = providerPending ? "Saving…" : providerDirty ? "Not finished" : status.label;
  if ($("provider-status-text").textContent !== label) $("provider-status-text").textContent = label;
  if (tag.getAttribute("aria-label") !== label) tag.setAttribute("aria-label", label);
  $("provider-check").hidden = !(chatgpt || local) || !status.ready || providerDirty || providerPending;
  tag.dataset.ready = String(!providerDirty && Boolean(status.ready));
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
    $("app-update-status").textContent = updates.message || (updates.available ? `${updates.available} is available. Hanasu will restart after installing.` : "Get new versions without leaving Hanasu.");
    updateButton.textContent = updates.available ? "Install update" : "Check for updates";
    updateButton.dataset.action = updates.available ? "install_update" : "check_for_updates";
    updateButton.disabled = updateActionDisabled();
  }
  $("app-data-path").value = state.data_dir;
  $("app-log-path").value = state.log_dir;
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
}

function renderState(next) {
  state = next;
  $("library-error").hidden = !state.library_error;
  $("library-error").textContent = state.library_error || "";
  $("platform-label").textContent = `Hanasu for ${state.platform}`;
  $("hero-shortcut").hidden = !state.shortcut_available;
  $("hero-manual").hidden = state.shortcut_available;
  $("hero-manual").textContent = state.shortcut_limit ? "Record here and paste the transcript from your clipboard." : "Record here or choose an available shortcut in Settings.";
  $("shortcut-link").textContent = state.shortcut_limit ? "Open settings" : "Change shortcut";
  $("hotkey-label").textContent = shownShortcut(state.settings.shortcut).replaceAll("+", " + ");
  const [prefix, suffix] = shortcutText[state.settings.dictation.behavior];
  $("shortcut-prefix").textContent = prefix;
  $("shortcut-suffix").textContent = suffix;
  $("words").textContent = prettyNumber.format(state.metrics.words);
  $("speed").textContent = state.metrics.words_per_minute ? prettyNumber.format(state.metrics.words_per_minute) : "—";
  const minutes = state.metrics.saved_minutes;
  $("saved").textContent = minutes >= 60 ? `${(minutes / 60).toFixed(1)} hr` : minutes > 0 && minutes < 1 ? "<1 min" : `${Math.floor(minutes)} min`;
  const recent = $("recent-list");
  const recentChanged = changed("recent", state.history.slice(0, 3), state.settings.save_history);
  if (recentChanged) recent.replaceChildren(...state.history.slice(0, 3).map((entry) => entryRow(entry)));
  if (recentChanged && !state.history.length) {
    recent.append(state.settings.save_history
      ? empty("wave", "Your dictations will appear here", "Try the microphone above, or use your shortcut in another app.")
      : empty("history", "History is turned off", "You can turn it back on in Settings."));
  }
  $("clear-history").disabled = !state.history.length;
  $("history-description").textContent = state.settings.save_history && state.settings.save_recordings
    ? "Review transcripts and play recordings saved on this device."
    : "Review and copy your saved transcripts. You can keep new recordings in Settings → Advanced.";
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
  renderChatgptSetup();
  window.renderWords?.();
  saveQueued();
}

// Home's waveform rests in the Hanasu shape and traces the microphone while recording.
// With reduced motion it keeps the resting shape and only changes color.
const restingWave = [20, 35, 55, 80, 100, 70, 45, 65, 90, 60, 35, 20];
const waveBars = restingWave.map(() => document.createElement("i"));
$("voice-wave").append(...waveBars);
const calmMotion = matchMedia("(prefers-reduced-motion: reduce)");
let waveLevels = [];
let waveLevel = 0;
let wavePeak = 0;
let waveFrame = 0;
let waveStepped = 0;

function drawWave(heights) {
  waveBars.forEach((bar, index) => { bar.style.height = `${heights[index]}%`; });
}

function stepWave(now) {
  // A hidden window draws no frames, so skip what was missed.
  if (now - waveStepped > 1000) waveStepped = now;
  while (now - waveStepped >= 60) {
    waveLevels = [...waveLevels.slice(1), wavePeak];
    wavePeak = waveLevel;
    waveStepped += 60;
  }
  drawWave(waveLevels.map((value) => 12 + 88 * value));
  waveFrame = requestAnimationFrame(stepWave);
}

function updateWave() {
  const live = phase === "recording" && !calmMotion.matches;
  if (live && !waveFrame) {
    waveLevels = waveBars.map(() => 0);
    waveLevel = wavePeak = 0;
    waveStepped = performance.now();
    waveFrame = requestAnimationFrame(stepWave);
  } else if (!live && waveFrame) {
    cancelAnimationFrame(waveFrame);
    waveFrame = 0;
    drawWave(restingWave);
  }
}
drawWave(restingWave);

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
  updateWave();
  $("cancel-recording").hidden = phase !== "recording" && phase !== "opening";
  document.querySelector('[data-action="transcribe_file"]').disabled = !state || phase !== "idle";
}

function updatePhase({ state: nextPhase, text, can_stop = true }) {
  phase = nextPhase;
  if (phase === "opening") $("dictation-preview").hidden = true;
  $("dictation-help").hidden = phase !== "idle" || !text || /^(Copied|Pasted|Recording cancelled|Transcript saved|Added to your note)/.test(text);
  canStopRecording = can_stop;
  if (state) {
    renderProvider();
    renderStyles();
    renderUnfinished();
    syncSettingsControls();
    if (state.updates?.supported) $("app-update-action").disabled = updateActionDisabled();
  }
  updateRecordButton();
  const message = $("record-message");
  const homeVisible = currentView === "home" && !$("dictation-hero").hidden;
  const showOnHome = Boolean(text) && (phase !== "idle" || homeVisible);
  message.hidden = !showOnHome;
  message.textContent = showOnHome ? text : "";
  clearTimeout(recordMessageTimer);
  if (phase === "idle") {
    saveSettings();
    saveQueued();
    if (text && !homeVisible) showToast(text, !/^(Copied|Pasted|No text|Recording cancelled|Transcript saved|Added to your note)/.test(text));
    recordMessageTimer = setTimeout(() => { message.hidden = true; }, 4600);
  }
  $("history-status").hidden = phase === "idle" || !text;
  $("history-status").textContent = text;
}

function showEntry(entry) {
  currentEntry = entry;
  $("entry-meta").textContent = rowMeta(entry);
  $("entry-text").textContent = entry.text;
  if (!$("entry-dialog").open) $("entry-dialog").showModal();
}

function askConfirmation(title, description, buttonLabel, action) {
  if ($("confirm-dialog").open) return;
  confirmAction = action;
  $("confirm-title").textContent = title;
  $("confirm-description").textContent = description;
  $("confirm-action").textContent = buttonLabel;
  $("confirm-dialog").returnValue = "cancel";
  $("confirm-dialog").showModal();
}

function handleAction(button) {
  const { action, id, word, trigger, app } = button.dataset;
  switch (action) {
    case "record":
      if (phase === "idle" && !providerStatus().ready) {
        showView("setup");
        $("provider").focus();
      }
      else send("toggle_recording");
      break;
    case "read_entry": send("read_entry", { id: Number(id) }); break;
    case "download_model": send("download_model", { id: button.dataset.model }); break;
    case "cancel_model_download": send("cancel_model_download"); break;
    case "delete_model": {
      const model = findModel(button.dataset.model);
      if (model) askConfirmation(`Delete ${model.name}?`, `This frees ${formatSize(model.size)}. Other apps that use the same Hugging Face model cache${state.local_models.includes(model) ? ", such as Handy," : ""} lose their copy too.`, "Delete model", () => send("delete_model", { id: model.id }));
      break;
    }
    case "copy": send("copy", { id: Number(id) }); break;
    case "history_favorites":
      button.setAttribute("aria-pressed", String(button.getAttribute("aria-pressed") !== "true"));
      renderHistory(historyRows, historyQuery);
      break;
    case "favorite_entry":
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
    case "copy_open_entry": if (currentEntry) send("copy", { id: currentEntry.id }); break;
    case "delete_open_entry": {
      if (!currentEntry) break;
      const entryId = currentEntry.id;
      askConfirmation("Delete this dictation?", "Its transcript and any saved recording will be removed from this device.", "Delete dictation", () => {
        send("delete_entry", { id: entryId });
        $("entry-dialog").close();
      });
      break;
    }
    case "clear_history":
      askConfirmation("Clear dictation history?", "All transcripts, favorites, and saved recordings will be removed from this device.", "Clear history", () => send("clear_history"));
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
      $("snippet-inline").checked = snippet.inline;
      $("snippet-rich").checked = snippet.rich;
      $("snippet-form-title").textContent = "Edit snippet";
      $("save-snippet").textContent = "Update snippet";
      $("cancel-snippet").hidden = false;
      $("snippet-trigger").focus();
      break;
    }
    case "delete_snippet":
      askConfirmation("Delete this snippet?", `Hanasu will stop expanding “${trigger}.”`, "Delete snippet", () => send("delete_snippet", { trigger }));
      break;
    case "cancel_snippet": resetSnippetForm(); break;
    case "duplicate_prompt":
      send("save_prompt", { id: null, label: "Improve Transcriptions (copy)", instructions: state.improve_prompt });
      break;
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
      $("selected-prompt").focus();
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
      askConfirmation("Sign out of ChatGPT?", "Hanasu will forget this ChatGPT sign-in. Sign in again to use ChatGPT dictation.", "Sign out", () => send(action));
      break;
    case "disconnect_cleanup":
      askConfirmation("Disconnect the cleanup endpoint?", "Your prompts will stay saved. Dictation will use the original transcript.", "Disconnect", () => submitCleanup(true));
      break;
    case "remove_license":
      askConfirmation("Remove this license?", "Pro features stop working on this computer. You can enter the key again later.", "Remove license", () => send(action));
      break;
    case "delete_app_style": send(action, { app, site: button.dataset.site ?? null }); break;
    case "close_answer": $("assistant-answer").hidden = true; break;
    case "enter_license":
      showView("about", false);
      $("license-key").focus();
      break;
    case "dismiss_update": $("update-dialog").close(); break;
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
  if (button.id === "setup-alternative") {
    $("provider").value = "custom";
    $("provider").dispatchEvent(new Event("input", { bubbles: true }));
    $("endpoint-url").focus({ preventScroll: true });
  }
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
$("settings-form").addEventListener("input", (event) => {
  if (!state) return;
  if (event.target.id === "microphone") renderChannels("");
  if (event.target.id === "show-tray" && !event.target.checked) $("start-hidden").checked = false;
  syncSettingsControls();
});
$("settings-form").addEventListener("submit", (event) => event.preventDefault());
// The system stores this shortcut, so it is not part of the saved settings.
$("system-shortcut").addEventListener("change", (event) => {
  event.stopPropagation();
  send("set_system_shortcut", { shortcut: savedShortcut("system-shortcut") });
});
$("settings-form").addEventListener("change", () => {
  settingsDirty = true;
  saveSettings();
});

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
      trailing_space: $("trailing-space").checked,
      history_limit: Number($("history-limit").value),
      recording_days: Number($("recording-days").value) || null,
    },
  });
}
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
$("selected-prompt").addEventListener("change", () => {
  const [style, id] = $("selected-prompt").value.split(":");
  send("select_prompt", { style, custom_id: id ? Number(id) : null });
});
$("cleanup-engine").addEventListener("change", () => send("save_cleanup_engine", { engine: $("cleanup-engine").value }));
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
$("update-dialog").addEventListener("close", () => send("dismiss_update"));
$("confirm-dialog").addEventListener("close", () => {
  if ($("confirm-dialog").returnValue === "confirm") confirmAction?.();
  confirmAction = null;
});
$("entry-dialog").addEventListener("close", () => { currentEntry = null; });

window.hanasuReceive = ({ type, data }) => {
  switch (type) {
    case "state": renderState(data); break;
    case "dictation_preview":
      $("dictation-preview-text").textContent = data;
      $("dictation-preview").hidden = false;
      $("first-dictation-hint").hidden = true;
      break;
    case "phase": updatePhase(data); break;
    case "level":
      waveLevel = data;
      wavePeak = Math.max(wavePeak, data);
      break;
    case "model_progress": {
      const model = state && findModel(data.id);
      if (state?.model_download) state.model_download.received = data.received;
      const progress = $(`model-progress-${data.id}`);
      if (model && progress) progress.textContent = `${Math.floor(data.received * 100 / model.size)}%`;
      break;
    }
    case "entry": showEntry(data); break;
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
      if (data.text === "Snippet saved.") resetSnippetForm();
      if (data.text.startsWith("License activated.")) $("license-form").reset();
      // A rejected shortcut goes back to the saved one.
      if (data.failed && state) renderStyles();
      if (["Prompt saved.", "Prompt deleted.", "Post-processing prompt selected."].includes(data.text)) {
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
