"use strict";

// Notes: a plain Markdown editor with dictation. Loaded after app.js and uses its helpers.

Object.assign(icons, {
  note: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5M9 12h7m-7 4h5"/>',
  back: '<path d="M20 12H5m6-6-6 6 6 6"/>',
  bold: '<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zm0 7h7a3.5 3.5 0 0 1 0 7H7z"/>',
  italic: '<path d="M10 5h8M6 19h8m1-14-6 14"/>',
  heading: '<path d="M6 5v14M17 5v14M6 12h11"/>',
  list: '<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r=".75"/><circle cx="4.5" cy="12" r=".75"/><circle cx="4.5" cy="18" r=".75"/>',
  checklist: '<path d="m3.5 6.5 1.5 1.5 3-3M3.5 15.5l1.5 1.5 3-3M11 7h9m-9 9h9"/>',
  pin: '<path d="M9 4h6l-1 6 3 3v2H7v-2l3-3zm3 11v5"/>',
});
document.querySelectorAll('[data-icon="note"], [data-icon="back"], [data-icon="bold"], [data-icon="italic"], [data-icon="heading"], [data-icon="list"], [data-icon="checklist"], [data-icon="pin"]')
  .forEach((node) => drawIcon(node, node.dataset.icon));

const notes = {
  rows: [],
  open: null, // { id, pinned, audio_ms }
  revision: 0,
  savedRevision: 0,
  saveTimer: null,
  searchTimer: null,
  ready: true,
};
const noteText = $("note-text");
// Each part stays well under the 16 KB message limit, even if every character is escaped.
const PART_UNITS = 2500;

function noteParts(text) {
  const parts = [];
  for (let start = 0; start < text.length || !parts.length;) {
    let end = Math.min(start + PART_UNITS, text.length);
    // Never split a surrogate pair between two parts.
    if (end < text.length && /[\uD800-\uDBFF]/.test(text[end - 1])) end -= 1;
    parts.push(text.slice(start, end));
    start = end;
  }
  return parts;
}

function saveNote() {
  clearTimeout(notes.saveTimer);
  if (!notes.open || notes.revision === notes.savedRevision) return;
  const parts = noteParts(noteText.value);
  parts.forEach((text, part) => send("save_note", { id: notes.open.id, revision: notes.revision, part, parts: parts.length, text }));
  $("note-status").textContent = "Saving…";
}

function noteChanged() {
  notes.revision += 1;
  $("note-status").textContent = "Editing…";
  clearTimeout(notes.saveTimer);
  notes.saveTimer = setTimeout(saveNote, 600);
}

function noteDate(text) {
  const when = new Date(text);
  return Number.isNaN(when.getTime()) ? "" : shortDate.format(when);
}

function noteRow(row) {
  const item = el("article", "row note-row");
  if (notes.open?.id === row.id) item.setAttribute("aria-current", "true");
  const summary = el("div", "row-text");
  const open = el("button", "row-open note-title", row.title || "Untitled note");
  open.type = "button";
  open.dataset.action = "open_note";
  open.dataset.id = row.id;
  summary.append(open);
  if (row.preview) summary.append(el("p", "helper note-preview", row.preview));
  const words = `${prettyNumber.format(row.words)} ${row.words === 1 ? "word" : "words"}`;
  summary.append(el("p", "helper note-meta", [noteDate(row.updated_at), words].filter(Boolean).join(" · ")));
  item.append(summary);
  if (row.pinned) item.append(icon("pin", "note-pinned"));
  return item;
}

function renderNotes(data) {
  notes.rows = data.rows;
  notes.ready = !data.error;
  $("notes-error").hidden = !data.error;
  $("notes-error").textContent = data.error || "";
  document.querySelector('[data-action="new_note"]').disabled = !notes.ready;
  const list = $("notes-list");
  list.replaceChildren(...data.rows.map(noteRow));
  if (!data.rows.length) {
    list.append(data.query.trim()
      ? empty("search", "No matching notes", "Try other words.")
      : empty("note", "No notes yet", "Start one with New, or transcribe a file into Notes from History."));
  }
  if (notes.open) {
    const row = data.rows.find((item) => item.id === notes.open.id);
    if (row) {
      notes.open.pinned = row.pinned;
      $("note-pin").setAttribute("aria-pressed", String(row.pinned));
    }
  }
  renderNoteEmpty();
}

function renderNoteEmpty() {
  const hasNote = Boolean(notes.open);
  $("note-body").hidden = !hasNote;
  $("note-empty").hidden = hasNote;
  if (!hasNote) {
    $("note-empty").replaceChildren(notes.rows.length
      ? empty("note", "Choose a note", "Pick one from the list, or start a new one.")
      : empty("mic", "Dictate or type a note", "Notes save as you write. Use the microphone button or your dictation shortcut while a note is open."));
  }
  $("notes-layout").dataset.pane = hasNote ? "editor" : "list";
}

function showNote(note) {
  if (notes.open?.id !== note.id) saveNote();
  notes.open = { id: note.id, pinned: note.pinned, audio_ms: note.audio_ms };
  notes.revision = 0;
  notes.savedRevision = 0;
  noteText.value = note.text;
  $("note-pin").setAttribute("aria-pressed", String(note.pinned));
  $("note-status").textContent = note.updated_at ? `Saved ${noteDate(note.updated_at)}` : "";
  document.querySelectorAll(".note-row").forEach((row) => {
    if (row.querySelector(`[data-id="${note.id}"]`)) row.setAttribute("aria-current", "true");
    else row.removeAttribute("aria-current");
  });
  renderNoteEmpty();
  if (currentView === "notes") noteText.focus({ preventScroll: true });
}

function closeNote() {
  saveNote();
  notes.open = null;
  noteText.value = "";
  document.querySelectorAll(".note-row[aria-current]").forEach((row) => row.removeAttribute("aria-current"));
  renderNoteEmpty();
}

// Editing helpers. execCommand keeps the browser's undo history intact.
function insertText(text, start = noteText.selectionStart, end = noteText.selectionEnd) {
  noteText.focus({ preventScroll: true });
  noteText.setSelectionRange(start, end);
  const done = text
    ? document.execCommand("insertText", false, text)
    : start === end || document.execCommand("delete");
  if (!done) {
    noteText.setRangeText(text, start, end, "end");
    noteText.dispatchEvent(new Event("input", { bubbles: true }));
  }
  noteText.setSelectionRange(start + text.length, start + text.length);
}

function wrapSelection(mark) {
  const { selectionStart: start, selectionEnd: end, value } = noteText;
  const selected = value.slice(start, end);
  if (selected.startsWith(mark) && selected.endsWith(mark) && selected.length >= mark.length * 2) {
    insertText(selected.slice(mark.length, selected.length - mark.length), start, end);
    noteText.setSelectionRange(start, end - mark.length * 2);
  } else if (value.slice(start - mark.length, start) === mark && value.slice(end, end + mark.length) === mark) {
    insertText(selected, start - mark.length, end + mark.length);
    noteText.setSelectionRange(start - mark.length, end - mark.length);
  } else {
    insertText(mark + selected + mark, start, end);
    noteText.setSelectionRange(start + mark.length, end + mark.length);
  }
}

const linePrefixes = { heading: "# ", list: "- ", check: "- [ ] " };
const anyPrefix = /^(#{1,6} |- \[[ xX]\] |[-*+] |\d+[.)] )/;

// Adds the prefix to every selected line, or removes it when all of them have it already.
function toggleLines(kind) {
  const prefix = linePrefixes[kind];
  const { selectionStart, selectionEnd, value } = noteText;
  const start = value.lastIndexOf("\n", selectionStart - 1) + 1;
  let end = value.indexOf("\n", selectionEnd - (selectionEnd > selectionStart && value[selectionEnd - 1] === "\n" ? 1 : 0));
  if (end < 0) end = value.length;
  const lines = value.slice(start, end).split("\n");
  const has = (line) => kind === "heading" ? /^#{1,6} /.test(line) : kind === "check" ? /^- \[[ xX]\] /.test(line) : /^[-*+] (?!\[[ xX]\] )/.test(line);
  const remove = lines.every(has);
  const next = lines.map((line) => remove ? line.replace(anyPrefix, "") : prefix + line.replace(anyPrefix, "")).join("\n");
  insertText(next, start, end);
  noteText.setSelectionRange(start + next.length, start + next.length);
}

// Enter continues a list; Enter on an empty item ends it.
function continueList(event) {
  const { selectionStart, selectionEnd, value } = noteText;
  if (selectionStart !== selectionEnd) return;
  const start = value.lastIndexOf("\n", selectionStart - 1) + 1;
  const line = value.slice(start, selectionStart);
  const match = /^(\s*)(- \[[ xX]\] |[-*+] |(\d+)([.)]) )/.exec(line);
  if (!match) return;
  event.preventDefault();
  if (line === match[0]) {
    insertText("", start, selectionStart);
    return;
  }
  let marker = match[2];
  if (match[3]) marker = `${Number(match[3]) + 1}${match[4]} `;
  else if (marker.startsWith("- [")) marker = "- [ ] ";
  insertText(`\n${match[1]}${marker}`);
}

function format(kind) {
  if (!notes.open) return;
  if (kind === "bold") wrapSelection("**");
  else if (kind === "italic") wrapSelection("*");
  else toggleLines(kind);
}

// A finished dictation for the open note.
function insertDictation(text) {
  if (!notes.open || !text) return;
  const { selectionStart: start, selectionEnd: end, value } = noteText;
  const before = value.slice(0, start);
  const after = value.slice(end);
  const space = before && !/\s$/.test(before) ? " " : "";
  const trailing = after && !/^\s/.test(after) ? " " : "";
  insertText(space + text + trailing, start, end);
}

function updateNoteMic() {
  const button = $("note-mic");
  const recording = phase === "recording" || phase === "opening";
  button.setAttribute("aria-pressed", String(recording));
  button.disabled = phase === "processing" || (phase === "recording" && !canStopRecording);
  const label = recording ? "Stop and add to this note" : "Dictate into this note";
  button.setAttribute("aria-label", label);
  button.title = label;
  drawIcon(button.querySelector("[data-icon]"), recording ? "stop" : "mic");
}

noteText.addEventListener("input", noteChanged);
noteText.addEventListener("focus", () => send("note_focus", { active: true }));
noteText.addEventListener("blur", () => {
  send("note_focus", { active: false });
  saveNote();
});
noteText.addEventListener("keydown", (event) => {
  if (event.isComposing) return;
  const mod = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (mod && !event.altKey && !event.shiftKey && key === "b") format("bold");
  else if (mod && !event.altKey && !event.shiftKey && key === "i") format("italic");
  else if (mod && event.altKey && event.code === "Digit1") format("heading");
  else if (mod && event.shiftKey && event.code === "Digit8") format("list");
  else if (mod && event.shiftKey && event.code === "Digit9") format("check");
  else if (mod && !event.shiftKey && key === "s") saveNote();
  else if (event.key === "Enter" && !mod && !event.shiftKey && !event.altKey) {
    continueList(event);
    return;
  } else return;
  event.preventDefault();
});

// Toolbar buttons keep the caret in the note.
document.querySelectorAll(".note-tools button").forEach((button) => {
  button.addEventListener("mousedown", (event) => event.preventDefault());
});
document.querySelectorAll("[data-format]").forEach((button) => {
  button.addEventListener("click", () => format(button.dataset.format));
});

$("notes-search").addEventListener("input", () => {
  clearTimeout(notes.searchTimer);
  notes.searchTimer = setTimeout(() => send("list_notes", { query: $("notes-search").value }), 130);
});

$("note-export").addEventListener("change", (event) => {
  const format = event.target.value;
  event.target.value = "";
  if (!notes.open || !format) return;
  saveNote();
  send("export_note", { id: notes.open.id, format });
});

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled) return;
  switch (button.dataset.action) {
    case "new_note":
      saveNote();
      send("new_note");
      break;
    case "open_note":
      if (notes.open?.id !== Number(button.dataset.id)) {
        saveNote();
        send("open_note", { id: Number(button.dataset.id) });
      } else {
        renderNoteEmpty();
        noteText.focus();
      }
      break;
    case "notes_back": closeNote(); break;
    case "dictate_note":
      if (notes.open) {
        noteText.focus({ preventScroll: true });
        send("dictate_note");
      }
      break;
    case "pin_note":
      if (notes.open) send("pin_note", { id: notes.open.id });
      break;
    case "delete_note": {
      if (!notes.open) break;
      const { id } = notes.open;
      askConfirmation("Delete this note?", "The note is removed from this computer. This can’t be undone.", "Delete note", () => {
        clearTimeout(notes.saveTimer);
        notes.open = null;
        noteText.value = "";
        renderNoteEmpty();
        send("delete_note", { id });
      });
      break;
    }
  }
});

// The optional Open Notes shortcut saves on its own, apart from the other settings.
function renderNotesShortcut() {
  const field = $("notes-shortcut");
  if (!state || document.activeElement === field) return;
  field.value = shownShortcut(state.settings.notes_shortcut || "");
  field.disabled = Boolean(state.shortcut_limit);
  $("notes-shortcut-hint").textContent = state.shortcut_limit
    ? "Global shortcuts aren’t available in this desktop session. Open Notes from the sidebar."
    : "Opens Notes from any app. Press Delete to remove it.";
}

$("notes-shortcut").addEventListener("change", (event) => {
  event.stopPropagation();
  const shortcut = savedShortcut("notes-shortcut");
  if (shortcut !== (state?.settings.notes_shortcut || "")) send("save_notes_shortcut", { shortcut });
});

window.addEventListener("beforeunload", saveNote);

const receiveBeforeNotes = window.hanasuReceive;
window.hanasuReceive = (message) => {
  const { type, data } = message;
  switch (type) {
    case "notes":
      if (data.query === $("notes-search").value) renderNotes(data);
      break;
    case "note":
      if (currentView !== "notes") showView("notes", false);
      showNote(data);
      break;
    case "note_saved":
      if (notes.open?.id === data.id) {
        notes.savedRevision = Math.max(notes.savedRevision, data.revision);
        if (notes.savedRevision === notes.revision) $("note-status").textContent = "Saved";
      }
      break;
    case "note_insert":
      insertDictation(data);
      break;
    case "open_notes":
      showView("notes", false);
      if (data && notes.open?.id !== data) send("open_note", { id: data });
      else if (notes.open) noteText.focus();
      break;
  }
  receiveBeforeNotes(message);
  if (type === "state") renderNotesShortcut();
  if (type === "phase") updateNoteMic();
  if (type === "notice" && data.failed) renderNotesShortcut();
};

renderNoteEmpty();
updateNoteMic();
