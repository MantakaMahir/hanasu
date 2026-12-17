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
  wasSummarizing: false,
  notesTimer: 0,
  notesRevision: 0,
};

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

// Writes the small part of Markdown that summaries use: headings, nested bullets, and bold.
function meetingProse(text) {
  const inline = (target, value) => {
    value.split(/(\*\*[^*]+\*\*)/).filter(Boolean).forEach((part) => {
      target.append(part.startsWith("**") && part.length > 4 ? el("strong", "", part.slice(2, -2)) : part);
    });
    return target;
  };
  const out = document.createDocumentFragment();
  let lists = [];
  for (const raw of text.split("\n")) {
    if (!raw.trim()) continue;
    const heading = raw.match(/^\s*#{1,6}\s+(.*)$/);
    const bullet = raw.match(/^(\s*)(?:[-*+]|\d+[.)])\s+(.*)$/);
    if (bullet) {
      const depth = bullet[1].replace(/\t/g, "  ").length;
      while (lists.length && lists.at(-1).depth > depth) lists.pop();
      if (!lists.length || lists.at(-1).depth < depth) {
        const list = el("ul");
        (lists.at(-1)?.list.lastElementChild ?? out).append(list);
        lists.push({ depth, list });
      }
      lists.at(-1).list.append(inline(el("li"), bullet[2]));
    } else {
      lists = [];
      out.append(inline(el(heading ? "h3" : "p"), heading ? heading[1].replace(/\*\*/g, "") : raw.trim()));
    }
  }
  return out;
}

function showMeetingTab(tab) {
  meetingState.tab = tab;
  for (const name of ["summary", "notes", "transcript"]) {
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
  $("meeting-call").hidden = !data.call || Boolean(recording);
  $("meeting-call").textContent = data.call ? `A ${data.call} call is going on.` : "";
  $("meeting-mcp").hidden = !config.ai_access;
  $("meeting-mcp-config").value = data.mcp.config;

  const model = data.speaker_model;
  const downloading = model.received !== null && model.received !== undefined;
  $("meeting-model-actions").hidden = !downloading;
  if (downloading) $("meeting-model-status").textContent = `Downloading the speaker model… ${Math.floor(model.received * 100 / model.size)}%`;
  $("meeting-speakers-note").textContent = model.installed || !config.separate_speakers
    ? "Labels up to four people on a call as Speaker 1, 2, and so on. Runs on this computer."
    : `Labels up to four people on a call as Speaker 1, 2, and so on. Runs on this computer after a ${Math.round(model.size / 1e6)} MB download (${model.license}).`;

  $("meeting-start").hidden = Boolean(recording);
  $("meeting-live-text").textContent = recording?.paused ? "Paused" : "Recording";
  $("meeting-live").dataset.paused = String(Boolean(recording?.paused));
  $("meeting-indicator").dataset.paused = String(Boolean(recording?.paused));
  $("meeting-indicator-text").textContent = recording?.paused ? "Meeting paused" : "Recording meeting";
  $("meeting-pause").textContent = recording?.paused ? "Resume" : "Pause";
  $("meeting-pause").dataset.m = recording?.paused ? "resume" : "pause";
  $("meeting-indicator").hidden = !recording;
  $("meetings-link").dataset.recording = String(Boolean(recording));
  if (recording) updateMeetingClock(recording.elapsed_ms);

  $("meeting-ask-all-hint").textContent = data.can_assist
    ? "Hanasu sends the most relevant parts of your meetings to the cleanup model you set up in Styles."
    : data.assist_hint;
  document.querySelectorAll(".meeting-ask button[type=submit]").forEach((button) => {
    button.disabled = !data.can_assist || data.thinking;
  });
  renderMeetingList(data.meetings);
  if (meetingState.open !== null && !data.meetings.some((row) => row.id === meetingState.open)) closeMeeting();
}

function updateMeetingClock(ms) {
  $("meeting-clock").textContent = meetingClock(ms);
  $("meeting-indicator-clock").textContent = meetingClock(ms);
}

function renderMeetingList(rows) {
  const list = $("meeting-list");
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
    const item = el("div", "row");
    const text = el("div", "row-text");
    const open = el("button", "row-open", meetingTitle(row));
    open.type = "button";
    open.dataset.m = "open";
    open.dataset.id = row.id;
    const time = new Date(row.created_at).toLocaleTimeString(undefined, { timeStyle: "short" });
    const facts = [time, meetingClock(row.duration_ms), meetingStatusText[row.status]];
    text.append(open);
    if (row.preview) text.append(el("p", "meeting-preview", row.preview));
    text.append(el("div", "helper", facts.filter(Boolean).join(" · ")));
    item.append(text);
    if (row.status === "recording") item.append(el("span", "meeting-dot"));
    items.push(item);
  }
  list.replaceChildren(...items);
}

function meetingDay(createdAt) {
  const date = new Date(createdAt);
  if (Number.isNaN(date.getTime())) return "Earlier";
  const day = (value) => new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  const ago = Math.round((day(new Date()) - day(date)) / 864e5);
  if (ago === 0) return "Today";
  if (ago === 1) return "Yesterday";
  return date.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric", year: "numeric" });
}

function renderMeeting(data) {
  if (data.missing) {
    if (meetingState.open === data.id) closeMeeting();
    return;
  }
  const meeting = data.meeting;
  const switching = meetingState.open !== meeting.id || $("meeting-detail").hidden;
  if (switching) saveMeetingNotes();
  meetingState.open = meeting.id;
  meetingState.names = data.speaker_names;
  $("meetings-home").hidden = true;
  $("meeting-detail").hidden = false;
  if (switching || document.activeElement !== $("meeting-title")) $("meeting-title").value = meeting.title;
  $("meeting-title").placeholder = meetingTitle({ ...meeting, title: "" });
  const facts = [meetingDate(meeting.created_at), meetingClock(meeting.duration_ms)];
  if (data.recording) facts.pop();
  else if (data.transcribing) facts.push("Transcribing");
  else if (data.separating) facts.push("Telling speakers apart");
  else if (meeting.status === "incomplete") facts.push("Not fully transcribed");
  if (!meeting.system_audio) facts.push("Microphone only");
  $("meeting-meta").textContent = facts.join(" · ");
  $("meeting-problem").textContent = meeting.problem || "";
  $("meeting-problem").hidden = !meeting.problem;
  $("meeting-note").textContent = meeting.note || "";
  $("meeting-note").hidden = !meeting.note;
  $("meeting-transcribe").hidden = data.recording || data.transcribing || meeting.status !== "incomplete";
  const model = meetingState.data?.speaker_model;
  $("meeting-separate").hidden = !model?.installed || !meeting.system_audio || data.recording || data.transcribing || data.separating || !meeting.lines.length;
  $("meeting-live").hidden = !data.recording;
  $("meeting-tools").hidden = data.recording;

  const summarizing = meetingState.data?.summarizing === meeting.id;
  const summary = $("meeting-summary");
  summary.dataset.busy = String(summarizing);
  if (summarizing) summary.replaceChildren(el("p", "helper", "Writing the summary…"));
  else if (meeting.summary) summary.replaceChildren(meetingProse(meeting.summary));
  else summary.replaceChildren(el("p", "helper", summaryHint(meeting, data)));
  $("meeting-rewrite").hidden = data.recording || data.transcribing || summarizing || !meeting.lines.length || !meetingState.data?.can_assist;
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
    $("meeting-answer").hidden = true;
    $("meeting-question").value = "";
    $("meeting-request").value = "";
    const searched = meetingState.scrollTo !== null && meetingState.scrollTo !== undefined;
    showMeetingTab(searched ? "transcript" : data.recording ? "notes" : meeting.summary || summarizing ? "summary" : "transcript");
    $("meeting-tab-summary").scrollIntoView?.({ block: "nearest" });
  } else if (summarizing && !meetingState.wasSummarizing && !$("meeting-notes-panel").contains(document.activeElement)) {
    showMeetingTab("summary");
  }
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

function showAnswer(target, data) {
  const box = $(target);
  box.hidden = false;
  box.dataset.failed = String(data.failed);
  const text = el("div", "meeting-prose");
  text.append(data.failed ? el("p", "", data.text) : meetingProse(data.text));
  box.replaceChildren(el("strong", "", data.question), text);
}

function meetingAction(button) {
  const id = Number(button.dataset.id) || meetingState.open;
  switch (button.dataset.m) {
    case "start":
      if (meetingState.data?.config.consent_acknowledged) meetingSend("start");
      else $("meeting-consent").showModal();
      break;
    case "stop": saveMeetingNotes(); meetingSend("stop"); break;
    case "pause": meetingSend("pause"); break;
    case "resume": meetingSend("resume"); break;
    case "show_echoes": meetingSend("show_echoes", { id }); break;
    case "open":
      meetingState.scrollTo = button.dataset.start === undefined ? null : Number(button.dataset.start);
      meetingSend("open", { id });
      break;
    case "back": closeMeeting(); meetingSend("close"); break;
    case "transcribe": meetingSend("transcribe", { id }); break;
    case "separate": meetingSend("separate_speakers", { id }); break;
    case "export": meetingSend("export", { id, format: $("meeting-format").value }); break;
    case "show_exports": meetingSend("show_exports"); break;
    case "delete":
      askConfirmation("Delete this meeting?", "The recording, transcript, and summary are removed from this computer.", "Delete", () => meetingSend("delete", { id }));
      break;
    case "play": meetingSend("play", { id, start_ms: Number(button.dataset.start) }); break;
    case "stop_playback": meetingSend("stop_playback"); break;
    case "cancel_model": meetingSend("cancel_speaker_model"); break;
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
  });
}
["meeting-system", "meeting-ai", "meeting-speakers", "meeting-auto", "meeting-calls"].forEach((id) => $(id).addEventListener("change", saveMeetingOptions));

$("meeting-consent").addEventListener("close", () => {
  if ($("meeting-consent").returnValue !== "confirm") return;
  meetingSend("acknowledge_consent");
  meetingSend("start");
});

document.querySelector(".meeting-tabs").addEventListener("click", (event) => {
  const tab = event.target.closest("[data-tab]");
  if (tab) showMeetingTab(tab.dataset.tab);
});
document.querySelector(".meeting-tabs").addEventListener("keydown", (event) => {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
  if (!step) return;
  const tabs = ["summary", "notes", "transcript"];
  const next = tabs[(tabs.indexOf(meetingState.tab) + step + tabs.length) % tabs.length];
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
  meetingSend("summarize", { id: meetingState.open, request: $("meeting-request").value.trim() });
  $("meeting-request").value = "";
});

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

$("meeting-ask-all").addEventListener("submit", (event) => {
  event.preventDefault();
  const question = $("meeting-question-all").value.trim();
  if (question) meetingSend("ask", { id: null, question });
});
$("meeting-ask-one").addEventListener("submit", (event) => {
  event.preventDefault();
  const question = $("meeting-question").value.trim();
  if (question && meetingState.open) meetingSend("ask", { id: meetingState.open, question });
});

function scrollToLine() {
  if (meetingState.scrollTo === null || meetingState.scrollTo === undefined) return;
  const row = document.querySelector(`.meeting-line[data-start="${meetingState.scrollTo}"]`);
  meetingState.scrollTo = null;
  row?.scrollIntoView({ block: "center" });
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
        markTurns();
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
      $("meetings-link").click();
      if (data.ask_consent) $("meeting-consent").showModal();
      break;
    case "meeting_search": renderSearch(data); break;
    case "meeting_answer":
      showAnswer(data.id === null ? "meeting-answer-all" : "meeting-answer", data);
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
