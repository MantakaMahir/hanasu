"use strict";

// Learning dictionary, replacements, stats, the quick language switch, and import/export.
// Loads after app.js and uses its helpers: $, el, send, icon, iconButton, empty, changed, state, phase.

let editingReplacement = null;
let entrySuggestions = null;
let entryEditing = false;
const MAX_MESSAGE_BYTES = 15000;

function languageLabel(code) {
  return state.languages.find(([value]) => value === code)?.[1] || code;
}

function savedTimeText(minutes) {
  return minutes >= 60 ? `${(minutes / 60).toFixed(1)} hr` : minutes > 0 && minutes < 1 ? "<1 min" : `${Math.floor(minutes)} min`;
}

function renderLanguageSwitch() {
  const languages = state.settings.dictation.languages;
  const box = $("language-switch");
  box.hidden = languages.length < 2;
  if (box.hidden) return;
  const select = $("active-language");
  if (changed("language-options", languages)) {
    select.replaceChildren(new Option("All preferred languages", ""), ...languages.map((code) => new Option(languageLabel(code), code)));
  }
  if (document.activeElement !== select) select.value = state.settings.active_language || "";
  select.disabled = phase !== "idle";
}

function renderStats() {
  const stats = state.stats;
  const keepsApps = state.settings.save_history;
  if (!changed("stats", stats, keepsApps)) return;
  const days = (count) => `${prettyNumber.format(count)} ${count === 1 ? "day" : "days"}`;
  $("stats-streak").textContent = days(stats.streak);
  $("stats-longest").textContent = days(stats.longest_streak);
  $("stats-dictations").textContent = prettyNumber.format(stats.dictations);
  $("stats-words").textContent = prettyNumber.format(stats.words);
  $("stats-words-label").textContent = stats.today_words ? `Words dictated · ${prettyNumber.format(stats.today_words)} today` : "Words dictated";
  $("stats-speed").textContent = stats.words_per_minute ? prettyNumber.format(stats.words_per_minute) : "—";
  $("stats-saved").textContent = savedTimeText(stats.saved_minutes);
  $("stats-apps-note").textContent = keepsApps
    ? "Counted from dictations you start with your shortcut. Share is by words dictated."
    : "Dictation history is off, so Hanasu doesn’t save which app you dictate into. Turn history on in Settings to count apps.";
  const list = $("stats-apps");
  list.replaceChildren(...stats.apps.map(({ app, words, percent }) => {
    const row = el("div", "row");
    const share = el("div", "app-share");
    const top = el("div", "app-share-top");
    top.append(el("strong", "", appLabel(app)), el("span", "", `${prettyNumber.format(words)} ${words === 1 ? "word" : "words"} · ${percent}%`));
    const track = el("div", "share-track");
    const fill = el("div", "share-fill");
    fill.style.width = `${percent}%`;
    track.append(fill);
    share.append(top, track);
    row.append(share);
    return row;
  }));
  if (!stats.apps.length) {
    list.append(keepsApps
      ? empty("speed", "No apps counted yet", "Dictate into another app with your shortcut to see where you use Hanasu.")
      : empty("history", "App counts are off", "They are saved only while dictation history is on."));
  }
  $("clear-stats").disabled = !stats.dictations && !stats.apps.length;
}

function resetReplacementForm() {
  editingReplacement = null;
  $("replacement-form").reset();
  $("replacement-title").textContent = "Replace words automatically";
  $("save-replacement").lastChild.textContent = "Add";
  $("cancel-replacement").hidden = true;
}

function renderReplacements() {
  const rules = state.replacements;
  if (!changed("replacements", rules)) return;
  $("replacement-count").textContent = `${rules.length} / 100`;
  const list = $("replacement-list");
  list.replaceChildren(...rules.map(({ from, to }) => {
    const row = el("div", "row");
    const text = el("div", "row-text");
    text.append(el("span", "", from), el("span", "replacement-arrow", "→"), el("strong", "", to));
    const actions = el("div", "row-actions");
    actions.append(iconButton("pen", `Edit the replacement for ${from}`, "edit_replacement", { from }), iconButton("trash", `Remove the replacement for ${from}`, "delete_replacement", { from }));
    row.append(icon("refresh", "row-leading"), text, actions);
    return row;
  }));
  if (!rules.length) list.append(empty("refresh", "No replacements yet", "Add one above, or correct a transcript in History and choose Always fix."));
}

const lower = (text) => text.toLocaleLowerCase();
const phraseKey = (text) => lower(text).split(/\s+/).filter(Boolean).join(" ");

function renderSuggestions() {
  const section = $("entry-suggestions");
  const items = entrySuggestions && entrySuggestions.id === currentEntry?.id ? entrySuggestions.items : [];
  section.hidden = !items.length || entryEditing;
  if (section.hidden) return;
  const known = new Set(state.dictionary.map(lower));
  const rules = new Set(state.replacements.map(({ from }) => phraseKey(from)));
  $("entry-suggestion-list").replaceChildren(...items.map(({ from, to }) => {
    const row = el("div", "row");
    const change = el("div", "suggestion-change");
    change.append(el("del", "", from), el("span", "replacement-arrow", "→"), el("ins", "", to));
    const actions = el("div", "row-actions");
    const hasWord = known.has(lower(to));
    const hasRule = rules.has(phraseKey(from));
    if (!hasWord) {
      const add = el("button", "button outline", "Add to dictionary");
      add.type = "button";
      Object.assign(add.dataset, { action: "suggest_word", to });
      actions.append(add);
    }
    if (!hasRule) {
      const fix = el("button", "button outline", "Always fix");
      fix.type = "button";
      fix.title = `Replace “${from}” with “${to}” after every dictation`;
      Object.assign(fix.dataset, { action: "suggest_rule", from, to });
      actions.append(fix);
    }
    if (hasWord && hasRule) actions.append(el("span", "helper", "Saved"));
    row.append(change, actions);
    return row;
  }));
}

function setEntryEditing(editing) {
  entryEditing = editing;
  $("entry-text").hidden = editing;
  $("entry-edit").hidden = !editing;
  $("entry-actions").hidden = editing;
  $("entry-edit-actions").hidden = !editing;
  if (editing) {
    $("entry-edit").value = currentEntry.text;
    $("entry-edit").focus();
  }
  renderSuggestions();
}

function renderWords() {
  if (!state) return;
  renderLanguageSwitch();
  renderStats();
  renderReplacements();
  if ($("entry-dialog").open) renderSuggestions();
}

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled || !state) return;
  const { action, word, from, to } = button.dataset;
  switch (action) {
    case "star_word": send(action, { word }); break;
    case "import_words":
    case "export_words": send(action); break;
    case "clear_stats":
      askConfirmation("Clear your stats?", "Streaks, totals, and app counts on this device start over. History stays as it is.", "Clear stats", () => send(action));
      break;
    case "edit_replacement": {
      const rule = state.replacements.find((item) => item.from === from);
      if (!rule) break;
      editingReplacement = rule.from;
      $("replacement-from").value = rule.from;
      $("replacement-to").value = rule.to;
      $("replacement-title").textContent = "Edit replacement";
      $("save-replacement").lastChild.textContent = "Update";
      $("cancel-replacement").hidden = false;
      $("replacement-from").focus();
      break;
    }
    case "cancel_replacement": resetReplacementForm(); break;
    case "delete_replacement": send(action, { from }); break;
    case "edit_open_entry": if (currentEntry) setEntryEditing(true); break;
    case "cancel_entry_edit": setEntryEditing(false); break;
    case "save_entry_edit": {
      if (!currentEntry) break;
      const text = $("entry-edit").value;
      if (!text.trim()) {
        showToast("Enter the corrected transcript, or select Cancel.", true);
        break;
      }
      if (new TextEncoder().encode(text).length > MAX_MESSAGE_BYTES) {
        showToast("This transcript is too long to edit in Hanasu. Copy it and edit it in another app.", true);
        break;
      }
      if (text === currentEntry.text) {
        setEntryEditing(false);
        break;
      }
      send("edit_entry", { id: currentEntry.id, text });
      break;
    }
    case "suggest_word": send("add_word", { word: to }); break;
    case "suggest_rule": send("save_replacement", { previous: null, from, to }); break;
  }
});

$("replacement-form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("save_replacement", { previous: editingReplacement, from: $("replacement-from").value, to: $("replacement-to").value });
});
$("dictionary-sort").addEventListener("change", () => { if (state) renderDictionary(); });
$("active-language").addEventListener("change", (event) => {
  event.target.blur();
  send("set_language", { code: event.target.value || null });
});
$("entry-dialog").addEventListener("close", () => {
  entrySuggestions = null;
  setEntryEditing(false);
});

const receiveBeforeWords = window.hanasuReceive;
window.hanasuReceive = (message) => {
  receiveBeforeWords(message);
  const { type, data } = message;
  switch (type) {
    case "entry":
      if (entrySuggestions?.id !== data.id) entrySuggestions = null;
      setEntryEditing(false);
      break;
    case "word_suggestions":
      entrySuggestions = data;
      if (currentEntry?.id === data.id) renderSuggestions();
      break;
    case "phase":
      if (state) renderLanguageSwitch();
      break;
    case "notice":
      if (data.text === "Replacement saved.") resetReplacementForm();
      break;
  }
};

// Stats count days in the user's own time zone.
send("set_time_zone", { offset_minutes: -new Date().getTimezoneOffset() });
renderWords();
