"use strict";

// The queue of audio and video files on History. Loaded after app.js and notes.js.

Object.assign(icons, {
  file: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5M10 11v6l5-3z"/>',
});

const fileStates = {
  queued: "Waiting",
  working: "Transcribing",
  done: "Done",
  failed: "Couldn’t transcribe",
  cancelled: "Cancelled",
};

function clockText(ms) {
  const seconds = Math.floor(ms / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const rest = String(seconds % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

function fileStatus(item) {
  if (item.state === "working") {
    if (item.message) return item.message;
    return item.total_ms
      ? `Transcribing · ${clockText(item.done_ms)} of ${clockText(item.total_ms)}`
      : `Transcribing · ${clockText(item.done_ms)}`;
  }
  if (item.state === "done") {
    const place = item.note ? "Saved to Notes" : "Saved to History";
    return `${place} · ${clockText(item.done_ms)}`;
  }
  if (item.state === "failed" || item.state === "cancelled") return item.message || fileStates[item.state];
  return fileStates.queued;
}

function exportSelect(label, item) {
  const select = el("select", "export-select");
  select.setAttribute("aria-label", label);
  select.dataset.note = item.note ?? "";
  select.dataset.entry = item.entry ?? "";
  for (const [value, text] of [["", "Export"], ["txt", "Text (.txt)"], ["md", "Markdown (.md)"], ["srt", "Subtitles (.srt)"]]) {
    const option = el("option", "", text);
    option.value = value;
    select.append(option);
  }
  return select;
}

function fileRow(item) {
  const row = el("article", "row file-row");
  row.dataset.state = item.state;
  const summary = el("div", "row-text");
  summary.append(el("strong", "file-name", item.name), el("p", "helper file-status", fileStatus(item)));
  if (item.state === "working") {
    const bar = el("progress", "file-progress");
    bar.max = 1000;
    if (item.total_ms) bar.value = Math.min(1000, Math.round(item.done_ms * 1000 / item.total_ms));
    else bar.removeAttribute("value");
    bar.setAttribute("aria-label", `Progress for ${item.name}`);
    summary.append(bar);
  }
  const actions = el("div", "row-actions");
  if (item.state === "working" || item.state === "queued") {
    actions.append(iconButton("close", `Cancel ${item.name}`, "cancel_file", { id: item.id }));
  } else {
    if (item.state === "done") {
      const open = el("button", "button outline", "Open");
      open.type = "button";
      open.dataset.action = "open_file_result";
      open.dataset.note = item.note ?? "";
      open.dataset.entry = item.entry ?? "";
      actions.append(open, exportSelect(`Export ${item.name}`, item));
    }
    actions.append(iconButton("close", `Remove ${item.name} from the list`, "remove_file", { id: item.id }));
  }
  row.append(icon("file", "row-leading"), summary, actions);
  return row;
}

function renderFiles(data) {
  $("file-destination").value = data.destination;
  const list = $("file-list");
  list.replaceChildren(...data.items.map(fileRow));
  list.hidden = !data.items.length;
  $("file-queue-actions").hidden = !data.items.some((item) => !["queued", "working"].includes(item.state));
  if (data.added && currentView !== "history") showView("history", false);
}

$("file-destination").addEventListener("change", (event) => {
  send("set_file_destination", { destination: event.target.value });
});

document.addEventListener("change", (event) => {
  const select = event.target.closest(".file-row .export-select");
  if (!select) return;
  const format = select.value;
  select.value = "";
  if (!format) return;
  if (select.dataset.note) send("export_note", { id: Number(select.dataset.note), format });
  else if (select.dataset.entry) send("export_entry", { id: Number(select.dataset.entry), format });
});

$("entry-export").addEventListener("change", (event) => {
  const format = event.target.value;
  event.target.value = "";
  if (!format || !currentEntry) return;
  saveEntry();
  send("export_entry", { id: currentEntry.id, format });
});

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled) return;
  const { action, id, note, entry } = button.dataset;
  switch (action) {
    case "cancel_file":
    case "remove_file": send(action, { id: Number(id) }); break;
    case "clear_files": send("clear_files"); break;
    case "open_file_result":
      if (note) send("open_note", { id: Number(note) });
      else if (entry) send("read_entry", { id: Number(entry) });
      break;
  }
});

const receiveBeforeFiles = window.hanasuReceive;
window.hanasuReceive = (message) => {
  if (message.type === "files") renderFiles(message.data);
  receiveBeforeFiles(message);
};

document.querySelectorAll('[data-icon="file"]').forEach((node) => drawIcon(node, "file"));
