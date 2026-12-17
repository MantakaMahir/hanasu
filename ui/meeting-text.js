"use strict";

// Text in the Meetings view: the small part of Markdown that summaries and answers use,
// editing a summary, finding words in a transcript, and copying. Used by meetings.js.

const proseParts = /(\*\*.+?\*\*|\[[\d:]+\]\(meeting\/\d+\/\d+\))/;

// Bold text, and times that open the moment in the meeting they come from.
function proseInline(target, value) {
  for (const part of value.split(proseParts).filter(Boolean)) {
    const source = part.match(/^\[([\d:]+)\]\(meeting\/(\d+)\/(\d+)\)$/);
    if (source) target.append(sourceButton(source[1], Number(source[2]), source[3]));
    else if (/^\*\*.+\*\*$/.test(part)) target.append(proseInline(el("strong"), part.slice(2, -2)));
    else target.append(part);
  }
  return target;
}

function sourceButton(time, id, start) {
  const row = meetingState.data?.meetings.find((item) => item.id === id);
  if (!row) return el("span", "meeting-source", time);
  const button = el("button", "meeting-source", time);
  button.type = "button";
  Object.assign(button.dataset, { m: "open", id, start });
  button.title = `Open ${meetingTitle(row)} at ${time}`;
  button.setAttribute("aria-label", button.title);
  return button;
}

// Headings, nested bullets, and paragraphs.
function meetingProse(text) {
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
      lists.at(-1).list.append(proseInline(el("li"), bullet[2]));
    } else {
      lists = [];
      out.append(heading ? el("h3", "", heading[1].replace(/\*\*/g, "")) : proseInline(el("p"), raw.trim()));
    }
  }
  return out;
}

// The edited summary as Markdown, which is how it is saved.
function proseMarkdown(root) {
  const blocks = [];
  const add = (text, before = "") => {
    const lines = text.split("\n").map((line) => line.replace(/\s+/g, " ").trim()).filter(Boolean);
    lines.forEach((line) => blocks.push(before + line));
  };
  const inline = (node) => [...node.childNodes].map((child) => {
    if (child.nodeType === Node.TEXT_NODE) return child.data.replace(/\s+/g, " ");
    if (child.nodeType !== Node.ELEMENT_NODE || /^[UO]L$/.test(child.tagName)) return "";
    if (child.tagName === "BR") return "\n";
    const text = inline(child);
    if (!/^(B|STRONG)$/.test(child.tagName) || !text.trim()) return text;
    const [, start, bold, end] = text.match(/^(\s*)([\s\S]*?)(\s*)$/);
    return `${start}**${bold.replace(/\*\*/g, "")}**${end}`;
  }).join("");
  const list = (node, depth) => {
    for (const child of node.children) {
      if (/^[UO]L$/.test(child.tagName)) {
        list(child, depth + 1);
        continue;
      }
      add(inline(child).replace(/\n/g, " "), `${"  ".repeat(depth)}- `);
      [...child.children].filter((item) => /^[UO]L$/.test(item.tagName)).forEach((item) => list(item, depth + 1));
    }
  };
  const walk = (node) => {
    let loose = el("p");
    const flush = () => {
      add(inline(loose));
      loose = el("p");
    };
    for (const child of [...node.childNodes]) {
      const tag = child.tagName || "";
      if (/^H[1-6]$/.test(tag)) {
        flush();
        if (blocks.length) blocks.push("");
        add(inline(child).replace(/\*\*|\n/g, ""), "## ");
        blocks.push("");
      } else if (/^[UO]L$/.test(tag)) {
        flush();
        list(child, 0);
        blocks.push("");
      } else if (/^(P|DIV)$/.test(tag)) {
        flush();
        walk(child);
        blocks.push("");
      } else {
        loose.append(child.cloneNode(true));
      }
    }
    flush();
  };
  walk(root);
  return blocks.join("\n").replace(/\n{3,}/g, "\n\n").trim();
}

// --- Editing the summary

const summaryEdit = { on: false, timer: 0, revision: 0 };

function editSummary() {
  const box = $("meeting-summary");
  if (!meetingState.summary) box.replaceChildren(el("p"));
  summaryEdit.on = true;
  box.contentEditable = "true";
  box.setAttribute("role", "textbox");
  box.setAttribute("aria-multiline", "true");
  box.setAttribute("aria-label", "Summary");
  document.execCommand("defaultParagraphSeparator", false, "p");
  showSummaryTools();
  box.focus();
}

// Saves what was typed. The edited text stays on the page until the next refresh.
function saveSummary() {
  clearTimeout(summaryEdit.timer);
  if (!summaryEdit.timer || !meetingState.open) return;
  summaryEdit.timer = 0;
  const text = proseMarkdown($("meeting-summary"));
  const parts = noteParts(text);
  const revision = ++summaryEdit.revision;
  parts.forEach((part, index) => meetingSend("save_summary", { id: meetingState.open, revision, part: index, parts: parts.length, text: part }));
  meetingState.summary = text;
}

function stopEditing() {
  if (!summaryEdit.on) return;
  saveSummary();
  summaryEdit.on = false;
  const box = $("meeting-summary");
  box.contentEditable = "false";
  ["role", "aria-multiline", "aria-label"].forEach((name) => box.removeAttribute(name));
  showSummaryTools();
}

function showSummaryTools() {
  $("meeting-edit-tools").hidden = !summaryEdit.on;
  if (summaryEdit.on) $("meeting-rewrite").hidden = true;
  $("meeting-edit").hidden = summaryEdit.on || !meetingState.canEdit;
  $("meeting-edit-label").textContent = meetingState.summary ? "Edit" : "Write it myself";
}

$("meeting-summary").addEventListener("input", () => {
  clearTimeout(summaryEdit.timer);
  summaryEdit.timer = setTimeout(saveSummary, 600);
});
$("meeting-summary").addEventListener("paste", (event) => {
  if (!summaryEdit.on) return;
  event.preventDefault();
  document.execCommand("insertText", false, event.clipboardData.getData("text/plain"));
});
// Keeps the selection while a formatting button is pressed.
$("meeting-edit-tools").addEventListener("mousedown", (event) => event.preventDefault());
$("meeting-edit-tools").addEventListener("click", (event) => {
  const format = event.target.closest("[data-format]")?.dataset.format;
  if (!format) return;
  $("meeting-summary").focus();
  if (format === "bold") document.execCommand("bold");
  if (format === "list") {
    const { anchorNode, anchorOffset, isCollapsed } = getSelection();
    const atEnd = isCollapsed && anchorOffset > 0 && anchorOffset === anchorNode.textContent.length;
    document.execCommand("insertUnorderedList");
    // Joining the list below moves the caret to the start of the line.
    const line = getSelection().anchorNode?.parentElement?.closest("#meeting-summary li");
    if (atEnd && line?.lastChild) getSelection().collapse(line.lastChild, line.lastChild.textContent.length);
  }
  if (format === "heading") {
    const inHeading = getSelection().anchorNode?.parentElement?.closest("#meeting-summary h3");
    document.execCommand("formatBlock", false, inHeading ? "p" : "h3");
  }
});

// --- Finding words in the transcript

const find = { at: 0 };

function markFound(scroll = false) {
  const words = $("transcript-find").value.trim();
  const pattern = words && new RegExp(words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "giu");
  const marks = [];
  for (const line of document.querySelectorAll("#meeting-transcript .meeting-line p")) {
    const text = line.textContent;
    const found = pattern ? [...text.matchAll(pattern)] : [];
    if (!found.length) {
      if (line.firstElementChild) line.textContent = text;
      continue;
    }
    const parts = [];
    let end = 0;
    for (const match of found) {
      const mark = el("mark", "", match[0]);
      marks.push(mark);
      parts.push(text.slice(end, match.index), mark);
      end = match.index + match[0].length;
    }
    line.replaceChildren(...parts, text.slice(end));
  }
  find.at = marks.length ? (find.at + marks.length) % marks.length : 0;
  marks[find.at]?.setAttribute("data-current", "");
  $("transcript-found").textContent = !words ? "" : marks.length ? `${find.at + 1} of ${marks.length}` : "Not found";
  if (scroll) marks[find.at]?.scrollIntoView({ block: "center" });
}

function clearFind() {
  $("transcript-find").value = "";
  find.at = 0;
}

$("transcript-find").addEventListener("input", () => {
  find.at = 0;
  markFound(true);
});
$("transcript-find").addEventListener("keydown", (event) => {
  if (event.key !== "Enter" || event.isComposing) return;
  event.preventDefault();
  find.at += event.shiftKey ? -1 : 1;
  markFound(true);
});

// --- Copying the open tab

function plainProse(text) {
  return text
    .replace(/\]\(meeting\/\d+\/\d+\)/g, "]")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\*\*/g, "");
}

function copyMeetingTab() {
  const { tab, lines, names, summary, open } = meetingState;
  let text = "";
  let html = "";
  if (tab === "summary" && summary) {
    saveSummary();
    text = plainProse(meetingState.summary);
    const box = el("div");
    box.append(meetingProse(meetingState.summary));
    html = box.innerHTML;
  } else if (tab === "notes") {
    text = $("meeting-notes").value.trim();
  } else if (tab === "transcript") {
    text = lines.map((line) => `[${meetingClock(line.start_ms)}] ${names[line.speaker] || line.speaker}: ${line.text}`).join("\n");
  } else if (tab === "ask") {
    const turns = askState.chats.find((chat) => chat.id === open)?.turns ?? [];
    text = turns.map((turn) => `${turn.question}\n\n${plainProse(turn.text)}`).join("\n\n");
  }
  if (!text) {
    showToast("There is nothing to copy here yet.");
    return;
  }
  // Rich text keeps headings and bullets in email and documents.
  const copied = html
    ? navigator.clipboard.write([new ClipboardItem({
      "text/plain": new Blob([text], { type: "text/plain" }),
      "text/html": new Blob([html], { type: "text/html" }),
    })]).catch(() => navigator.clipboard.writeText(text))
    : navigator.clipboard.writeText(text);
  copied.then(() => showToast("Copied."), () => showToast("Hanasu couldn’t reach the clipboard. Select the text and copy it instead.", true));
}
