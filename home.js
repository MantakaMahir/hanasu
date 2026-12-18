"use strict";

const $ = (id) => document.getElementById(id);
// A fixed, speech-like level, so every visit draws the same voice.
const level = (n) => Math.abs(Math.sin(n * 1.7) * .6 + Math.sin(n * .63 + 1) * .4);
const bars = (count) => Array.from({ length: count }, () => document.createElement("i"));

// Hero: the pill listens, then the words appear. It shows dictation, a snippet, and a meeting.
if ($("demo")) {
  const pill = $("pill");
  const body = $("win-body");
  const title = $("win-title");
  const tabs = [...$("demo-tabs").children];
  const pillBars = bars(14);
  $("pill-bars").append(...pillBars);
  const scenes = [
    { title: "New message", head: "To: Olivia", lines: [{ text: "Can you move the design review to Thursday afternoon? I’ll send the new screenshots before lunch." }] },
    { title: "Checkout", head: "You say “my address”", lines: [{ text: "221 Harbour Street, Apt 4B, Portland, OR 97209", snippet: true }] },
    { title: "Weekly sync · Recording", head: "Transcript", lines: [
      { who: "You", text: "Let’s lock the launch date today." },
      { who: "Olivia", text: "Thursday works if design is done by Wednesday." },
      { who: "Summary", text: "Launch moves to Thursday. Design is due Wednesday.", note: true },
    ] },
  ];
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
  let playing = !matchMedia("(prefers-reduced-motion: reduce)").matches;
  let visible = true;
  let scene = 0;
  let run = 0;
  let frame = 0;
  const sleep = (ms, id) => new Promise((done, stop) => setTimeout(() => (id === run ? done() : stop()), ms));
  const listen = (on) => {
    cancelAnimationFrame(frame);
    pill.classList.toggle("idle", !on);
    const tick = (now) => {
      pillBars.forEach((bar, i) => { bar.style.height = `${4 + 20 * level(now / 90 + i)}px`; });
      frame = requestAnimationFrame(tick);
    };
    if (on) frame = requestAnimationFrame(tick);
    else pillBars.forEach((bar) => { bar.style.height = "4px"; });
  };
  const line = (item) => {
    if (!item.who) return el("p", item.snippet ? "win-text snip" : "win-text");
    const row = el("p", item.note ? "win-line sum" : "win-line");
    row.append(el("b", "", item.who), el("span"));
    return row;
  };
  const show = (index, full) => {
    scene = index;
    const { title: name, head } = scenes[index];
    tabs.forEach((tab, i) => { tab.ariaPressed = String(i === index); });
    title.textContent = name;
    body.replaceChildren(el("p", "win-head", head));
    if (full) for (const item of scenes[index].lines) {
      const row = line(item);
      (row.querySelector("span") || row).textContent = item.text;
      body.append(row);
    }
  };
  const play = async (id) => {
    for (;;) {
      show(scene, false);
      for (const item of scenes[scene].lines) {
        if (!item.note) { listen(true); await sleep(item.snippet ? 1200 : 1800, id); }
        listen(false);
        const row = line(item);
        const target = row.querySelector("span") || row;
        body.append(row);
        if (item.snippet || item.note) target.textContent = item.text;
        else for (const [n, word] of item.text.split(" ").entries()) {
          target.textContent += (n ? " " : "") + word;
          await sleep(70, id);
        }
        await sleep(600, id);
      }
      await sleep(2800, id);
      scene = (scene + 1) % scenes.length;
    }
  };
  const update = () => {
    run += 1;
    listen(false);
    pill.setAttribute("aria-label", playing ? "Pause animation" : "Play animation");
    if (playing && visible) play(run).catch(() => {});
    else show(scene, true);
  };
  tabs.forEach((tab, i) => tab.addEventListener("click", () => { scene = i; update(); }));
  pill.addEventListener("click", () => { playing = !playing; update(); });
  new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; update(); }).observe($("demo"));
}

for (const box of document.querySelectorAll(".bars")) {
  box.append(...bars(18).map((bar, index) => {
    bar.style.height = `${6 + 46 * level(index)}px`;
    return bar;
  }));
}

// App tour: each description becomes a button that shows its screen. On wide screens, scrolling
// through the section moves from one screen to the next.
if ($("tour-shot")) {
  const shot = $("tour-shot");
  const items = [...document.querySelectorAll("#tour-tabs .tab")];
  const track = document.querySelector(".tour-track");
  const grid = document.querySelector(".tour-grid");
  const wide = matchMedia("(min-width: 901px)");
  let current = 0;
  const select = (index) => {
    if (index === current) return;
    current = index;
    shots.forEach((img) => img.classList.remove("prev"));
    buttons.forEach((button, i) => { button.ariaPressed = String(i === index); });
    // The new screen fades in on top of the old one, so the panel never shows through.
    shots.forEach((img, i) => {
      img.classList.toggle("prev", img.classList.contains("on") && i !== index);
      img.classList.toggle("on", i === index);
    });
  };
  const range = () => track.offsetHeight - grid.offsetHeight;
  const buttons = items.map((item, index) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "tab";
    button.ariaPressed = String(index === 0);
    const name = document.createElement("strong");
    name.textContent = item.querySelector("h3").textContent;
    const text = document.createElement("span");
    const inner = document.createElement("span");
    inner.textContent = item.querySelector("p").textContent;
    text.append(inner);
    button.append(name, text);
    button.addEventListener("click", () => {
      if (!wide.matches) return select(index);
      scrollTo({ top: track.getBoundingClientRect().top + scrollY - parseFloat(getComputedStyle(grid).top) + range() * (index + .5) / items.length, behavior: "smooth" });
    });
    item.replaceWith(button);
    return button;
  });
  // All four screens sit on top of each other and cross-fade.
  shot.classList.add("on");
  const shots = items.map((item, index) => {
    if (index === 0) return shot;
    const img = shot.cloneNode();
    img.removeAttribute("id");
    img.loading = "eager";
    img.classList.remove("on");
    img.src = `assets/app-${item.dataset.shot}.webp`;
    img.alt = item.dataset.alt;
    shot.parentElement.append(img);
    return img;
  });
  addEventListener("scroll", () => {
    if (!wide.matches) return;
    const passed = parseFloat(getComputedStyle(grid).top) - track.getBoundingClientRect().top;
    const index = Math.floor(passed / range() * items.length);
    select(Math.min(items.length - 1, Math.max(0, index)));
  }, { passive: true });
}

// The menu blends into the page at the top and floats once the page scrolls.
{
  const nav = document.querySelector(".nav");
  const update = () => nav.classList.toggle("stuck", scrollY > 40);
  addEventListener("scroll", update, { passive: true });
  update();
}
