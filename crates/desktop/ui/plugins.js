// Runs the plugins' pages, each in a frame that can't reach the app, the PC or the internet. They ask with messages (see
// stompbox.js), and this decides what they get.
import { toSamples } from "./audio.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const ROOT = "http://plugin.localhost";

/**
 * `box` holds the frames. `openPage(key)` hears when a plugin wants to show one.
 * Returns what the window needs to run them.
 */
export function pluginHost(box, openPage) {
  /** By key: "soundboard" for what runs in the background, "soundboard/sounds" for a page. */
  let frames = new Map();
  let plugins = new Map();
  let language = "en";
  let look = "";
  let running = "";
  /** What the others hear of other programs, if anything. */
  let sharing = null;
  const calls = new Map();
  let last = 0;

  const may = (plugin, permission) => {
    if (!plugins.get(plugin)?.permissions.includes(permission)) throw new Error(`plugin.json doesn't ask for "${permission}"`);
  };
  const needs = (a, b) => !!plugins.get(a)?.requires.some((r) => r.id === b);
  const connected = (a, b) => a === b || needs(a, b) || needs(b, a);
  const post = (frame, message) => frame.node.contentWindow?.postMessage(message, "*");

  /** To every frame of the plugins that `who` accepts. Those still loading get it afterwards. */
  function broadcast(from, event, value, who) {
    for (const frame of frames.values()) if (who(frame.plugin)) when(frame, () => post(frame, { from, event, value }));
  }
  // The limit is for plugins that never get ready.
  const when = (frame, work) => (frame.queue ? frame.queue.length < 500 && frame.queue.push(work) : work());
  function ready(frame) {
    const queue = frame.queue ?? [];
    frame.queue = null;
    queue.forEach((work) => work());
  }

  function add(key, plugin, address) {
    const node = document.createElement("iframe");
    node.sandbox = "allow-scripts";
    node.allow = "autoplay";
    node.hidden = true;
    node.src = `${ROOT}/${plugin}/${address}?lang=${language}&look=${look}`;
    const frame = { key, plugin, node, queue: [], background: key === plugin };
    frames.set(key, frame);
    // One in the background is ready once it has provided its functions.
    if (!frame.background) node.onload = () => ready(frame);
    box.append(node);
    return frame;
  }

  const CAN = {
    call(from, to, name, ...args) {
      if (!plugins.has(to) || !connected(from, to)) throw new Error(`${from} and ${to} aren't connected`);
      if (to !== from && !plugins.get(to).api.includes(name)) throw new Error(`${to} doesn't offer ${name}`);
      const frame = frames.get(to);
      return new Promise((resolve, reject) => {
        const call = ++last;
        const late = setTimeout(() => calls.has(call) && settle(call, { error: `${to} didn't answer` }), 20_000);
        calls.set(call, { frame, resolve, reject, late });
        when(frame, () => post(frame, { call, name, args, caller: from }));
      });
    },
    openPage(plugin, page, value) {
      const key = `${plugin}/${page}`;
      if (!show(key)) throw new Error(`There's no page called ${page}`);
      openPage(key);
      const frame = frames.get(key);
      when(frame, () => post(frame, { from: "stompbox", event: "open", value }));
    },
    "storage.get": (plugin) => invoke("plugin_data", { plugin }),
    "storage.set": (plugin, value) => invoke("save_plugin_data", { plugin, value: value ?? null }),
    "sounds.list": (plugin) => (may(plugin, "files"), invoke("sounds")),
    "sounds.add": (plugin, name, audio) => (may(plugin, "files"), addSound({ name, volume: 80, hotkey: "" }, audio)),
    "sounds.change": (plugin, { id, name, hotkey, volume }) => (may(plugin, "files"), invoke("change_sound", { sound: { id, name, hotkey, volume } })),
    "sounds.remove": (plugin, id) => (may(plugin, "files"), invoke("remove_sound", { id })),
    "sounds.read": (plugin, id) => (may(plugin, "files"), invoke("read_sound", { id })),
    "sounds.play": (plugin, id, { volume, pitch, loop, overlap, muteOthers, muteVoice }) => (may(plugin, "files"),
      invoke("play_sound", { id, how: { volume: volume / 100, pitch, looped: !!loop, overlap: !!overlap, muteOthers: !!muteOthers, muteVoice: !!muteVoice } })),
    "sounds.pause": (plugin, id) => (may(plugin, "files"), invoke("pause_sound", { id })),
    "sounds.stop": (plugin, id = null) => (may(plugin, "files"), invoke("stop_sound", { id })),
    "share.windows": (plugin) => (may(plugin, "share"), invoke("windows")),
    "share.preview": (plugin, id) => (may(plugin, "share"), invoke("window_preview", { id })),
    "share.icon": (plugin, id) => (may(plugin, "share"), invoke("window_icon", { id })),
    "share.now": (plugin) => (may(plugin, "share"), sharing),
    "share.start": (plugin, id, how) => (may(plugin, "share"), invoke("share", { id, how })),
    "share.change": (plugin, how) => (may(plugin, "share"), invoke("change_sharing", { how })),
    "share.stop": (plugin) => (may(plugin, "share"), invoke("stop_sharing")),
    "online.find": (plugin, text, page) => (may(plugin, "network"), invoke("find_sounds", { text: String(text), page, language })),
    "online.get": (plugin, file) => (may(plugin, "network"), invoke("online_sound", { file })),
    "hotkeys.set": (plugin, wanted) => (may(plugin, "hotkeys"), invoke("set_hotkeys", { plugin, wanted: wanted.map(({ id, keys }) => ({ id, keys })) })),
  };

  function settle(call, { value, error }) {
    const { resolve, reject, late } = calls.get(call);
    clearTimeout(late);
    calls.delete(call);
    if (error === undefined) resolve(value);
    else reject(new Error(error));
  }

  addEventListener("message", async ({ source, data }) => {
    const frame = [...frames.values()].find((f) => f.node.contentWindow === source);
    if (!frame || !data) return;
    if (data.ready && frame.background) ready(frame);
    else if ("typing" in data) invoke("typing", { on: data.typing === true });
    else if (typeof data.emit === "string") broadcast(frame.plugin, data.emit, data.value, (other) => connected(frame.plugin, other));
    else if (data.answer) calls.get(data.answer)?.frame === frame && settle(data.answer, data);
    else if (data.ask) {
      let reply;
      try {
        if (!Object.hasOwn(CAN, data.what)) throw new Error(`Stompbox can't do ${data.what}`);
        reply = { value: await CAN[data.what](frame.plugin, ...data.args) };
      } catch (error) {
        reply = { error: String(error?.message ?? error) };
      }
      post(frame, { reply: data.ask, ...reply });
    }
  });

  async function addSound(sound, audio, website) {
    const samples = await toSamples(audio);
    const about = encodeURIComponent(JSON.stringify({ sound: { ...sound, id: "", name: String(sound.name) }, website }));
    return invoke("add_sound", samples, { headers: { about } });
  }

  const has = (permission) => (plugin) => plugins.get(plugin).permissions.includes(permission);
  const [usesFiles, shares] = [has("files"), has("share")];
  listen("sharing", ({ payload }) => {
    sharing = payload;
    broadcast("stompbox", "sharing", sharing, shares);
  });
  listen("levels", ({ payload }) => {
    if (sharing) broadcast("stompbox", "share-level", Math.max(...payload.map((level) => level[5])), shares);
  });
  listen("sounds", () => broadcast("stompbox", "sounds", undefined, usesFiles));
  listen("playing", ({ payload }) => broadcast("stompbox", "playing", payload, usesFiles));
  listen("hotkey", ({ payload: { plugin, id, down } }) => broadcast("stompbox", down ? "hotkey" : "hotkey-up", id, (other) => other === plugin));
  let uploads = Promise.resolve();
  listen("uploaded", ({ payload }) => {
    // One after the other. One that's here by now is refused, so asking twice does no harm.
    uploads = uploads.then(async () => {
      for (const { id, ...sound } of payload) {
        try {
          await addSound(sound, await invoke("uploaded_sound", { id }), id);
        } catch (error) {
          console.error(`Couldn't add ${sound.name}:`, error);
        }
      }
    });
  });

  /** Makes a page's frame the first time, and shows only that one. */
  function show(key) {
    const [plugin, page] = key?.split("/") ?? [];
    const exists = !!plugins.get(plugin)?.pages.some((p) => p.id === page);
    if (exists && !frames.has(key)) add(key, plugin, `pages/${page}.html`);
    for (const frame of frames.values()) frame.node.hidden = frame.key !== key;
    box.hidden = !exists;
    return exists;
  }

  return {
    show,
    /** The look of the app, for all pages. They don't start again for it. */
    dress(now) {
      if (now === look) return;
      look = now;
      for (const frame of frames.values()) post(frame, { look });
    },
    /** What was shared before this window listened. */
    startWith: (now) => (sharing = now),
    /** `here` is every plugin on this PC. Starts them again when something changed. */
    run(here, lang) {
      const all = here.filter((p) => p.pages);
      const now = JSON.stringify([lang, all.map((p) => [p.manifest.id, p.pages])]);
      if (now === running) return;
      running = now;
      language = lang;
      for (const [plugin, { permissions }] of plugins) if (permissions.includes("hotkeys")) invoke("set_hotkeys", { plugin, wanted: [] });
      invoke("typing", { on: false });
      for (const call of [...calls.keys()]) settle(call, { error: "The plugin was started again" });
      frames = new Map();
      box.replaceChildren();
      plugins = new Map(all.map((p) => [p.manifest.id, p.manifest]));
      if (sharing && ![...plugins.keys()].some(shares)) invoke("stop_sharing");
      for (const plugin of plugins.keys()) add(plugin, plugin, "background.html");
    },
    pages: () => [...plugins.values()].flatMap((m) => m.pages.map((p) => ({ key: `${m.id}/${p.id}`, title: p.title }))),
  };
}
