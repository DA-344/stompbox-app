import { languages } from "./texts.js";

const t = stompbox.translator(languages);
const main = stompbox.self;
const COLORS = ["bubblegum", "tangerine", "sun", "mint", "sky", "lilac"];

let state = await main.state();
let chosen = null;
let message = "";
let adding = 0;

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
    message = { "not-audio": t("That file has no sound this app can read."), "too-long": t("Sounds can be up to 10 minutes long.") }[error.message] ?? error.message;
  }
  render();
};

async function addFiles(files) {
  const failed = [];
  for (const file of files) {
    adding++;
    render();
    try {
      await main.addSound(file.name.replace(/\.[^.]*$/, ""), await file.arrayBuffer());
    } catch (error) {
      failed.push(error);
    }
    adding--;
  }
  if (failed.length) throw failed[0];
}

function keysField(value, label, onset) {
  const input = el("input", { className: "keys", readOnly: true, value: value || "", placeholder: t("Press keys"), "aria-label": label });
  input.onkeydown = (e) => {
    if (e.key === "Tab") return;
    e.preventDefault();
    const keys = e.key === "Backspace" || e.key === "Delete" ? "" : stompbox.keysFrom(e);
    if (keys === null) return;
    input.value = keys;
    input.blur();
    attempt(onset)(keys);
  };
  return input;
}

function slider(label, value, { min, max, step, unit }, onset) {
  const output = el("output", {}, `${value} ${unit}`);
  const input = el("input", { type: "range", min, max, step, value });
  input.oninput = () => (output.value = `${input.value} ${unit}`);
  input.onchange = () => attempt(onset)(Number(input.value));
  // `value` only sticks once the limits are there.
  input.value = value;
  return el("label", {}, el("span", {}, label, output), input);
}

function pad(s) {
  const playing = state.playing.includes(s.id);
  // From its id, so a sound keeps its color.
  const color = COLORS[parseInt(s.id.slice(0, 4), 16) % COLORS.length];
  return el("li", { className: `pad ${color} ${playing ? "playing" : ""} ${chosen === s.id ? "chosen" : ""}` },
    el("button", { className: "play", "aria-label": playing ? t("Stop {name}", s) : t("Play {name}", s), onclick: attempt(() => (state.playing.includes(s.id) ? main.stopSound(s.id) : main.playSound(s.id))) },
      el("span", { className: "name" }, s.name), s.hotkey ? el("kbd", {}, s.hotkey) : null),
    el("button", {
      className: "more", "aria-label": t("Settings for {name}", s), "aria-expanded": chosen === s.id,
      onclick: () => {
        chosen = chosen === s.id ? null : s.id;
        render();
      },
    }, "⋯"));
}

function panel(s) {
  const name = el("input", { value: s.name, maxLength: 40, onchange: attempt(() => main.change(s.id, { name: name.value })) });
  return el("section", { className: "panel", "aria-label": t("Settings for {name}", s) },
    el("label", {}, t("Name"), name),
    el("label", {}, t("Hotkey"), keysField(s.hotkey, t("Hotkey"), (hotkey) => main.change(s.id, { hotkey }))),
    slider(t("Volume"), s.volume, { min: 0, max: 100, step: 1, unit: "%" }, (volume) => main.change(s.id, { volume })),
    ...state.effects.map((e) => slider(e.label, s.values[e.key], e, async (value) => {
      await main.setValue(s.id, e.key, value);
      state = await main.state();
    })),
    el("div", { className: "row" },
      ...state.actions.map((a) => el("button", { className: "button small plain", onclick: attempt(() => main.act(a.key, s.id)) }, a.label)),
      el("button", { className: "text-button danger", onclick: attempt(() => main.remove(s.id)) }, t("Delete"))));
}

const picker = el("input", { type: "file", multiple: true, accept: "audio/*,video/*,.mp3,.wav,.ogg,.opus,.m4a,.flac", onchange: async () => {
  const files = [...picker.files];
  picker.value = "";
  await attempt(addFiles)(files);
} });
const add = (className) => el("button", { className, disabled: adding > 0, onclick: () => picker.click() }, adding ? t("Adding...") : t("Add sounds"));

function render() {
  const all = () => [...document.querySelectorAll("button, input")];
  const focused = all().indexOf(document.activeElement);
  const scrolled = document.querySelector(".pads")?.scrollTop ?? 0;
  const sound = state.sounds.find((s) => s.id === chosen);
  document.body.replaceChildren(
    el("header", { className: "row" },
      el("h1", {}, t("Sounds")),
      el("label", { className: "row stop" }, t("Stop everything with"), keysField(state.stopKeys, t("Stop everything with"), (keys) => main.setStopKeys(keys))),
      el("button", { className: "button plain", disabled: !state.playing.length, onclick: attempt(() => main.stopSound()) }, t("Stop")),
      state.sounds.length > 0 && add("button")),
    message ? el("p", { className: "notice", role: "alert" }, message) : el("p", { className: "muted" }, t("Everyone who hears you hears them, and so do you. Hotkeys also work in games.")),
    state.sounds.length
      ? el("div", { className: `board ${sound ? "" : "alone"}` }, el("ul", { className: "pads stage" }, ...state.sounds.map(pad)), sound && panel(sound))
      : el("section", { className: "stage empty" }, el("h2", {}, t("No sounds yet")), el("p", {}, t("Drop audio files here, or pick them. Voice messages and videos work too.")), add("button")));
  document.body.append(picker);
  const pads = document.querySelector(".pads");
  if (pads) pads.scrollTop = scrolled;
  all()[focused]?.focus({ preventScroll: true });
}

async function update() {
  state = await main.state();
  // Writing a name shouldn't be interrupted.
  if (!document.activeElement?.matches("input:not([readonly], [type=range], [type=file])")) render();
}
main.on("changed", update);
main.on("playing", (playing) => {
  state.playing = playing;
  update();
});

for (const name of ["dragover", "dragleave", "drop"]) {
  addEventListener(name, (e) => {
    e.preventDefault();
    document.body.classList.toggle("dropping", name === "dragover");
    if (name === "drop" && e.dataTransfer.files.length) attempt(addFiles)([...e.dataTransfer.files]);
  });
}
render();
