import { languages } from "./texts.js";

const t = stompbox.translator(languages);
const main = stompbox.self;
const COLORS = ["bubblegum", "tangerine", "sun", "mint", "sky", "lilac"];

let state = await main.state();
let chosen = null;
let message = "";
let adding = 0;
let board = "";
let search = "";
/** What's being looked for on the internet, or null while that isn't open. */
let online = null;
/** The one that's being moved somewhere else, or held down. */
let dragged = null;
let held = null;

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
    message = { "not-audio": t("That file has no sound this app can read."), "too-long": t("Sounds can be up to 10 minutes long."), offline: t("Can't reach the internet right now. Try again in a moment."), gone: t("That sound isn't there any more.") }[error.message] ?? error.message;
  }
  render();
};

async function addFiles(files) {
  const failed = [];
  for (const file of files) {
    adding++;
    render();
    try {
      const { id } = await main.addSound(file.name.replace(/\.[^.]*$/, ""), await file.arrayBuffer());
      if (board) await main.setAbout(id, { board });
    } catch (error) {
      failed.push(error);
    }
    adding--;
  }
  if (failed.length) throw failed[0];
}

function keysField(value, label, onset, placeholder = t("Press keys")) {
  const input = el("input", { className: "keys", readOnly: true, value: value || "", placeholder, "aria-label": label });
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

const letGo = () => {
  if (held) attempt((id) => main.press(id, false))(held);
  held = null;
};
for (const event of ["pointerup", "pointercancel", "blur"]) addEventListener(event, letGo);

function pad(s) {
  const playing = state.playing.includes(s.id);
  const paused = state.paused.includes(s.id);
  const hold = s.mode === "hold";
  // From its id, so a sound keeps its color.
  const color = COLORS[parseInt(s.id.slice(0, 4), 16) % COLORS.length];
  const down = () => {
    held = s.id;
    attempt(() => main.press(s.id, true))();
  };
  return el("li", {
    className: `pad ${color} ${playing ? "playing" : ""} ${paused ? "paused" : ""} ${chosen === s.id ? "chosen" : ""}`,
    // What's held down can't be moved at the same time.
    draggable: !hold,
    ondragstart: (e) => {
      dragged = s.id;
      e.dataTransfer.setData("text/plain", s.name);
    },
    ondragend: () => (dragged = null),
    ondragenter: (e) => dragged && dragged !== s.id && e.currentTarget.classList.add("over"),
    ondragleave: (e) => e.currentTarget.contains(e.relatedTarget) || e.currentTarget.classList.remove("over"),
    ondrop: () => {
      const id = dragged;
      dragged = null;
      if (id && id !== s.id) attempt(() => main.move(id, s.id))();
    },
  },
    el("button", {
      className: "play", "aria-label": t("Play {name}", s),
      ...(hold
        ? { onpointerdown: down, onkeydown: (e) => void ([" ", "Enter"].includes(e.key) && !e.repeat && down()), onkeyup: letGo }
        : { onclick: attempt(() => main.press(s.id, true)) }),
    }, s.emoji || s.name.slice(0, 2)),
    el("b", { title: s.name }, s.name),
    keysField(s.hotkey, t("Hotkey for {name}", s), (hotkey) => main.change(s.id, { hotkey }), t("Add hotkey")),
    el("button", {
      className: "more", "aria-label": t("Settings for {name}", s), "aria-expanded": chosen === s.id,
      onclick: () => {
        chosen = chosen === s.id ? null : s.id;
        render();
      },
    }, "⋯"));
}

function select(label, value, options, onset) {
  const list = el("select", { onchange: () => attempt(onset)(list.value) }, ...options.map(([id, name]) => el("option", { value: id }, name)));
  list.value = value;
  return el("label", {}, label, list);
}

function panel(s) {
  const name = el("input", { value: s.name, maxLength: 40, onchange: attempt(() => main.change(s.id, { name: name.value })) });
  // One emoji can be many characters long.
  const emoji = el("input", { className: "emoji", value: s.emoji, placeholder: "🎺", onchange: attempt(() => main.setAbout(s.id, { emoji: [...new Intl.Segmenter().segment(emoji.value.trim())][0]?.segment ?? "" })) });
  const check = (key, title) => el("label", { className: "check" }, el("input", { type: "checkbox", checked: s[key], onchange: (e) => attempt((on) => main.setAbout(s.id, { [key]: on }))(e.target.checked) }), title);
  const near = shown();
  const at = near.findIndex((other) => other.id === s.id);
  const move = (by, text) => el("button", { className: "text-button", disabled: !near[at + by], onclick: attempt(() => main.move(s.id, near[at + by].id)) }, text);
  return el("section", { className: "panel", "aria-label": t("Settings for {name}", s) },
    el("div", { className: "pair" }, el("label", {}, t("Name"), name), el("label", {}, "Emoji", emoji)),
    el("label", {}, t("Hotkey"), keysField(s.hotkey, t("Hotkey"), (hotkey) => main.change(s.id, { hotkey }))),
    slider(t("Volume"), s.volume, { min: 0, max: 100, step: 1, unit: "%" }, (volume) => main.change(s.id, { volume })),
    ...state.effects.map((e) => slider(e.label, s.values[e.key], e, async (value) => {
      await main.setValue(s.id, e.key, value);
      state = await main.state();
    })),
    select(t("Pressing it again"), s.mode, [["restart", t("Starts over")], ["stop", t("Stops")], ["pause", t("Pauses")], ["overlap", t("Plays over itself")], ["hold", t("Plays while you hold it")]], (mode) => main.setAbout(s.id, { mode })),
    s.mode !== "hold" && check("loop", t("Repeat until I stop it")),
    check("stopOthers", t("Stop the other sounds")),
    check("muteOthers", t("Silence the other sounds meanwhile")),
    check("muteVoice", t("Silence my voice meanwhile")),
    state.boards.length > 0 && select(t("Board"), s.board, [["", t("None")], ...state.boards.map((b) => [b.id, b.name])], (id) => main.setAbout(s.id, { board: id })),
    el("div", { className: "row" }, move(-1, t("Move back")), move(1, t("Move forward"))),
    el("div", { className: "row" },
      ...state.actions.map((a) => el("button", { className: "button small plain", onclick: attempt(() => main.act(a.key, s.id)) }, a.label)),
      el("button", { className: "text-button danger", onclick: attempt(() => main.remove(s.id)) }, t("Delete"))));
}

/** What's on the open board and fits the search. */
const shown = () => state.sounds.filter((s) => (!board || s.board === board) && s.name.toLowerCase().includes(search.toLowerCase()));

let naming = false;
function boards() {
  const tab = (id, name) => el("button", { "aria-pressed": board === id, onclick: () => {
    board = id;
    naming = false;
    render();
  } }, name);
  const open = state.boards.find((b) => b.id === board);
  const field = (value, label, done) => {
    const input = el("input", { value, maxLength: 24, placeholder: label, "aria-label": label });
    input.onkeydown = (e) => {
      if (e.key === "Enter") input.blur();
    };
    input.onblur = () => attempt(done)(input.value.trim());
    return input;
  };
  let fresh = null;
  if (naming) {
    fresh = field("", t("Name of the board"), async (name) => {
      naming = false;
      if (name) board = await main.addBoard(name);
      state = await main.state();
    });
    setTimeout(() => fresh.focus());
  }
  return el("div", { className: "tabs" },
    tab("", t("All")), ...state.boards.map((b) => tab(b.id, b.name)),
    fresh ?? el("button", { onclick: () => {
      naming = true;
      render();
    } }, t("+ New board")),
    open && el("span", { className: "row own" },
      field(open.name, t("Name of the board"), (name) => name && name !== open.name && main.renameBoard(open.id, name)),
      el("button", { className: "text-button danger", onclick: attempt(async () => {
        board = "";
        await main.removeBoard(open.id);
        state = await main.state();
      }) }, t("Delete the board"))));
}

const finder = el("input", { className: "find", type: "text" });
finder.oninput = () => {
  search = finder.value;
  fill();
};
const pads = el("ul", { className: "pads stage" });
function fill() {
  const found = shown();
  pads.replaceChildren(...found.map(pad));
  if (!found.length) pads.append(el("li", { className: "muted nothing" }, search ? t("Nothing found.") : t("Nothing on this board yet. Drop files here, or choose it in a sound's settings.")));
}

/** Opens the search, with what's popular until something is typed. */
function lookOnline(text = "") {
  online = { text, page: 0, found: [], more: false, busy: false, turn: (online?.turn ?? 0) + 1 };
  return nextPage();
}
async function nextPage() {
  const now = online;
  now.busy = true;
  render();
  try {
    const found = await stompbox.online.find(now.text, now.page + 1);
    now.page++;
    now.more = found.length > 0;
    now.found.push(...found.filter(({ file }) => !now.found.some((other) => other.file === file)));
  } finally {
    now.busy = false;
  }
}

// Only the user hears it, before they add it.
let speaker = null;
let trying = null;
const fetched = new Map();
async function fetchSound(file) {
  if (!fetched.has(file)) fetched.set(file, await stompbox.online.get(file));
  if (fetched.size > 40) fetched.delete(fetched.keys().next().value);
  // Decoding empties it, and so does sending it away.
  return fetched.get(file).slice(0);
}
function quiet() {
  trying?.node?.stop();
  trying = null;
}
async function tryOut(file) {
  const same = trying?.file === file;
  quiet();
  if (same) return;
  const now = (trying = { file });
  render();
  speaker ??= new AudioContext();
  try {
    const sound = await speaker.decodeAudioData(await fetchSound(file)).catch((error) => {
      throw error.name === "EncodingError" ? new Error("not-audio") : error;
    });
    // Another one was pressed meanwhile.
    if (trying !== now) return;
    now.node = speaker.createBufferSource();
    now.node.buffer = sound;
    const volume = speaker.createGain();
    volume.gain.value = 0.5;
    now.node.connect(volume).connect(speaker.destination);
    now.node.onended = () => {
      if (trying !== now) return;
      trying = null;
      render();
    };
    now.node.start();
  } catch (error) {
    if (trying === now) trying = null;
    throw error;
  }
}

const getting = new Set();
async function addOnline({ file, name }) {
  getting.add(file);
  render();
  try {
    const { id } = await main.addSound(name, await fetchSound(file));
    await main.setAbout(id, { from: file, ...(board && { board }) });
    state = await main.state();
  } finally {
    getting.delete(file);
  }
}

const wish = el("input", { type: "text", maxLength: 80 });
// Returning false from here would keep the key from being typed.
wish.onkeydown = (e) => {
  if (e.key === "Enter") attempt(lookOnline)(wish.value.trim());
};
let typed = 0;
wish.oninput = () => {
  clearTimeout(typed);
  typed = setTimeout(() => online && wish.value.trim() !== online.text && attempt(lookOnline)(wish.value.trim()), 600);
};

function results() {
  wish.placeholder = t("Search on the internet");
  wish.setAttribute("aria-label", t("Search on the internet"));
  const have = new Set(state.sounds.map((s) => s.from));
  const row = (sound, i) => el("li", { className: `found ${COLORS[i % COLORS.length]} ${trying?.file === sound.file ? "playing" : ""}` },
    el("button", { className: "try", "aria-label": t("Listen to {name}", sound), title: t("Only you hear it"), onclick: attempt(() => tryOut(sound.file)) }, trying?.file === sound.file ? "■" : "▶"),
    el("b", { title: sound.name }, sound.name),
    have.has(sound.file) ? el("span", { className: "muted" }, t("Added"))
      : el("button", { className: "button small", "aria-label": t("Add {name}", sound), disabled: getting.has(sound.file), onclick: attempt(() => addOnline(sound)) }, getting.has(sound.file) ? t("Adding...") : t("Add")));
  return el("section", { className: "online" },
    el("div", { className: "row" }, wish, el("button", { className: "button plain", onclick: () => {
      online = null;
      quiet();
      render();
    } }, state.sounds.length ? t("Back to my sounds") : t("Close"))),
    el("h2", {}, online.text ? t("Results") : t("Popular now")),
    el("ul", { className: "stage results" }, ...online.found.map(row),
      !online.found.length && el("li", { className: "muted nothing" }, online.busy ? t("Searching...") : t("Nothing found.")),
      online.more && el("li", { className: "nothing" }, el("button", { className: "button plain", disabled: online.busy, onclick: attempt(nextPage) }, online.busy ? t("Searching...") : t("Show more")))),
    el("p", { className: "muted" }, t("From myinstants.com, where anyone can upload sounds. The ones you add are saved on your PC.")));
}

const picker = el("input", { type: "file", multiple: true, accept: "audio/*,video/*,.mp3,.wav,.ogg,.opus,.m4a,.flac", onchange: async () => {
  const files = [...picker.files];
  picker.value = "";
  await attempt(addFiles)(files);
} });
const add = (className) => el("button", { className, disabled: adding > 0, onclick: () => picker.click() }, adding ? t("Adding...") : t("Add sounds"));

function render() {
  const all = () => [...document.querySelectorAll("button, input, select")];
  const focused = all().indexOf(document.activeElement);
  const scrolled = pads.scrollTop;
  const list = document.querySelector(".results")?.scrollTop ?? 0;
  const turn = document.querySelector(".results")?.turn;
  if (!state.boards.some((b) => b.id === board)) board = "";
  finder.placeholder = t("Search sounds");
  finder.setAttribute("aria-label", t("Search sounds"));
  fill();
  const sound = state.sounds.find((s) => s.id === chosen);
  document.body.replaceChildren(
    el("header", { className: "row" },
      el("h1", {}, t("Sounds")),
      state.sounds.length > 0 && !online && finder,
      el("label", { className: "row stop" }, t("Stop everything with"), keysField(state.stopKeys, t("Stop everything with"), (keys) => main.setStopKeys(keys))),
      el("button", { className: "button plain", disabled: !state.playing.length, onclick: attempt(() => main.stopSound()) }, t("Stop")),
      stompbox.online && !online && el("button", { className: "button plain", onclick: () => {
        wish.value = "";
        attempt(lookOnline)();
      } }, t("Find sounds")),
      state.sounds.length > 0 && add("button")),
    message ? el("p", { className: "notice", role: "alert" }, message) : online ? "" : state.sounds.length ? boards() : el("p", { className: "muted" }, t("Everyone who hears you hears them, and so do you. Hotkeys also work in games.")),
    online ? results() : state.sounds.length
      ? el("div", { className: `board ${sound ? "" : "alone"}` }, pads, sound && panel(sound))
      : el("section", { className: "stage empty" }, el("h2", {}, t("No sounds yet")), el("p", {}, t("Drop audio files here, or pick them. Voice messages and videos work too.")), el("div", { className: "row" }, add("button"),
          stompbox.online && el("button", { className: "button plain", onclick: attempt(() => lookOnline()) }, t("Find sounds")))));
  document.body.append(picker);
  pads.scrollTop = scrolled;
  const shownNow = document.querySelector(".results");
  if (shownNow) {
    shownNow.turn = online.turn;
    if (turn === online.turn) shownNow.scrollTop = list;
  }
  all()[focused]?.focus({ preventScroll: true });
}

async function update() {
  state = await main.state();
  // Writing a name shouldn't be interrupted.
  if (!document.activeElement?.matches("input:not([readonly], [type=range], [type=file], [type=checkbox], .find, .online input)")) render();
}
main.on("changed", update);
main.on("playing", (playing) => {
  state.playing = playing;
  update();
});

for (const name of ["dragover", "dragleave", "drop"]) {
  addEventListener(name, (e) => {
    e.preventDefault();
    document.body.classList.toggle("dropping", name === "dragover" && !dragged);
    if (name === "drop" && !dragged && e.dataTransfer.files.length) attempt(addFiles)([...e.dataTransfer.files]);
  });
}
render();
