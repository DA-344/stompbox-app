import { languages } from "./texts.js";

const t = stompbox.translator(languages);
const main = stompbox.self;
const LOOK_EVERY = 2000;

let { how, now, works } = await main.state();
let windows = [];
/** "windows" or "desktop". */
let tab = "windows";
/** The id of what's chosen but not shared yet. 0 is the whole desktop. */
let chosen = null;
let starting = false;
let message = "";
/** Addresses of pictures, by window. null while there's none. */
const previews = new Map();
const icons = new Map();

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) key.includes("-") || key === "role" ? node.setAttribute(key, value) : (node[key] = value);
  node.append(...children.filter((child) => child != null && child !== false));
  return node;
}

/** Shows what went wrong instead of losing it. */
const attempt = (work) => async (...args) => {
  message = "";
  try {
    await work(...args);
  } catch (error) {
    message = error.message === "gone" ? t("That window has closed.") : t("Can't listen to that one: {why}", { why: error.message });
  }
  render();
};

const start = attempt(async (id) => {
  if (starting) return;
  starting = true;
  render();
  try {
    await main.start(id);
    chosen = null;
  } finally {
    starting = false;
  }
});

async function picture(kept, read, id) {
  const bytes = await read(id).catch(() => null);
  const old = kept.get(id);
  // An old picture is better than none, for one that was minimized meanwhile.
  if (!bytes?.byteLength) return old === undefined && kept.set(id, null);
  kept.set(id, URL.createObjectURL(new Blob([bytes], { type: "image/bmp" })));
  if (old) URL.revokeObjectURL(old);
}

/** One after the other, because each makes its window draw itself. */
async function takePictures(ids) {
  for (const id of ids) {
    if (id && !icons.has(id)) await picture(icons, stompbox.share.icon, id);
    await picture(previews, stompbox.share.preview, id);
    render();
  }
}

let looking = false;
async function look(again) {
  if (looking) return;
  looking = true;
  const before = JSON.stringify(windows);
  windows = await stompbox.share.windows().catch(() => windows);
  // The same order as before, or they would jump around while someone goes for one.
  const places = JSON.parse(before).map((w) => w.id);
  if (!again) windows.sort((a, b) => (places.indexOf(a.id) + 1 || 999) - (places.indexOf(b.id) + 1 || 999));
  const ids = [0, ...windows.map((w) => w.id)];
  for (const kept of [previews, icons]) {
    for (const [id, address] of kept) {
      if (ids.includes(id)) continue;
      if (address) URL.revokeObjectURL(address);
      kept.delete(id);
    }
  }
  if (chosen !== null && !ids.includes(chosen)) chosen = null;
  if (JSON.stringify(windows) !== before) render();
  await takePictures(again ? ids : ids.filter((id) => !previews.has(id)));
  looking = false;
}

const mark = (paused) => el("span", { className: `live-mark ${paused ? "paused" : ""}` }, paused ? t("Paused") : t("Live"));

function tile(id, title) {
  const [preview, icon] = [previews.get(id), icons.get(id)];
  return el("li", {}, el("button", {
    className: "window", title, "aria-pressed": chosen === id,
    onclick: () => { chosen = chosen === id ? null : id; render(); },
    ondblclick: () => start(id),
  },
  el("span", { className: "picture" },
    (preview || icon) && el("img", { src: preview ?? icon, alt: "", className: preview ? "" : "icon", draggable: false }),
    now?.id === id && mark(now.paused)),
  el("span", { className: "name" }, icon && el("img", { src: icon, alt: "" }), el("span", {}, title))));
}

function volume() {
  const output = el("output", {}, `${how.volume} %`);
  const input = el("input", { type: "range", min: 0, max: 100, step: 1, "aria-label": t("Volume") });
  input.value = how.volume;
  input.oninput = () => {
    output.value = `${input.value} %`;
    main.set({ volume: Number(input.value) });
  };
  return el("label", {}, el("span", {}, t("Volume"), output), input);
}

function keys() {
  const input = el("input", { className: "keys", readOnly: true, value: how.keys, placeholder: t("Press keys"), "aria-label": t("Hotkey") });
  input.onkeydown = (e) => {
    if (e.key === "Tab") return;
    e.preventDefault();
    const pressed = e.key === "Backspace" || e.key === "Delete" ? "" : stompbox.keysFrom(e);
    if (pressed === null) return;
    input.blur();
    main.set({ keys: pressed });
  };
  const does = el("select", { "aria-label": t("What the hotkey does"), onchange: () => main.set({ hold: does.value === "hold" }) },
    el("option", { value: "press" }, t("Pauses and goes on")), el("option", { value: "hold" }, t("Lets it through while held")));
  does.value = how.hold ? "hold" : "press";
  return el("label", {}, el("span", {}, t("Hotkey")), el("span", { className: "pair" }, input, does));
}

const nameOf = (id) => (id === 0 ? t("Entire desktop") : windows.find((w) => w.id === id)?.title);

function bar() {
  const other = chosen !== null && chosen !== now?.id;
  return el("section", { className: "bar" },
    el("div", { className: "now" },
      now ? mark(now.paused) : null,
      now ? el("b", {}, nameOf(now.id) ?? now.title) : el("b", {}, chosen === null ? t("Choose what everyone should hear.") : nameOf(chosen)),
      el("div", { className: "meter", "aria-hidden": true }, el("i")),
      other && el("button", { className: "button small", disabled: starting, onclick: () => start(chosen) }, now ? t("Share this instead") : t("Share")),
      now && el("button", { className: "button small plain", onclick: attempt(() => main.pause(!now.paused)) }, now.paused ? t("Go on") : t("Pause")),
      now && el("button", { className: "button small stop", onclick: attempt(() => main.stop()) }, t("Stop"))),
    el("div", { className: "how" },
      volume(),
      el("label", { className: "check" }, el("input", { type: "checkbox", checked: how.muteVoice, onchange: (e) => main.set({ muteVoice: e.target.checked }) }), t("Silence my voice meanwhile")),
      keys()),
    el("p", { className: "tip" }, t("Does it sound choppy in Discord? Turn off noise suppression in its voice settings, as it takes music for noise.")));
}

/** Whether something is held down, and whether there's something to draw afterwards. */
let down = false;
let later = false;
addEventListener("pointerdown", () => (down = true), true);
for (const event of ["pointerup", "pointercancel", "blur", "focusout"]) {
  addEventListener(event, () => {
    if (event !== "focusout") down = false;
    // After the click that comes with it.
    setTimeout(() => later && render(), 100);
  }, true);
}

function render() {
  if (!works) return document.body.replaceChildren(el("p", { className: "notice" }, t("This needs Stompbox 0.6 or later. Update it in the settings.")));
  // Someone may be using these. What they change is drawn when they're done.
  const active = document.activeElement;
  later = down || !!active?.matches("select:focus, input.keys:focus");
  if (later) return;
  const all = () => [...document.querySelectorAll("button, input, select")];
  const [focused, scrolled] = [all().indexOf(active), document.querySelector(".windows")?.scrollTop ?? 0];
  const choice = (id, title) => el("button", { "aria-pressed": tab === id, onclick: () => { tab = id; chosen = id === "desktop" ? 0 : null; render(); } }, title);
  document.body.replaceChildren(...[
    el("header", { className: "head" }, el("h1", {}, t("Share sound")),
      el("p", {}, tab === "windows" ? t("Everyone hears the whole program. In a browser, that's all of its tabs.") : t("Everyone hears all your programs except your calls and Stompbox itself."))),
    message ? el("p", { className: "notice", role: "alert" }, message) : null,
    el("section", { className: "pick" },
      el("div", { className: "tabs" }, choice("windows", t("Applications")), choice("desktop", t("Entire desktop"))),
      el("ul", { className: "windows" }, ...(tab === "desktop" ? [tile(0, t("Entire desktop"))]
        : windows.length ? windows.map((w) => tile(w.id, w.title)) : [el("li", { className: "nothing" }, t("Open the program or the video first, and it shows up here."))]))),
    bar(),
  ].filter(Boolean));
  document.querySelector(".windows").scrollTop = scrolled;
  if (focused >= 0) all()[focused]?.focus({ preventScroll: true });
}

main.on("changed", async () => {
  ({ how, now } = await main.state());
  render();
});
main.on("level", (level) => {
  // From -60 to 0 dB, like the app's meters.
  document.querySelector(".meter")?.style.setProperty("--level", now ? Math.min(1, Math.max(0, 1 + Math.log10(level || 1e-9) / 3)) : 0);
});

render();
if (works) {
  // A page that isn't shown has no size.
  let seen = false;
  setInterval(() => {
    const visible = innerWidth > 0 && !document.hidden;
    if (visible) look(!seen);
    seen = visible;
  }, LOOK_EVERY);
  seen = true;
  look(true);
}
