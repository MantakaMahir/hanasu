"use strict";

const icons = {
  wave: '<path d="M3 10v4m4-7v10m5-14v18m5-13v8m4-6v4"/>',
  home: '<path d="m3 10 9-7 9 7v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 21v-7h6v7"/>',
  history: '<path d="M3 11a9 9 0 1 1 2.7 6.5M3 4v7h7m2-4v5l3 2"/>',
  book: '<path d="M12 5c-3-2-6-2-9-1v15c3-1 6-1 9 1 3-2 6-2 9-1V4c-3-1-6-1-9 1zm0 0v15M6 8h3m-3 4h3m6-4h3m-3 4h3"/>',
  scissors: '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="m8 8 13 13M8 16l5-5m3-3 5-5"/>',
  pen: '<path d="m16 3 5 5-12 12-6 1 1-6zm-2 2 5 5M4 15l5 5"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M20 10l1-2-2-2-2 1-2-1-1-3h-4L9 6 7 7 5 6 3 8l1 2v4l-1 2 2 2 2-1 2 1 1 3h4l1-3 2-1 2 1 2-2-1-2z"/>',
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
};

const styles = [
  { key: "verbatim", name: "Verbatim", icon: "wave", description: "Keep the transcript as your provider returned it, with no cleanup pass." },
  { key: "clean", name: "Clean", icon: "check", description: "Remove fillers and tidy punctuation while keeping your wording." },
  { key: "casual", name: "Conversational", icon: "message", description: "Lightly edit for messages, notes, and everyday writing." },
  { key: "professional", name: "Professional", icon: "pen", description: "Polish sentences for work without adding greetings or new details." },
];

const $ = (id) => document.getElementById(id);
const prettyNumber = new Intl.NumberFormat();
const shortDate = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const navLinks = [...document.querySelectorAll("[data-view]")];
const sectionNames = { home: "Overview", history: "History", dictionary: "Dictionary", snippets: "Snippets", styles: "Styles", settings: "Settings" };
const codexSetup = {
  unchecked: { label: "Not checked", title: "Connect Codex to Hanasu", description: "Hanasu will look for Codex CLI on this device.", action: "check_codex", button: "Check for Codex" },
  checking: { label: "Checking…", title: "Checking for Codex…", description: "Hanasu is looking for Codex CLI and your ChatGPT sign-in." },
  missing: { label: "Codex not found", title: "Install Codex CLI", action: "install_codex", button: "Install Codex", icon: "arrow" },
  sign_in_required: { label: "Sign-in required", title: "Sign in to Codex", description: "Choose your ChatGPT account in the browser, then return here. Hanasu checks your sign-in automatically.", action: "sign_in_codex", button: "Sign in with ChatGPT", icon: "arrow" },
  installing: { label: "Installing Codex…", title: "Installing Codex…", description: "Hanasu will check for Codex when the installer closes." },
  signing_in: { label: "Waiting for sign-in…", title: "Finish signing in", action: "cancel_codex_setup", button: "Cancel sign-in", icon: "close" },
  signed_in: { label: "Ready to dictate", ready: true },
  failed: { label: "Check Codex setup", title: "Couldn't connect to Codex", action: "check_codex", button: "Check again" },
};

let state = null;
let currentView = "home";
let phase = "idle";
let currentEntry = null;
let editingSnippet = null;
let settingsDirty = false;
let providerDirty = false;
let providerPending = false;
let focusAfterCodexSetup = false;
let toastTimer;
let recordMessageTimer;
let searchTimer;
let confirmAction;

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
  if (!Object.hasOwn(sectionNames, view)) return;
  currentView = view;
  navLinks.forEach((button) => {
    if (button.dataset.view === view) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  });
  document.querySelectorAll(".view").forEach((section) => { section.hidden = section.id !== view; });
  $("breadcrumb").textContent = sectionNames[view];
  $("content").scrollTop = 0;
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

function entryRow(entry) {
  const row = el("article", "row");
  const summary = el("div", "row-text");
  const open = el("button", "row-open row-preview", entry.preview);
  open.type = "button";
  open.dataset.action = "read_entry";
  open.dataset.id = entry.id;
  summary.append(open, el("p", "helper", rowMeta(entry)));
  const actions = el("div", "row-actions");
  actions.append(iconButton("copy", "Copy transcript", "copy", { id: entry.id }));
  row.append(icon("text", "row-leading"), summary, actions);
  return row;
}

function renderHistory(rows, query) {
  const list = $("history-list");
  $("history-count").textContent = `${rows.length} ${rows.length === 1 ? "dictation" : "dictations"}${query.trim() ? " found" : " saved on this PC"}`;
  list.replaceChildren(...rows.map(entryRow));
  if (!rows.length) {
    list.append(query.trim()
      ? empty("search", "No matching dictations", "Try a different search or clear the search field.")
      : empty("history", "No saved dictations yet", "Your transcripts will appear here when Save dictation history is on."));
  }
}

function renderDictionary() {
  const list = $("dictionary-list");
  $("dictionary-count").textContent = `${state.dictionary.length} / 50`;
  list.replaceChildren(...state.dictionary.map((word) => {
    const row = el("div", "row");
    row.append(icon("book", "row-leading"), el("span", "row-text", word), iconButton("trash", `Remove ${word}`, "remove_word", { word }));
    return row;
  }));
  if (!state.dictionary.length) list.append(empty("book", "Your dictionary is empty", "Add a name or phrase you want Hanasu to recognize."));
}

function resetSnippetForm() {
  editingSnippet = null;
  $("snippet-form").reset();
  $("snippet-form-title").textContent = "Create a snippet";
  $("save-snippet").textContent = "Save snippet";
  $("cancel-snippet").hidden = true;
}

function renderSnippets() {
  const list = $("snippet-list");
  list.replaceChildren(...state.snippets.map(({ trigger, expansion }) => {
    const row = el("article", "row");
    const text = el("div", "row-text");
    text.append(el("h3", "", trigger), el("p", "helper", expansion));
    const actions = el("div", "row-actions");
    actions.append(iconButton("pen", `Edit ${trigger}`, "edit_snippet", { trigger }), iconButton("trash", `Delete ${trigger}`, "delete_snippet", { trigger }));
    row.append(icon("scissors", "row-leading"), text, actions);
    return row;
  }));
  if (!state.snippets.length) list.append(empty("scissors", "No snippets yet", "Try a unique phrase such as “my email.”"));
}

function renderStyles() {
  $("style-explanation").textContent = state.settings.provider === "codex"
    ? "Codex CLI uses Verbatim. To use other styles, set up an OpenAI-compatible endpoint with a cleanup model."
    : state.can_clean_up
      ? "The other styles send your transcript to your endpoint for cleanup. If that fails, Hanasu keeps the original text."
      : "Add a cleanup model in Settings to use styles other than Verbatim.";
  const group = $("style-list");
  if (!group.children.length) {
    for (const style of styles) {
      const item = el("button", "style-option");
      item.type = "button";
      item.dataset.action = "set_style";
      item.dataset.style = style.key;
      const text = el("span");
      text.append(el("strong", "", style.name), el("small", "", style.description));
      item.append(icon(style.icon, "row-leading"), text, icon("circle", "style-indicator"));
      group.append(item);
    }
  }
  for (const item of group.children) {
    const selected = item.dataset.style === state.style;
    item.disabled = !state.can_clean_up && item.dataset.style !== "verbatim";
    item.setAttribute("aria-pressed", selected);
    drawIcon(item.querySelector(".style-indicator"), selected ? "check" : "circle");
  }
}

function renderSettings() {
  const settings = state.settings;
  const select = $("microphone");
  const selected = settingsDirty ? select.value : settings.microphone || "";
  select.replaceChildren(new Option("System default", ""));
  state.microphones.forEach(({ name, id }) => select.add(new Option(name, id)));
  if (selected && ![...select.options].some((option) => option.value === selected)) {
    select.add(new Option("Previously selected microphone (unavailable)", selected));
  }
  select.value = selected;
  $("shortcut").placeholder = state.default_shortcut;
  $("shortcut").disabled = Boolean(state.shortcut_limit);
  $("shortcut-help").textContent = state.shortcut_limit || `Use a modifier and a key, for example ${state.default_shortcut}.`;
  $("auto-paste").disabled = Boolean(state.shortcut_limit);
  $("show-overlay").disabled = !state.can_float;
  $("overlay-hint").textContent = state.can_float
    ? "Display listening and processing status without taking focus."
    : "Recording status appears on Home in this desktop session.";
  if (!settingsDirty) {
    $("shortcut").value = settings.shortcut;
    $("auto-paste").checked = settings.auto_paste;
    $("save-history").checked = settings.save_history;
    $("show-overlay").checked = settings.show_overlay;
    $("start-hidden").checked = settings.start_hidden;
  }
}

function providerStatus() {
  if (state.settings.provider === "codex") {
    return { ...codexSetup[state.codex.status], error: state.codex.message };
  }
  if (!state.settings.custom_endpoint) return { label: "Set up endpoint" };
  if (state.custom_key_error) return { label: "Key unavailable", error: state.custom_key_error };
  if (state.has_key) return { label: "Key saved", ready: true };
  return { label: "URL saved", ready: true };
}

function renderCodexSetup() {
  const status = state.codex.status;
  const codex = state.settings.provider === "codex";
  const setup = codex && status !== "signed_in";
  const panel = $("codex-setup");
  const primary = $("setup-action");
  const actionWasFocused = document.activeElement === primary;
  panel.hidden = !setup;
  $("dictation-hero").hidden = setup;
  $("codex-ready").hidden = !codex || setup;
  document.querySelector(".metrics").hidden = setup && state.history.length === 0;
  $("recent-dictations").hidden = setup && state.history.length === 0;
  $("home-title").textContent = setup ? "Welcome to Hanasu." : "Welcome back.";
  $("home-description").textContent = setup
    ? "Connect Codex CLI to dictate with your existing ChatGPT subscription."
    : "Record a dictation and find your recent words here.";
  if (!setup) {
    if (currentView === "home" && (actionWasFocused || focusAfterCodexSetup)) $("try-button").focus({ preventScroll: true });
    focusAfterCodexSetup = false;
    return;
  }

  const step = codexSetup[status];
  const missing = status === "missing";
  const manualInstall = missing && !state.can_install_codex;
  const title = step.title;
  let description = step.description || state.codex.message;
  if (missing) {
    description = manualInstall ? "Follow OpenAI’s install guide, then return to Hanasu and check again." : state.install_description;
  } else if (status === "signing_in") {
    description = state.sign_in_description;
  }
  panel.dataset.state = status;
  if ($("setup-title").textContent !== title) $("setup-title").textContent = title;
  if ($("setup-description").textContent !== description) $("setup-description").textContent = description;
  primary.hidden = !step.action;
  const action = manualInstall ? "open_codex_install_guide" : step.action || "";
  if (primary.dataset.action !== action) {
    primary.dataset.action = action;
    $("setup-action-text").textContent = manualInstall ? "Open install guide" : step.button || "";
    drawIcon($("setup-action-icon"), step.icon || "refresh");
  }
  primary.classList.toggle("primary", status !== "signing_in");
  primary.classList.toggle("quiet", status === "signing_in");
  $("setup-help").hidden = !missing && status !== "failed";
  $("setup-guide").hidden = manualInstall;
  $("setup-recheck").hidden = !missing;
  if (currentView === "home" && actionWasFocused && primary.hidden) {
    focusAfterCodexSetup = true;
    $("content").focus({ preventScroll: true });
  } else if (currentView === "home" && !primary.hidden && focusAfterCodexSetup && document.activeElement === $("content")) {
    primary.focus({ preventScroll: true });
    focusAfterCodexSetup = false;
  }
}

function showProviderMessage(text = "", failed = false) {
  const message = $("provider-message");
  message.hidden = !text;
  if (message.textContent !== text) message.textContent = text;
  message.dataset.failed = String(failed);
}

function renderProvider() {
  const settings = state.settings;
  const endpoint = settings.custom_endpoint;
  if (!providerDirty) {
    $("provider").value = settings.provider;
    $("endpoint-url").value = endpoint?.url || "";
    $("transcription-model").value = endpoint?.model || "gpt-4o-transcribe";
    $("cleanup-model").value = endpoint?.cleanup_model || "";
    $("codex-path").value = settings.codex_path || "";
  }
  const codex = $("provider").value === "codex";
  const checking = state.codex.status === "checking";
  const codexBusy = checking || ["installing", "signing_in"].includes(state.codex.status);
  const busy = phase !== "idle";
  const sameEndpoint = settings.provider === "custom" && $("endpoint-url").value.trim() === endpoint?.url;
  $("provider").disabled = providerPending || checking;
  $("custom-fields").hidden = codex;
  $("codex-fields").hidden = !codex;
  for (const id of ["endpoint-url", "transcription-model", "cleanup-model", "endpoint-key"]) {
    $(id).disabled = codex || providerPending;
  }
  $("codex-path").disabled = !codex || providerPending || checking;
  $("save-provider").disabled = providerPending || checking || busy;
  $("remove-key").hidden = !sameEndpoint || (!state.has_key && !state.custom_key_error);
  $("remove-key").disabled = providerPending || busy;
  $("check-codex").hidden = !codex || settings.provider !== "codex";
  $("check-codex").disabled = providerDirty || codexBusy || providerPending || busy;
  $("open-codex-setup").hidden = !codex || settings.provider !== "codex" || state.codex.status === "signed_in";
  $("key-hint").textContent = sameEndpoint && state.has_key
    ? `A key is saved in ${state.key_store}. Leave this blank to keep it.`
    : `Hanasu uses ${state.key_store} to store keys for the exact transcription URL.`;

  const status = providerStatus();
  $("connection-provider").textContent = settings.provider === "codex" ? "Codex CLI" : "OpenAI-compatible";
  $("connection-status").textContent = status.label;
  document.querySelector(".connection").dataset.connected = String(Boolean(status.ready));
  const tag = $("provider-status");
  const label = providerPending ? "Saving…" : providerDirty ? "Unsaved changes" : status.label;
  if ($("provider-status-text").textContent !== label) $("provider-status-text").textContent = label;
  $("provider-check").hidden = !codex || !status.ready || providerDirty || providerPending;
  tag.dataset.ready = String(!providerDirty && Boolean(status.ready));
}

function renderState(next) {
  state = next;
  $("library-error").hidden = !state.library_error;
  $("library-error").textContent = state.library_error || "";
  $("platform-label").textContent = `Hanasu for ${state.platform}`;
  $("tray-status").hidden = !state.has_tray;
  $("quit-actions").hidden = state.platform === "Windows";
  $("hero-shortcut").hidden = !state.shortcut_available;
  $("hero-manual").hidden = state.shortcut_available;
  $("hero-manual").textContent = state.shortcut_limit || "Record from Home or choose an available shortcut in Settings.";
  $("hero-title").textContent = state.shortcut_available ? "Speak. Let Hanasu type." : "Speak. Copy your words.";
  $("shortcut-link").textContent = state.shortcut_limit ? "Open settings" : "Change shortcut";
  $("hotkey-label").textContent = state.settings.shortcut.replaceAll("+", " + ");
  $("words").textContent = prettyNumber.format(state.metrics.words);
  $("speed").textContent = state.metrics.words_per_minute ? prettyNumber.format(state.metrics.words_per_minute) : "—";
  const minutes = state.metrics.saved_minutes;
  $("saved").textContent = minutes >= 60 ? `${(minutes / 60).toFixed(1)} hr` : minutes > 0 && minutes < 1 ? "<1 min" : `${Math.floor(minutes)} min`;
  const recent = $("recent-list");
  recent.replaceChildren(...state.history.slice(0, 3).map(entryRow));
  if (!state.history.length) {
    recent.append(state.settings.save_history
      ? empty("wave", "Your dictations will appear here", "Try the microphone above, or use your shortcut in another app.")
      : empty("history", "History is turned off", "You can turn it back on in Settings."));
  }
  $("clear-history").disabled = !state.history.length;
  const query = $("history-search").value;
  if (query.trim()) send("search_history", { query });
  else renderHistory(state.history, "");
  renderDictionary();
  renderSnippets();
  renderStyles();
  renderSettings();
  renderProvider();
  if (!providerDirty && !providerPending) {
    const error = providerStatus().error;
    showProviderMessage(error, Boolean(error));
  }
  updateRecordButton();
  renderCodexSetup();
}

function updateRecordButton() {
  const button = $("try-button");
  const checking = state?.settings.provider === "codex" && state.codex.status === "checking";
  button.disabled = !state || phase === "processing" || phase === "opening" || (phase === "idle" && checking);
  const labels = { idle: "Try dictation", opening: "Opening microphone…", recording: "Stop recording", processing: "Transcribing…" };
  $("try-label").textContent = phase === "idle" && state && !providerStatus().ready
    ? checking ? "Checking Codex…" : "Set up dictation"
    : labels[phase];
  drawIcon(button.querySelector("[data-icon]"), phase === "recording" ? "stop" : "mic");
  document.querySelector(".hero").dataset.phase = phase;
}

function updatePhase({ state: nextPhase, text }) {
  phase = nextPhase;
  if (state) renderProvider();
  updateRecordButton();
  const message = $("record-message");
  message.hidden = !text;
  message.textContent = text;
  clearTimeout(recordMessageTimer);
  if (phase === "idle") {
    if (text) showToast(text, !/^(Copied|Pasted|No text)/.test(text));
    recordMessageTimer = setTimeout(() => { message.hidden = true; }, 4600);
  }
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
  const { action, id, word, trigger, style } = button.dataset;
  switch (action) {
    case "record":
      if (phase === "idle" && !providerStatus().ready) {
        showView("settings");
        $("provider").focus();
      }
      else send("toggle_recording");
      break;
    case "read_entry": send("read_entry", { id: Number(id) }); break;
    case "copy": send("copy", { id: Number(id) }); break;
    case "close_entry": $("entry-dialog").close(); break;
    case "copy_open_entry": if (currentEntry) send("copy", { id: currentEntry.id }); break;
    case "delete_open_entry": {
      if (!currentEntry) break;
      const entryId = currentEntry.id;
      askConfirmation("Delete this dictation?", "The text will be removed from this device’s history.", "Delete dictation", () => {
        send("delete_entry", { id: entryId });
        $("entry-dialog").close();
      });
      break;
    }
    case "clear_history":
      askConfirmation("Clear dictation history?", "All saved transcripts and the stats based on them will be removed from this device.", "Clear history", () => send("clear_history"));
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
      $("snippet-form-title").textContent = "Edit snippet";
      $("save-snippet").textContent = "Save changes";
      $("cancel-snippet").hidden = false;
      $("snippet-trigger").focus();
      break;
    }
    case "delete_snippet":
      askConfirmation("Delete this snippet?", `Hanasu will stop expanding “${trigger}.”`, "Delete snippet", () => send("delete_snippet", { trigger }));
      break;
    case "cancel_snippet": resetSnippetForm(); break;
    case "set_style": send("set_style", { style }); break;
    case "refresh_microphones": send("refresh_microphones"); break;
    case "check_codex":
    case "install_codex":
    case "open_codex_install_guide":
    case "sign_in_codex":
    case "quit":
    case "cancel_codex_setup": send(action); break;
  }
}

document.querySelectorAll("[data-icon]").forEach((node) => drawIcon(node, node.dataset.icon));
navLinks.forEach((button) => {
  const name = button.textContent.trim();
  button.setAttribute("aria-label", name);
  button.title = name;
});

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled) return;
  const view = button.dataset.view || button.dataset.go;
  if (view && view !== currentView) focusAfterCodexSetup = false;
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
  send("save_snippet", { previous: editingSnippet, snippet: { trigger: $("snippet-trigger").value, expansion: $("snippet-text").value } });
});
$("settings-form").addEventListener("input", () => { settingsDirty = true; });
$("settings-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("save_settings", {
    shortcut: $("shortcut").value,
    microphone: $("microphone").value || null,
    auto_paste: $("auto-paste").checked,
    save_history: $("save-history").checked,
    show_overlay: $("show-overlay").checked,
    start_hidden: $("start-hidden").checked,
  });
});
$("provider-form").addEventListener("input", (event) => {
  if (!state) return;
  providerDirty = true;
  if (event.target.id === "provider") $("endpoint-key").value = "";
  showProviderMessage();
  renderProvider();
});
$("provider-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (!state || $("save-provider").disabled) return;
  const provider = $("provider").value;
  const update = provider === "codex"
    ? { provider, path: $("codex-path").value }
    : { provider, url: $("endpoint-url").value, model: $("transcription-model").value, cleanup_model: $("cleanup-model").value };
  providerPending = true;
  showProviderMessage();
  send("save_provider", { update, key: provider === "custom" ? $("endpoint-key").value : "" });
  $("endpoint-key").value = "";
  renderProvider();
});
$("confirm-dialog").addEventListener("close", () => {
  if ($("confirm-dialog").returnValue === "confirm") confirmAction?.();
  confirmAction = null;
});
$("entry-dialog").addEventListener("close", () => { currentEntry = null; });

window.hanasuReceive = ({ type, data }) => {
  switch (type) {
    case "state": renderState(data); break;
    case "phase": updatePhase(data); break;
    case "entry": showEntry(data); break;
    case "history_results":
      if (data.query === $("history-search").value) renderHistory(data.rows, data.query);
      break;
    case "provider_saved": {
      providerPending = false;
      if (!data.error) providerDirty = false;
      renderProvider();
      const error = data.error || providerStatus().error;
      showProviderMessage(error, Boolean(error));
      if (!data.error) {
        if (currentView === "settings" && state.settings.provider === "codex" && !providerStatus().ready) showView("home");
        showToast("Transcription settings saved.");
      }
      break;
    }
    case "notice":
      if (data.text === "Settings saved.") { settingsDirty = false; renderSettings(); }
      if (data.text === "Dictionary hint added.") $("dictionary-form").reset();
      if (data.text === "Snippet saved.") resetSnippetForm();
      showToast(data.text, data.failed);
      break;
  }
};

updateRecordButton();
send("ready");
