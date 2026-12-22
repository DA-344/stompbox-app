// Runs in the background: plays sounds for hotkeys, and is what other plugins build on.
const { sounds, storage, hotkeys } = stompbox;

/** What other plugins added, by "<plugin>/<id>". They add it again every time they start. */
const effects = new Map();
const actions = new Map();

// `values` has what each sound has for each effect: { [sound]: { [effect]: number } }
const saved = { stopKeys: "", values: {}, ...(await storage.get()) };
let list = [];
let playing = [];

const ID = /^[a-z][a-z0-9-]{0,39}$/;
const valueOf = (sound, key) => saved.values[sound]?.[key] ?? effects.get(key).default;
const keep = () => storage.set(saved);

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

async function playSound(id) {
  const { volume } = await find(id);
  const options = { volume, pitch: 0 };
  for (const [key, { option }] of effects) options[option] += valueOf(id, key);
  await sounds.play(id, options);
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
  playSound,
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
  state: () => ({
    playing,
    stopKeys: saved.stopKeys,
    effects: [...effects].map(([key, effect]) => ({ key, ...effect })),
    actions: [...actions].map(([key, { label }]) => ({ key, label })),
    sounds: list.map((s) => ({ ...s, values: Object.fromEntries([...effects.keys()].map((key) => [key, valueOf(s.id, key)])) })),
  }),
  async change(id, change) {
    await freeKeys(change.hotkey, id);
    await sounds.change({ ...(await find(id)), ...change });
  },
  async setValue(id, key, value) {
    (saved.values[id] ??= {})[key] = value;
    await keep();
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
    await keep();
  },
});

stompbox.on("hotkey", (id) => (id === "stop" ? sounds.stop() : playSound(id)));
stompbox.on("sounds", refresh);
stompbox.on("playing", (now) => {
  playing = now;
  stompbox.emit("playing", now);
});
await refresh();
