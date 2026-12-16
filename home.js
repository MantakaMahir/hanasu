"use strict";

const $ = (id) => document.getElementById(id);
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
// A fixed, speech-like level, so every visit draws the same voice.
const level = (n) => Math.abs(Math.sin(n * 1.7) * .6 + Math.sin(n * .63 + 1) * .4);
const bars = (count) => Array.from({ length: count }, () => document.createElement("i"));

// Hero: Hanasu transcribes when you let go, so the bars turn into words on release.
{
  const sentences = [
    "Can you move the design review to Thursday afternoon?",
    "Add a test for expired sessions, then refactor the login form.",
    "Thanks for the quick reply. The signed contract is attached.",
  ];
  const line = $("voice-line");
  const hold = $("voice-hold");
  const clock = $("pill-clock");
  const pillBars = bars(18);
  $("pill-bars").append(...pillBars);
  for (const id of ["voice-pill", "voice-hold", "voice-note"]) $(id).hidden = false;

  let next = 0;
  let timer;
  let lineBars = [];

  const draw = (text) => {
    line.setAttribute("aria-label", text);
    line.replaceChildren(...text.split(" ").map((word, index) => {
      const box = document.createElement("span");
      box.className = "word";
      box.ariaHidden = "true";
      box.style.setProperty("--i", index);
      const letters = document.createElement("span");
      letters.className = "text";
      letters.textContent = word;
      const voice = document.createElement("span");
      voice.className = "bars";
      voice.append(...bars(Math.max(2, word.length)));
      box.append(letters, voice);
      return box;
    }));
    lineBars = [...line.querySelectorAll(".bars i")];
  };

  const start = () => {
    clearInterval(timer);
    draw(sentences[next++ % sentences.length]);
    line.dataset.state = "speaking";
    let step = 0;
    timer = setInterval(() => {
      const at = step++;
      if (lineBars[at]) lineBars[at].style.height = `${.12 + level(at) * .95}em`;
      pillBars.forEach((bar, index) => { bar.style.height = `${2.5 + 21 * level(at - 18 + index) * (at - 18 + index >= 0)}px`; });
      clock.textContent = `0:0${Math.min(9, Math.floor(at * .045))}`;
    }, 45);
  };
  const finish = () => {
    if (line.dataset.state !== "speaking") return;
    clearInterval(timer);
    line.dataset.state = "written";
    pillBars.forEach((bar) => { bar.style.height = "2.5px"; });
  };

  let held = false;
  const press = () => { held = true; hold.dataset.held = ""; hold.textContent = "Release to write"; start(); };
  const release = () => {
    if (!held) return;
    held = false;
    delete hold.dataset.held;
    hold.textContent = "Hold to talk";
    finish();
    $("voice-live").textContent = line.getAttribute("aria-label");
  };
  hold.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    hold.setPointerCapture(event.pointerId);
    press();
  });
  hold.addEventListener("pointerup", release);
  hold.addEventListener("pointercancel", release);
  hold.addEventListener("blur", release);
  hold.addEventListener("contextmenu", (event) => event.preventDefault());
  const key = (event) => event.code === "Space" || event.key === "Enter";
  hold.addEventListener("keydown", (event) => {
    if (!key(event)) return;
    event.preventDefault();
    if (!event.repeat) press();
  });
  hold.addEventListener("keyup", (event) => {
    if (!key(event)) return;
    event.preventDefault();
    release();
  });
  // Screen readers and voice control send a click without a pointer.
  hold.addEventListener("click", (event) => { if (event.detail === 0) { press(); release(); } });

  // Play once on load, then leave it to the visitor.
  if (reduced.matches) {
    draw(sentences[next++]);
  } else {
    start();
    setTimeout(() => { if (!held) finish(); }, 2500);
  }
}

// How it works: the recorded voice.
for (const trace of document.querySelectorAll(".hm-trace")) {
  trace.append(...bars(30).map((bar, index) => {
    bar.style.height = `${6 + 74 * level(index) * Math.sin((index + 1) / 31 * Math.PI)}px`;
    return bar;
  }));
}

// App tour: each description becomes a button that shows its screen.
{
  const shot = $("tools-shot");
  const buttons = [...document.querySelectorAll("#tools-tabs .hm-tool")].map((item, index) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "hm-tool";
    button.ariaPressed = String(index === 0);
    const name = document.createElement("strong");
    name.textContent = item.querySelector("h3").textContent;
    const text = document.createElement("span");
    text.textContent = item.querySelector("p").textContent;
    button.append(name, text);
    button.addEventListener("click", () => {
      buttons.forEach((other) => { other.ariaPressed = String(other === button); });
      shot.src = `assets/app-${item.dataset.shot}.webp`;
      shot.alt = item.dataset.alt;
    });
    item.replaceWith(button);
    return button;
  });
}
