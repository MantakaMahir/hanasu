"use strict";

const $ = (id) => document.getElementById(id);
// A fixed, speech-like level, so every visit draws the same voice.
const level = (n) => Math.abs(Math.sin(n * 1.7) * .6 + Math.sin(n * .63 + 1) * .4);
const bars = (count) => Array.from({ length: count }, () => document.createElement("i"));

// Hero: a live example of Hanasu. The shortcut goes down, the pill listens while the
// spoken words appear, then clean text streams into the app. Scenes loop; tabs pick one.
if ($("demo")) {
  const stage = $("demo");
  const pill = $("pill");
  const app = $("app");
  const body = $("app-body");
  const appName = $("app-name");
  const said = $("said");
  const keys = $("keys");
  const time = $("pill-time");
  const tabs = [...$("demo-tabs").children];
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const ua = navigator.userAgent;
  const shortcut = /Macintosh/.test(ua) ? ["Ctrl", "Shift", "Space"] : /Linux|X11/.test(ua) && !/Android/.test(ua) ? ["Ctrl", "Shift", "F9"] : ["Ctrl", "Win"];
  keys.replaceChildren(...shortcut.map((name) => Object.assign(document.createElement("kbd"), { textContent: name })));
  const caps = [...keys.children];
  const bars = Array.from({ length: 22 }, () => document.createElement("i"));
  $("wave").append(...bars);

  const el = (tag, cls, html) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (html != null) node.innerHTML = html;
    return node;
  };
  // "{um}" marks words Hanasu drops while cleaning up.
  const SCENES = [
    {
      app: "Mail",
      said: "{um} can you move the design review to Thursday, {no wait,} Friday morning? {uh} I'll send the screenshots before lunch",
      text: "Can you move the design review to Friday morning? I’ll send the screenshots before lunch.",
      build() {
        const box = el("div", "mail");
        box.append(
          el("div", "mail-row", "<span>To</span><span class=\"chip\"><b>OC</b>Olivia Chen</span>"),
          el("div", "mail-row", "<span>Subject</span>Design review"),
        );
        const field = el("p", "field");
        box.append(field);
        return { box, field };
      },
    },
    {
      app: "Chat · #launch",
      said: "{okay so} the build is green {um} and we ship at five today",
      text: "The build is green, and we ship at 5 PM today.",
      build() {
        const box = el("div", "chat");
        const msg = (color, initials, name, at, text) => el("div", "msg", `<span class="av" style="background:${color}">${initials}</span><p><b>${name}</b><small>${at}</small><span>${text}</span></p>`);
        box.append(
          msg("#3F4BB5", "AM", "Alex Morgan", "4:02 PM", "Is the Mac build passing yet?"),
          msg("#2F9E78", "NR", "Nabila Rahman", "4:05 PM", "Tests are running now. One minute."),
        );
        const composer = el("div", "composer on");
        const field = el("span", "field");
        composer.append(field);
        box.append(composer);
        return {
          box,
          field,
          // Send the message once it's written.
          async done(id) {
            await sleep(700, id);
            composer.classList.remove("on");
            box.insertBefore(el("div", "msg sent", `<span class="av" style="background:#15161C">You</span><p><b>You</b><small>4:06 PM</small><span>${this.text}</span></p>`), composer);
            box.children[0].remove();
            field.replaceChildren(el("span", "hint", "Message #launch"));
          },
        };
      },
    },
    {
      app: "Editor · auth.ts",
      dark: true,
      said: "refactor the login handler to use async await {um} and add a test for the {uh} expired token case",
      text: "Refactor the login handler to use async/await, and add a test for the expired-token case.",
      build() {
        const box = el("div", "code");
        box.append(el("pre", "", [
          "<em>12</em>  <span class=\"k\">export function</span> <span class=\"f\">login</span>(req, res) {",
          "<em>13</em>    db.<span class=\"f\">findUser</span>(req.body.email).<span class=\"f\">then</span>((user) =&gt; {",
          "<em>14</em>      <span class=\"k\">if</span> (!user) <span class=\"k\">return</span> res.<span class=\"f\">status</span>(401).<span class=\"f\">end</span>();",
          "<em>15</em>      <span class=\"f\">checkToken</span>(user.token, <span class=\"s\">\"session\"</span>)",
          "<em>16</em>        .<span class=\"f\">then</span>(() =&gt; res.<span class=\"f\">json</span>(user));",
        ].join("\n")));
        const prompt = el("div", "prompt", "<small>Ask the assistant</small>");
        const field = el("p", "field");
        prompt.append(field);
        box.append(prompt);
        return { box, field };
      },
    },
    {
      app: "Hanasu · Meetings",
      meeting: true,
      build() {
        const box = el("div", "meet");
        box.append(el("div", "meet-head", "<b>Weekly sync</b><span class=\"rec\" id=\"rec\">REC 12:04</span>"));
        return { box };
      },
      lines: [
        ["Olivia", "#C2413E", "Can we lock the launch date today?"],
        ["Alex", "#3F4BB5", "Thursday works if design signs off Wednesday."],
        ["You", "#15161C", "Then Thursday it is. I’ll update the plan."],
      ],
      summary: ["Launch moves to Thursday, once design signs off Wednesday.", "You update the launch plan."],
    },
  ];

  let playing = !reduced;
  let visible = true;
  let scene = 0;
  let run = 0;
  let level = 0;
  let target = 0;
  let started = 0;
  let clock = 0;
  const sleep = (ms, id) => new Promise((done, stop) => setTimeout(() => (id === run ? done() : stop()), ms));

  // The waveform follows a smooth target level, so it rises and falls like a voice.
  const draw = (now) => {
    level += (target - level) * .12;
    bars.forEach((bar, i) => {
      const wobble = .5 + .5 * Math.sin(now / 140 + i * .9) * Math.sin(now / 330 + i * .37);
      const shape = Math.sin((i + .5) / bars.length * Math.PI);
      bar.style.transform = `scaleY(${Math.max(.1, Math.min(1, .1 + level * shape * (.35 + .75 * wobble)))})`;
    });
    if (started) {
      const s = Math.floor((now - started) / 1000);
      const text = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
      if (time.textContent !== text) time.textContent = text;
    }
    clock = requestAnimationFrame(draw);
  };
  const mode = (name) => {
    pill.classList.toggle("listening", name === "listening" || name === "meeting");
    pill.classList.toggle("thinking", name === "thinking");
    target = name === "listening" || name === "meeting" ? .8 : name === "thinking" ? .18 : 0;
    if (name === "listening" || name === "meeting") started = started || performance.now();
    else { started = 0; time.textContent = ""; }
  };
  const press = (down) => caps.forEach((cap, i) => setTimeout(() => cap.classList.toggle("down", down), down ? i * 70 : 0));

  const words = (text, box) => text.split(" ").map((word, i) => {
    const span = el("span", "w");
    span.textContent = (i ? " " : "") + word;
    box.append(span);
    return span;
  });
  const reveal = async (spans, gap, id, hold) => {
    for (const span of spans) {
      span.classList.add("in");
      await sleep(gap, id);
      if (hold) target = .55 + Math.random() * .4;
    }
  };

  const setTab = (index) => tabs.forEach((tab, i) => {
    tab.ariaPressed = String(i === index);
    const bar = tab.querySelector("i");
    bar.getAnimations().forEach((a) => a.cancel());
    bar.style.transform = "scaleX(0)";
  });
  const progress = (index, ms) => {
    const bar = tabs[index].querySelector("i");
    bar.animate([{ transform: "scaleX(0)" }, { transform: "scaleX(1)" }], { duration: ms, easing: "linear", fill: "forwards" });
  };

  const mount = (index) => {
    const data = SCENES[index];
    setTab(index);
    app.classList.toggle("dark", !!data.dark);
    appName.textContent = data.app;
    keys.classList.toggle("off", !!data.meeting);
    const parts = data.build();
    body.replaceChildren(parts.box);
    body.classList.remove("enter");
    void body.offsetWidth;
    body.classList.add("enter");
    said.classList.remove("on", "clean");
    mode("idle");
    press(false);
    return parts;
  };

  // The finished picture of a scene, for reduced motion and when paused.
  const still = (index) => {
    const data = SCENES[index];
    const parts = mount(index);
    body.classList.remove("enter");
    if (data.meeting) {
      for (const [who, color, text] of data.lines) parts.box.append(el("div", "line", `<b style="color:${color}">${who}</b><span>${text}</span>`));
      parts.box.append(el("div", "summary", `<small>Summary</small><ul>${data.summary.map((s) => `<li>${s}</li>`).join("")}</ul>`));
    } else {
      words(data.text, parts.field).forEach((span) => span.classList.add("in"));
      parts.field.append(el("span", "cursor"));
    }
  };

  const dictate = async (data, parts, id) => {
    const cursor = el("span", "cursor");
    parts.field.append(cursor);
    await sleep(700, id);
    press(true);
    await sleep(160, id);
    mode("listening");
    said.replaceChildren();
    const spoken = data.said.split(/\s+(?![^{]*\})/).map((chunk, i) => {
      const span = el("span", chunk.startsWith("{") ? "w um" : "w");
      span.textContent = (i ? " " : "") + chunk.replace(/[{}]/g, "");
      said.append(span);
      return span;
    });
    said.classList.add("on");
    await reveal(spoken, 170, id, true);
    await sleep(350, id);
    press(false);
    mode("thinking");
    said.classList.add("clean");
    await sleep(900, id);
    said.classList.remove("on");
    mode("idle");
    cursor.remove();
    const spans = words(data.text, parts.field);
    parts.field.append(cursor);
    await reveal(spans, 55, id);
    if (parts.done) await parts.done.call(data, id);
  };

  const meet = async (data, parts, id) => {
    await sleep(500, id);
    mode("meeting");
    for (const [who, color, text] of data.lines) {
      const line = el("div", "line", `<b style="color:${color}">${who}</b><span></span>`);
      parts.box.append(line);
      await reveal(words(text, line.querySelector("span")), 70, id, true);
      await sleep(500, id);
    }
    mode("thinking");
    await sleep(900, id);
    mode("idle");
    const card = el("div", "summary", "<small>Summary</small><ul></ul>");
    parts.box.append(card);
    for (const item of data.summary) {
      const li = el("li");
      card.querySelector("ul").append(li);
      await reveal(words(item, li), 45, id);
    }
  };

  const play = async (id) => {
    for (;;) {
      const data = SCENES[scene];
      const parts = mount(scene);
      const length = data.meeting ? 11000 : 1600 + data.said.split(" ").length * 170 + data.text.split(" ").length * 55 + 3400;
      progress(scene, length);
      const begun = performance.now();
      await (data.meeting ? meet(data, parts, id) : dictate(data, parts, id));
      await sleep(Math.max(1800, length - (performance.now() - begun)), id);
      scene = (scene + 1) % SCENES.length;
    }
  };

  const update = () => {
    run += 1;
    cancelAnimationFrame(clock);
    pill.setAttribute("aria-label", playing ? "Pause the example" : "Play the example");
    if (playing && visible && !document.hidden) {
      clock = requestAnimationFrame(draw);
      play(run).catch(() => {});
    } else {
      level = target = 0;
      bars.forEach((bar) => { bar.style.transform = "scaleY(.12)"; });
      still(scene);
    }
  };
  tabs.forEach((tab, i) => tab.addEventListener("click", () => { scene = i; update(); }));
  pill.addEventListener("click", () => { playing = !playing; update(); });
  document.addEventListener("visibilitychange", update);
  new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting === visible) return;
    visible = entry.isIntersecting;
    update();
  }).observe(stage);
  update();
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
