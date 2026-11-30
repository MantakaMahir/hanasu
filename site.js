"use strict";

for (const button of document.querySelectorAll("[data-copy]")) {
  button.hidden = false;
  button.addEventListener("click", async () => {
    const code = document.getElementById(button.dataset.copy);
    try {
      await navigator.clipboard.writeText(code.textContent);
      button.textContent = "Copied";
    } catch {
      const selection = window.getSelection();
      const range = document.createRange();
      range.selectNodeContents(code);
      selection.removeAllRanges();
      selection.addRange(range);
      button.textContent = "Select and copy";
    }
    window.setTimeout(() => { button.textContent = "Copy command"; }, 2000);
  });
}

const hold = document.getElementById("demo-hold");
if (hold) {
  const status = document.getElementById("demo-status");
  const transcript = document.getElementById("demo-transcript");
  const sample = transcript.textContent.trim();
  hold.hidden = document.getElementById("demo-help").hidden = false;
  let recording = false;
  const start = () => {
    recording = true;
    status.textContent = "Listening…";
    transcript.textContent = "";
    hold.textContent = "Release to transcribe";
  };
  const finish = () => {
    if (!recording) return;
    recording = false;
    status.textContent = "Transcript ready";
    transcript.textContent = sample;
    hold.textContent = "Hold to try again";
  };
  hold.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    hold.setPointerCapture(event.pointerId);
    start();
  });
  hold.addEventListener("pointerup", finish);
  hold.addEventListener("pointercancel", finish);
  const activationKey = (event) => event.code === "Space" || event.key === "Enter";
  hold.addEventListener("keydown", (event) => {
    if (!activationKey(event)) return;
    event.preventDefault();
    if (!event.repeat) start();
  });
  hold.addEventListener("keyup", (event) => {
    if (!activationKey(event)) return;
    event.preventDefault();
    finish();
  });
  hold.addEventListener("blur", finish);
  hold.addEventListener("click", (event) => {
    if (event.detail === 0) {
      start();
      finish();
    }
  });
}
