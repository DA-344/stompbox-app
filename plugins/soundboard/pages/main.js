// Runs in the background: plays sounds for hotkeys, and is what other plugins build on.
import { USUAL, moved, sorted, whatNow } from "./play.js";

const { sounds, storage, hotkeys } = stompbox;

/** What other plugins added, by "<plugin>/<id>". They add it again every time they start. */
const effects = new Map();
const actions = new Map();

// `values` has what each sound has for each effect: { [sound]: { [effect]: number } }
// `about` has the rest of what each sound has, see USUAL. `boards` are { id, name }.
const saved = { stopKeys: "", values: {}, about: {}, order: [], boards: [], ...(await storage.get()) };
let list = [];
let playing = [];
const paused = new Set();

const ID = /^[a-z][a-z0-9-]{0,39}$/;
const valueOf = (sound, key) => saved.values[sound]?.[key] ?? effects.get(key).default;
const keep = () => storage.set(saved);
const aboutOf = (sound) => ({ ...USUAL, ...saved.about[sound] });

async function refresh() {
  list = await sounds.list();
  await hotkeys.set([
    ...list.filter((s) => s.hotkey).map((s) => ({ id: s.id, keys: s.hotkey })),
    ...(saved.stopKeys ? [{ id: "stop", keys: saved.stopKeys }] : []),
  ]);
  stompbox.emit("changed");
}

async function find(id) {
  const sound = list.find((s) => s.id === id) ?? (await sounds.list()).find((s) => s.id === id);
  if (!sound) throw new Error("That sound is gone");
  return sound;
}

async function playSound(id, more) {
  const { volume } = await find(id);
  const { loop, stopOthers, muteOthers, muteVoice } = aboutOf(id);
  const options = { volume, pitch: 0, loop, muteOthers, muteVoice, ...more };
  for (const [key, { option }] of effects) options[option] += valueOf(id, key);
  if (stopOthers) await sounds.stop();
  paused.delete(id);
  await sounds.play(id, options);
}

/** A click or a hotkey, going down or up. */
async function press(id, down) {
  const what = whatNow(aboutOf(id).mode, down, playing.includes(id));
  if (what === "play") await playSound(id);
  if (what === "overlap") await playSound(id, { overlap: true });
  if (what === "loop") await playSound(id, { loop: true });
  if (what === "stop") await sounds.stop(id);
  if (what === "pause") {
    await sounds.pause(id);
    if (!paused.delete(id)) paused.add(id);
    stompbox.emit("changed");
  }
}

/** One combination of keys does one thing, so it's taken away from any other. */
async function freeKeys(keys, except) {
  if (!keys) return;
  if (saved.stopKeys === keys && except !== "stop") saved.stopKeys = "";
  for (const s of list) if (s.hotkey === keys && s.id !== except) await sounds.change({ ...s, hotkey: "" });
}

stompbox.provide({
  // For other plugins
  listSounds: () => sounds.list(),
  playSound: (id) => playSound(id),
  stopSound: (id) => sounds.stop(id),
  addSound: (name, audio) => sounds.add(name, audio),
  /** A slider for every sound: { id, label, min, max, step, default, unit, option }, where option is "pitch" or "volume". */
  addSoundEffect({ id, label, min, max, step = 1, default: start, unit = "", option }, plugin) {
    if (!ID.test(id) || !["pitch", "volume"].includes(option) || !(min < max) || !(start >= min && start <= max)) throw new Error("That isn't a sound effect");
    effects.set(`${plugin}/${id}`, { label: String(label), min, max, step, default: start, unit: String(unit), option });
    stompbox.emit("changed");
  },
  /** A button for every sound: { id, label, call }. `call` is a function your plugin offers, which gets the sound's id. */
  addSoundAction({ id, label, call }, plugin) {
    if (!ID.test(id)) throw new Error("That isn't an action");
    actions.set(`${plugin}/${id}`, { label: String(label), plugin, call: String(call) });
    stompbox.emit("changed");
  },

  // For its own page
  press,
  state: () => ({
    playing,
    paused: [...paused],
    boards: saved.boards,
    stopKeys: saved.stopKeys,
    effects: [...effects].map(([key, effect]) => ({ key, ...effect })),
    actions: [...actions].map(([key, { label }]) => ({ key, label })),
    sounds: sorted(list, saved.order).map((s) => ({ ...s, ...aboutOf(s.id), values: Object.fromEntries([...effects.keys()].map((key) => [key, valueOf(s.id, key)])) })),
  }),
  async change(id, change) {
    await freeKeys(change.hotkey, id);
    await sounds.change({ ...(await find(id)), ...change });
  },
  async setValue(id, key, value) {
    (saved.values[id] ??= {})[key] = value;
    await keep();
  },
  async setAbout(id, change) {
    saved.about[id] = { ...saved.about[id], ...change };
    await keep();
    stompbox.emit("changed");
  },
  /** Puts a sound where another one is. */
  async move(id, target) {
    saved.order = moved(sorted(list, saved.order).map((s) => s.id), id, target);
    await keep();
    stompbox.emit("changed");
  },
  async addBoard(name) {
    const id = String(Date.now());
    saved.boards.push({ id, name });
    await keep();
    stompbox.emit("changed");
    return id;
  },
  async renameBoard(id, name) {
    saved.boards.find((b) => b.id === id).name = name;
    await keep();
    stompbox.emit("changed");
  },
  /** Its sounds stay. */
  async removeBoard(id) {
    saved.boards = saved.boards.filter((b) => b.id !== id);
    for (const about of Object.values(saved.about)) if (about.board === id) about.board = "";
    await keep();
    stompbox.emit("changed");
  },
  async setStopKeys(keys) {
    await freeKeys(keys, "stop");
    saved.stopKeys = keys;
    await keep();
    await refresh();
  },
  async act(key, id) {
    const { plugin, call } = actions.get(key);
    await stompbox.plugin(plugin)[call](id);
  },
  async remove(id) {
    await sounds.remove(id);
    delete saved.values[id];
    delete saved.about[id];
    await keep();
  },
});

stompbox.on("hotkey", (id) => (id === "stop" ? sounds.stop() : press(id, true)));
stompbox.on("hotkey-up", (id) => id !== "stop" && press(id, false));
stompbox.on("sounds", refresh);
stompbox.on("playing", (now) => {
  playing = now;
  for (const id of paused) if (!now.includes(id)) paused.delete(id);
  stompbox.emit("playing", now);
});
await refresh();
