"use strict";

// Sync, the team folder, and live preview. Loaded after app.js and uses its helpers.

icons.publish = '<path d="M12 15V4m-5 5 5-5 5 5M5 15v4h14v-4"/>';

const sendSync = (action, attributes = {}) => send("sync", { action, ...attributes });

function relativeTime(text) {
  const when = new Date(text);
  if (Number.isNaN(when.getTime())) return "";
  const minutes = Math.round((Date.now() - when.getTime()) / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} ${minutes === 1 ? "minute" : "minutes"} ago`;
  return `on ${shortDate.format(when)}`;
}

function setStatus(node, text, failed) {
  node.hidden = !text;
  if (node.textContent !== text) node.textContent = text;
  node.dataset.failed = String(Boolean(failed));
}

function renderSync() {
  const sync = state.sync;
  const { status } = sync;
  const on = Boolean(sync.folder);
  $("sync-folder").value = sync.folder || "";
  $("sync-stop").hidden = !on;
  for (const id of ["sync-status-row", "sync-passphrase-row", "sync-preferences-row", "sync-history-row"]) $(id).hidden = !on;
  $("sync-preferences").checked = sync.preferences;
  $("sync-history").checked = sync.history;
  $("sync-now").disabled = sync.running || phase !== "idle";
  $("sync-passphrase").placeholder = sync.encrypted ? "Passphrase saved" : "Not encrypted";
  $("sync-remove-passphrase").hidden = !sync.encrypted && !sync.passphrase_missing;
  let text;
  let failed = false;
  if (sync.passphrase_missing) {
    [text, failed] = ["Hanasu couldn't read the saved passphrase. Enter it again.", true];
  } else if (status.problem) {
    [text, failed] = [status.problem, true];
  } else if (status.last_sync) {
    const others = status.computers === 1 ? "1 other computer" : `${prettyNumber.format(status.computers)} other computers`;
    text = status.computers
      ? `Last synced ${relativeTime(status.last_sync)} with ${others}.`
      : `Last synced ${relativeTime(status.last_sync)}. No other computer uses this folder yet.`;
  } else {
    text = sync.running ? "Syncing…" : "Not synced yet.";
  }
  setStatus($("sync-status"), on ? text : "", failed);

  const team = Boolean(sync.team_folder);
  $("team-folder").value = sync.team_folder || "";
  $("team-leave").hidden = !team;
  const count = Object.keys(sync.team).length;
  const teamText = !team ? ""
    : status.team_problem || (status.team_checked
      ? `${prettyNumber.format(count)} team ${count === 1 ? "entry" : "entries"}. Checked ${relativeTime(status.team_checked)}.`
      : "Reading the team folder…");
  setStatus($("team-status"), teamText, Boolean(team && status.team_problem));
  renderTeamEntries();

  const local = state.settings.provider === "local";
  $("live-preview").disabled = !local;
  $("live-preview-hint").textContent = local
    ? "See a rough transcript in the floating indicator and on Home while you record. Only the final transcript is pasted."
    : "Choose an on-device model in Setup to see words while you speak.";
}

// Your own entries get a publish button, or a note that the team has them.
function decorateOwnRows(listId, keys, label) {
  const sync = state.sync;
  const rows = [...$(listId).querySelectorAll(":scope > .row")];
  rows.forEach((row, index) => {
    row.querySelectorAll("[data-team]").forEach((node) => node.remove());
    const key = keys[index];
    if (!sync.team_folder || !key) return;
    const actions = row.querySelector(".row-actions") || row;
    const trash = [...actions.querySelectorAll("button")].find((button) => /^(remove_word|delete_snippet)$/.test(button.dataset.action));
    const marks = [];
    if (key in sync.team) {
      const tag = el("span", "tag", "In team");
      tag.dataset.ready = "false";
      marks.push(tag);
      if (sync.team_own.includes(key)) marks.push(iconButton("close", `Remove ${label(index)} from the team folder`, "team_unpublish", { key, name: label(index) }));
    } else {
      marks.push(iconButton("publish", `Publish ${label(index)} to your team`, "team_publish", { key }));
    }
    for (const mark of marks) {
      mark.dataset.team = "";
      actions.insertBefore(mark, trash || null);
    }
  });
}

function teamRow(key, leading, title, detail, own) {
  const row = el("div", "row");
  const text = el("div", "row-text");
  text.append(el(detail ? "h3" : "span", "", title));
  if (detail) text.append(el("p", "helper", detail));
  const tag = el("span", "tag", "Team");
  tag.dataset.ready = "false";
  const actions = el("div", "row-actions");
  actions.append(tag);
  if (own) actions.append(iconButton("close", `Remove ${title} from the team folder`, "team_unpublish", { key, name: title }));
  row.append(icon(leading, "row-leading"), text, actions);
  return row;
}

function renderTeamEntries() {
  const sync = state.sync;
  const own = new Set([...sync.dictionary_keys, ...sync.snippet_keys]);
  const entries = Object.entries(sync.team).filter(([key]) => !own.has(key));
  const words = entries.filter(([key, value]) => key.startsWith("word:") && typeof value === "string");
  const snippets = entries.filter(([key, value]) => key.startsWith("snippet:") && value?.trigger);
  const published = new Set(sync.team_own);
  if (changed("team-entries", words, snippets, sync.team_own)) {
    $("team-word-list").replaceChildren(...words.map(([key, word]) => teamRow(key, "book", word, "", published.has(key))));
    $("team-snippet-list").replaceChildren(...snippets.map(([key, snippet]) => teamRow(key, "scissors", snippet.trigger, snippet.expansion, published.has(key))));
  }
  $("team-words").hidden = !words.length;
  $("team-snippets").hidden = !snippets.length;
  decorateOwnRows("dictionary-list", sync.dictionary_keys, (index) => state.dictionary[index]);
  decorateOwnRows("snippet-list", sync.snippet_keys, (index) => `“${state.snippets[index].trigger}”`);
}

function savePassphrase() {
  const field = $("sync-passphrase");
  if (!field.value) return;
  sendSync("set_passphrase", { passphrase: field.value });
  field.value = "";
}

// The sync controls save themselves, not through the settings form around them.
for (const id of ["sync-panel", "team-panel"]) {
  for (const type of ["input", "change"]) $(id).addEventListener(type, (event) => event.stopPropagation());
}
$("sync-passphrase").addEventListener("change", savePassphrase);
$("sync-passphrase").addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    savePassphrase();
  }
});
for (const id of ["sync-preferences", "sync-history"]) {
  $(id).addEventListener("change", () => {
    sendSync("save_options", { preferences: $("sync-preferences").checked, history: $("sync-history").checked });
  });
}

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled) return;
  const { action, key, name } = button.dataset;
  switch (action) {
    case "sync_choose_folder": sendSync("choose_folder"); break;
    case "sync_now": sendSync("sync_now"); break;
    case "sync_stop":
      askConfirmation("Stop syncing?", "Your dictionary, snippets, and settings stay on this computer. Other computers keep their copies.", "Stop syncing", () => sendSync("stop_sync"));
      break;
    case "sync_remove_passphrase":
      askConfirmation("Stop encrypting sync files?", "Hanasu will write its sync file without encryption. Remove the passphrase on your other computers too.", "Stop encrypting", () => sendSync("set_passphrase", { passphrase: "" }));
      break;
    case "team_choose_folder": sendSync("choose_team_folder"); break;
    case "team_leave":
      askConfirmation("Leave the team folder?", "Team entries disappear from this computer. The team folder and your own entries stay as they are.", "Leave team", () => sendSync("leave_team"));
      break;
    case "team_publish": sendSync("publish", { key }); break;
    case "team_unpublish":
      askConfirmation(`Remove ${name} from the team folder?`, "It disappears for everyone who uses the team folder.", "Remove", () => sendSync("unpublish", { key }));
      break;
  }
});

// Words heard so far appear on Home until the final transcript replaces them.
function showLiveText(text) {
  const panel = $("dictation-preview");
  panel.dataset.live = "";
  $("dictation-preview-title").textContent = "Hearing…";
  $("dictation-preview-text").textContent = text;
  panel.hidden = false;
}

function endLiveText(nextPhase) {
  const panel = $("dictation-preview");
  if (!("live" in panel.dataset)) return;
  if (nextPhase === "processing") {
    $("dictation-preview-title").textContent = "Transcribing…";
    return;
  }
  delete panel.dataset.live;
  $("dictation-preview-title").textContent = "Your transcript";
  if (nextPhase !== "recording") panel.hidden = true;
}

const receiveFromApp = window.hanasuReceive;
window.hanasuReceive = (message) => {
  if (message.type === "dictation_preview") endLiveText("done");
  receiveFromApp(message);
  switch (message.type) {
    case "state": if (state.sync) renderSync(); break;
    case "live_text": if (phase === "recording") showLiveText(message.data); break;
    case "phase": if (message.data.state !== "recording") endLiveText(message.data.state); break;
  }
};
