"use strict";

const $ = (id) => document.getElementById(id);
// A fixed, speech-like level, so every visit draws the same voice.
const level = (n) => Math.abs(Math.sin(n * 1.7) * .6 + Math.sin(n * .63 + 1) * .4);
const bars = (count) => Array.from({ length: count }, () => document.createElement("i"));

// Hero: sound travels into the pill and leaves it as writing.
{
  const path = $("voice-path");
  const textPath = document.querySelector("#tape-text textPath");
  const pill = $("pill");
  const gap = 15;
  const length = path.getTotalLength();
  const lines = Array.from({ length: Math.floor(length / gap) }, () => {
    const line = document.createElementNS("http://www.w3.org/2000/svg", "line");
    $("voice-bars").append(line);
    return line;
  });
  const pillBars = bars(13);
  pill.append(...pillBars);

  const sentence = `${textPath.textContent} Thanks for the quick reply, the signed contract is attached. Add a test for expired sessions, then refactor the login form. `;
  let period = 1;
  const measure = () => {
    textPath.textContent = sentence;
    period = $("tape-text").getComputedTextLength();
    textPath.textContent = sentence.repeat(Math.ceil(900 / period) + 1);
  };

  const draw = (distance) => {
    const shift = distance % gap;
    const first = Math.floor(distance / gap);
    lines.forEach((line, index) => {
      const at = index * gap + shift;
      const point = path.getPointAtLength(at);
      const before = path.getPointAtLength(Math.max(0, at - 1));
      const ahead = path.getPointAtLength(Math.min(length, at + 1));
      const angle = Math.atan2(ahead.y - before.y, ahead.x - before.x) * 180 / Math.PI;
      const half = 2 + 17 * level(index - first);
      line.setAttribute("y1", -half);
      line.setAttribute("y2", half);
      line.setAttribute("transform", `translate(${point.x} ${point.y}) rotate(${angle})`);
      line.setAttribute("opacity", Math.min(1, .25 + at / length));
    });
    pillBars.forEach((bar, index) => { bar.style.height = `${6 + 34 * level(distance / 22 + index)}px`; });
    textPath.setAttribute("startOffset", distance % period - period);
  };

  let distance = 400;
  let playing = !matchMedia("(prefers-reduced-motion: reduce)").matches;
  let visible = true;
  let frame = 0;
  let last = 0;
  const tick = (now) => {
    distance += Math.min(50, now - last) * .06;
    last = now;
    draw(distance);
    frame = requestAnimationFrame(tick);
  };
  const update = () => {
    cancelAnimationFrame(frame);
    pill.setAttribute("aria-label", playing ? "Pause animation" : "Play animation");
    if (playing && visible) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    }
  };
  pill.hidden = false;
  pill.addEventListener("click", () => { playing = !playing; update(); });
  new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; update(); }).observe($("ribbon"));
  measure();
  draw(distance);
  document.fonts.ready.then(() => { measure(); draw(distance); });
}

for (const box of document.querySelectorAll(".bars")) {
  box.append(...bars(18).map((bar, index) => {
    bar.style.height = `${6 + 46 * level(index)}px`;
    return bar;
  }));
}

// App tour: each description becomes a button that shows its screen.
{
  const shot = $("tour-shot");
  const buttons = [...document.querySelectorAll("#tour-tabs .tab")].map((item, index) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "tab";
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
