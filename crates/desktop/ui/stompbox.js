// What plugins' pages have. They load it with <script src="../stompbox.js"></script>, and use `window.stompbox`.
// It only asks: ui/plugins.js answers, and decides what each plugin may do.
"use strict";
{
  const waiting = new Map();
  const listeners = new Map();
  let functions = {};
  let last = 0;

  const tell = (message) => parent.postMessage(message, "*");
  const ask = (what, ...args) => new Promise((resolve, reject) => {
    waiting.set(++last, { resolve, reject });
    tell({ ask: last, what, args });
  });
  const on = (from, name, listener) => {
    const key = `${from} ${name}`;
    listeners.set(key, [...(listeners.get(key) ?? []), listener]);
  };

  addEventListener("message", async ({ source, data }) => {
    if (source !== parent) return;
    if ("look" in data) return void (document.documentElement.dataset.look = data.look);
    if (data.reply) {
      const { resolve, reject } = waiting.get(data.reply);
      waiting.delete(data.reply);
      return "error" in data ? reject(new Error(data.error)) : resolve(data.value);
    }
    if (data.event) return (listeners.get(`${data.from} ${data.event}`) ?? []).forEach((listener) => listener(data.value));
    if (data.call) {
      try {
        if (!Object.hasOwn(functions, data.name)) throw new Error(`There's no function called ${data.name}`);
        tell({ answer: data.call, value: await functions[data.name](...data.args, data.caller) });
      } catch (error) {
        tell({ answer: data.call, error: String(error?.message ?? error) });
      }
    }
  });

  const query = new URLSearchParams(location.search);
  const id = location.pathname.split("/")[1];
  document.documentElement.lang = query.get("lang") ?? "en";
  document.documentElement.dataset.look = query.get("look") ?? "";

  // Hotkeys wait while someone types.
  const typing = () => tell({ typing: document.hasFocus() && !!document.activeElement?.matches("input:not([type=range], [type=checkbox], [type=file]), textarea, [contenteditable]") });
  for (const name of ["focusin", "focusout", "focus", "blur"]) addEventListener(name, () => setTimeout(typing));

  /** Another plugin: `await plugin("soundboard").playSound(id)`. It works with those yours needs, and those that need yours. */
  const plugin = (other) => new Proxy({ on: (name, listener) => on(other, name, listener) }, {
    get: (own, name) => own[name] ?? (typeof name === "string" && name !== "then" ? (...args) => ask("call", other, name, ...args) : undefined),
  });

  window.stompbox = {
    id,
    lang: document.documentElement.lang,
    /** For pages/main.js: what other plugins and your own pages can call. The last argument they get is the id of the caller. */
    provide: (own) => {
      functions = own;
      tell({ ready: true });
    },
    plugin,
    /** Your own functions from pages/main.js. */
    self: plugin(id),
    /** Tells your pages, and plugins connected to yours. They listen with `plugin(id).on(name, listener)`. */
    emit: (name, value) => tell({ emit: name, value }),
    /**
     * Things the app tells you: "sounds", "playing", "hotkey" (and "hotkey-up" when it's let go) and "open".
     * With the "share" permission also "sharing", and "share-level", from 0 to 1.
     */
    on: (name, listener) => on("stompbox", name, listener),
    /** Shows one of your pages, which gets `value` with "open". */
    openPage: (page, value) => ask("openPage", page, value),
    /** Remembers one value between runs, up to 1 MB as JSON. */
    storage: { get: () => ask("storage.get"), set: (value) => ask("storage.set", value) },
    /** The user's sounds: { id, name, hotkey, volume }. Needs the "files" permission. */
    sounds: {
      list: () => ask("sounds.list"),
      /** `audio` is any audio file as an ArrayBuffer, or a Float32Array with 48000 mono samples a second. */
      add: (name, audio) => ask("sounds.add", name, audio),
      change: (sound) => ask("sounds.change", sound),
      remove: (id) => ask("sounds.remove", id),
      /** A WAV file, as an ArrayBuffer. */
      read: (id) => ask("sounds.read", id),
      /**
       * For everyone, the user included. `volume` goes from 0 to 100, `pitch` is in semitones. With `loop` it goes on until
       * it's stopped, with `overlap` it plays over itself, and `muteOthers` and `muteVoice` silence the rest meanwhile.
       */
      play: (id, { volume = 100, pitch = 0, loop = false, overlap = false, muteOthers = false, muteVoice = false } = {}) =>
        ask("sounds.play", id, { volume, pitch, loop, overlap, muteOthers, muteVoice }),
      /** Pauses one, or goes on with it. Paused ones are still in "playing". */
      pause: (id) => ask("sounds.pause", id),
      /** Without an id, all of them. */
      stop: (id) => ask("sounds.stop", id),
    },
    /**
     * What other programs play, for everyone who hears the user. The user hears it from the program itself. Needs the
     * "share" permission, and Stompbox 0.6.
     */
    share: {
      /** The windows there are: { id, title, program }. The one in front comes first. */
      windows: () => ask("share.windows"),
      /** Pictures as ArrayBuffers, for a Blob with the type "image/bmp". Empty when there's none. 0 is the whole screen. */
      preview: (id) => ask("share.preview", id),
      icon: (id) => ask("share.icon", id),
      /** { id, title, program, volume, paused, muteVoice }, or null. "sharing" tells when it changes. */
      now: () => ask("share.now"),
      /** With 0, everything except calls. There's one at a time. `volume` goes from 0 to 100. Fails with "gone" if it closed. */
      start: (id, { volume = 100, paused = false, muteVoice = false } = {}) => ask("share.start", id, { volume, paused, muteVoice }),
      change: ({ volume, paused, muteVoice }) => ask("share.change", { volume, paused, muteVoice }),
      stop: () => ask("share.stop"),
    },
    /**
     * Sounds that people share on myinstants.com, to add with `sounds.add`. Needs the "network" permission, and Stompbox
     * 0.8. Both fail with "offline" when it can't be reached.
     */
    online: {
      /** Some of them: { file, name }. What's popular where the user lives, without a text. `page` goes from 1. */
      find: (text = "", page = 1) => ask("online.find", text, page),
      /** The sound, as an ArrayBuffer. */
      get: (file) => ask("online.get", file),
    },
    /** All your hotkeys at once: [{ id, keys: "Ctrl+1" }]. They arrive with "hotkey". Needs the "hotkeys" permission. */
    hotkeys: { set: (all) => ask("hotkeys.set", all) },
    /** A hotkey from a keydown event, like "Ctrl+Shift+1", or null while only Ctrl, Alt or Shift are down. */
    keysFrom: (e) => {
      if (["Control", "Shift", "Alt", "AltGraph", "Meta"].includes(e.key) || !e.code) return null;
      return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.code.replace(/^(Key|Digit)/, "")].filter(Boolean).join("+");
    },
    /** `t = translator({ es: { "Play": "Reproducir" } })`, then `t("Play")` or `t("{n} sounds", { n: 3 })`. */
    translator: (languages) => (text, values = {}) =>
      (languages[document.documentElement.lang]?.[text] ?? text).replace(/\{(\w+)\}/g, (all, key) => values[key] ?? all),
  };
}
