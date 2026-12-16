"use strict";

// The Meetings view. It talks to Rust with `send("meeting", { request })` and listens for
// the meeting events by wrapping `window.hanasuReceive` from app.js.

const meetingState = {
  data: null,
  open: null,
  playing: null,
  playTimer: 0,
  searchTimer: 0,
  startAfterConsent: false,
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

function renderMeetings(data) {
  meetingState.data = data;
  const { config, recording } = data;
  $("meeting-system").checked = config.record_system_audio && data.system_audio.supported;
  $("meeting-system").disabled = !data.system_audio.supported || Boolean(recording);
  $("meeting-system-note").textContent = data.system_audio.note;
  $("meeting-meter-others").hidden = !data.system_audio.supported || !config.record_system_audio;
  $("meeting-speakers").checked = config.separate_speakers;
  $("meeting-ai").checked = config.ai_access;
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
  $("meeting-live").hidden = !recording;
  $("meeting-recorder-note").hidden = Boolean(recording);
  $("meeting-indicator").hidden = !recording;
  $("meetings-link").dataset.recording = String(Boolean(recording));
  if (recording) updateMeetingClock(recording.elapsed_ms);

  $("meeting-ask-all-hint").textContent = data.can_assist
    ? "Hanasu sends the most relevant parts of your meetings to the cleanup model you set up in Styles."
    : data.assist_hint;
  document.querySelectorAll(".meeting-ask button[type=submit]").forEach((button) => {
    button.disabled = !data.can_assist || data.thinking;
  });
  $("meeting-summarize").disabled = data.thinking;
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
  list.replaceChildren(...rows.map((row) => {
    const item = el("div", "row");
    const text = el("div", "row-text");
    const open = el("button", "row-open", meetingTitle(row));
    open.type = "button";
    open.dataset.m = "open";
    open.dataset.id = row.id;
    const facts = [meetingDate(row.created_at), meetingClock(row.duration_ms)];
    const status = meetingStatusText[row.status];
    if (status) facts.push(status);
    if (row.lines) facts.push(`${row.lines} ${row.lines === 1 ? "line" : "lines"}`);
    text.append(open, el("div", "helper", facts.filter(Boolean).join(" · ")));
    item.append(icon("people", "row-leading"), text);
    if (row.status === "recording") item.append(el("span", "meeting-dot"));
    return item;
  }));
}

function renderMeeting(data) {
  if (data.missing) {
    if (meetingState.open === data.id) closeMeeting();
    return;
  }
  const meeting = data.meeting;
  const switching = meetingState.open !== meeting.id;
  meetingState.open = meeting.id;
  meetingState.names = data.speaker_names;
  $("meetings-home").hidden = true;
  $("meeting-detail").hidden = false;
  if (switching || document.activeElement !== $("meeting-title")) $("meeting-title").value = meetingTitle(meeting);
  const facts = [meetingDate(meeting.created_at), meetingClock(meeting.duration_ms)];
  if (data.recording) facts.push("Recording");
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
  $("meeting-delete").disabled = data.recording;

  $("meeting-summary-panel").hidden = !meeting.summary;
  $("meeting-summary").textContent = meeting.summary || "";
  $("meeting-summarize").replaceChildren(icon("text"), meeting.summary ? "Summarize again" : "Summarize");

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
  }
  renderTranscript(meeting.lines, data.recording || data.transcribing);
}

function transcriptLine(line) {
  const row = el("div", "row meeting-line");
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
  markPlaying();
}

function closeMeeting() {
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
  box.replaceChildren(el("strong", "", data.question), el("p", "", data.text));
}

function meetingAction(button) {
  const id = Number(button.dataset.id) || meetingState.open;
  switch (button.dataset.m) {
    case "start":
      if (meetingState.data?.config.consent_acknowledged) meetingSend("start");
      else $("meeting-consent").showModal();
      break;
    case "stop": meetingSend("stop"); break;
    case "open":
      meetingState.scrollTo = button.dataset.start === undefined ? null : Number(button.dataset.start);
      meetingSend("open", { id });
      break;
    case "back": closeMeeting(); meetingSend("close"); break;
    case "summarize": meetingSend("summarize", { id }); break;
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
  });
}
["meeting-system", "meeting-ai", "meeting-speakers"].forEach((id) => $(id).addEventListener("change", saveMeetingOptions));

$("meeting-consent").addEventListener("close", () => {
  if ($("meeting-consent").returnValue !== "confirm") return;
  meetingSend("acknowledge_consent");
  meetingSend("start");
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
        data.lines.forEach((line) => list.append(transcriptLine(line)));
        const count = list.querySelectorAll(".meeting-line").length;
        $("meeting-line-count").textContent = `${count} ${count === 1 ? "line" : "lines"}`;
      }
      break;
    case "meeting_progress": {
      updateMeetingClock(data.elapsed_ms);
      data.levels.forEach((level, index) => { $(`meeting-level-${index}`).value = Math.min(1, Math.sqrt(level / 1000)); });
      break;
    }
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
