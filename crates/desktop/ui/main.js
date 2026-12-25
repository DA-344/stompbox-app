import { hat, inSeason, lights, lookOf } from "./christmas.js";
import { createGraph } from "./graph.js";
import { icon } from "./icons.js";
import * as lanes from "./lanes.js";
import { pluginHost } from "./plugins.js";
import { drawScope } from "./scope.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const LANGUAGES = { en: "English", es: "Español", ca: "Català", fr: "Français", de: "Deutsch", it: "Italiano", "pt-BR": "Português (Brasil)" };

let { account, settings, status, app, sharing } = await invoke("load");
let mics = [];
let outputs = [];
let details = "";
let page = "board";
/** Which part of the settings is open, and what the plugins page shows. */
let part = "audio";
let search = "";
let kind = "all";
let playing = [];
let texts = {};

// English is the source and the key, like on the website. locales/<code>.json has the rest.
const t = (text, values = {}) => (texts[text] ?? text).replace(/\{(\w+)\}/g, (all, key) => values[key] ?? all);

function language() {
  if (settings.language in LANGUAGES) return settings.language;
  const base = navigator.language.split("-")[0];
  return base === "pt" ? "pt-BR" : base in LANGUAGES ? base : "en";
}

async function translate() {
  const code = language();
  texts = code === "en" ? {} : await (await fetch(`locales/${code}.json`)).json();
  document.documentElement.lang = code;
  invoke("translate", { language: code, texts: [t("Open Stompbox"), t("Voice effects"), t("Mute"), t("Quit")] });
}

/** el("p", { className: "muted" }, "text", child) */
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key.startsWith("aria-") || key === "role") node.setAttribute(key, value);
    else node[key] = value;
  }
  node.append(...children.filter((child) => child != null && child !== false));
  return node;
}

// One at a time, because several on the way at once can arrive in any order. The last one always has the latest.
let saving = false;
let changed = false;
async function save() {
  changed = true;
  if (saving) return;
  saving = true;
  while (changed) {
    changed = false;
    await invoke("update", { settings }).catch(console.error);
  }
  saving = false;
}
const ask = (what, id = "") => invoke("ask", { what, id });
/** The version on this PC, which can be older than the store's. */
const pluginOf = (id) => account.here.find((p) => p.manifest.id === id)?.manifest;
const listed = (id) => account.plugins.find((p) => p.manifest.id === id);
const exists = (p) => !!(p.sha256 || p.pages);
const host = pluginHost(document.querySelector(".frames"), (key) => open(key));
function set(change) {
  Object.assign(settings, change);
  save();
  render();
}

// Whole numbers for wide ranges and things that are counted, tenths for the rest.
const stepOf = (c) => (c.max - c.min > 20 || !c.unit ? 1 : 0.1);

function knob(c, item) {
  const span = c.max - c.min;
  const step = stepOf(c);
  const output = el("output");
  const dial = el("div", {
    className: "dial", role: "slider", tabIndex: 0, "aria-label": c.label, "aria-orientation": "vertical", "aria-valuemin": c.min, "aria-valuemax": c.max,
  });
  const value = () => item.knobs[c.id] ?? c.default;
  const show = () => {
    const text = `${value()}${c.unit ? ` ${c.unit}` : ""}`;
    dial.style.setProperty("--turn", `${-135 + ((value() - c.min) / span) * 270}deg`);
    dial.setAttribute("aria-valuenow", value());
    dial.setAttribute("aria-valuetext", text);
    output.value = text;
  };
  const turn = (next) => {
    const rounded = Math.min(c.max, Math.max(c.min, Number((Math.round(next / step) * step).toFixed(1))));
    if (rounded === value()) return;
    item.knobs[c.id] = rounded;
    show();
    save();
  };
  let drag = null;
  dial.onpointerdown = (e) => {
    dial.setPointerCapture(e.pointerId);
    drag = { y: e.clientY, value: value() };
  };
  dial.onpointermove = (e) => drag && turn(drag.value + ((drag.y - e.clientY) / 160) * span);
  dial.onlostpointercapture = () => (drag = null);
  dial.ondblclick = () => turn(c.default);
  dial.onkeydown = (e) => {
    const next = {
      ArrowUp: value() + step, ArrowRight: value() + step, ArrowDown: value() - step, ArrowLeft: value() - step,
      PageUp: value() + span / 10, PageDown: value() - span / 10, Home: c.min, End: c.max,
    }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    turn(next);
  };
  show();
  return el("div", { className: "knob" }, dial, c.label, output);
}

/** The settings of one voice. */
let drawAgain = () => {};
function voiceSettings(source, id) {
  const { name } = pluginOf(id);
  const what = source === "mic" ? id : `${source}/${id}`;
  const content = () => el("div", { className: "settings" },
    hotkey(`pedal:${what}`, t("Switch on and off")),
    hotkey(`hold:pedal:${what}`, t("Only while you hold it"), t("If it's on, it's off meanwhile.")),
    el("div", {}, el("button", { className: "button small plain", onclick: () => { lanes.itemOf(settings, source, id).knobs = {}; set({}); } }, t("Reset the knobs"))));
  popup("voice", name, [content()], [t("Done")]);
  drawAgain = () => dialog.querySelector(".settings")?.replaceWith(content());
}
const gear = (source, id, name) => el("button", { className: "gear", title: t("Settings"), "aria-label": t("Settings of {name}", { name }), onclick: () => voiceSettings(source, id) }, icon("settings"));

function putOnBoard(id, onBoard) {
  if (onBoard) lanes.itemOf(settings, "mic", id).onBoard = true;
  else lanes.takeOff(settings, "mic", id);
  set({});
}

/** What's inside of a block, see graph.js. */
function pedal(source, item, grip, off) {
  const { name, color, pedal: { controls } } = pluginOf(item.id);
  return el("div", { className: `pedal ${color} ${item.on ? "on" : ""}` },
    gear(source, item.id, name), grip, off,
    el("div", { className: "knobs" }, ...controls.map((c) => knob(c, item))),
    el("div", { className: "foot" },
      el("span", { className: "light" }),
      el("div", { className: "pedal-name" }, name),
      el("button", {
        className: "switch", role: "switch", "aria-checked": item.on, "aria-label": t("{name} on", { name }),
        onclick: () => { item.on = !item.on; set({}); },
      })));
}

let late = false;
const graph = createGraph({
  el, t, pedal,
  settings: () => settings,
  change: (work) => { work(settings); set({}); },
  nameOf: (id) => pluginOf(id)?.name,
  changed: () => late && render(),
});

/** Where sound comes from. The last two only with a plugin that has something to do with them. */
function sources() {
  const uses = (permission) => account.here.some((p) => p.pages && p.manifest.permissions.includes(permission));
  return [
    { id: "mic", icon: "mic", title: t("Your voice") },
    uses("files") && { id: "sounds", icon: "pads", title: t("Your sounds") },
    uses("share") && { id: "programs", icon: "share", title: t("Other programs") },
  ].filter(Boolean);
}

// Kept between renders, so the picture doesn't start over.
const canvas = el("canvas", { "aria-hidden": true });
const pushLevels = drawScope(canvas);

/** What the effects on the page are for. */
let source = "mic";
function chooseVoice(id, alone = settings.oneVoice) {
  const before = lanes.chainOf(settings, source).some((item) => item.id === id);
  lanes.choose(settings, source, id, alone);
  // Another one comes after those that are there.
  if (!alone && !before) lanes.place(settings, source, id, source);
  set({});
}
const isOn = (item) => lanes.isOn(settings, source, item);
/** The hotkeys of the microphone don't say what they're for. */
const forSource = (name) => (source === "mic" ? name : `${name}:${source}`);

/** One that's being installed to be used at once. */
let wanted = null;
function chooseWanted() {
  const item = wanted && lanes.itemOf(settings, wanted.source, wanted.id);
  if (!item || !pluginOf(item.id)) return;
  const { id } = item;
  const on = lanes.isOn(settings, wanted.source, item);
  if (!on) lanes.choose(settings, wanted.source, id, settings.oneVoice);
  wanted = null;
  if (!on) set({});
}

/** Next to the voices: none of them, and any of them. */
function ownVoice() {
  const on = !lanes.boardOf(settings, source).some(isOn);
  const name = source === "mic" ? t("My voice") : t("No effect");
  return el("li", {},
    el("button", { className: `disc own ${on ? "on" : ""}`, title: t("Changes nothing."), "aria-label": name, "aria-pressed": on, onclick: () => {
      lanes.boardOf(settings, source).forEach((item) => (item.on = false));
      set({});
    } }, icon(sources().find(({ id }) => id === source).icon)),
    el("b", {}, name), hotkeyField(forSource("clean"), t("Add hotkey"), t("Hotkey for {name}", { name })));
}
function randomVoice() {
  const others = lanes.boardOf(settings, source).filter((item) => !isOn(item) && pluginOf(item.id));
  return el("li", {},
    el("button", { className: "disc own", title: t("Any of your voices."), "aria-label": t("Random"), disabled: !others.length, onclick: () => chooseVoice(others[Math.floor(Math.random() * others.length)].id, true) }, icon("dice")),
    el("b", {}, t("Random")), hotkeyField(forSource("random"), t("Add hotkey"), t("Hotkey for {name}", { name: t("Random") })));
}

/** Every voice there is, as something to click on. */
function voice({ manifest: p, ...it }) {
  const { id, name } = p;
  const item = lanes.itemOf(settings, source, id);
  const on = !!item && isOn(item);
  const click = () => {
    if (item) return chooseVoice(id);
    wanted = { source, id };
    ask("install", id);
  };
  const below = item ? hotkeyField(source === "mic" ? `pedal:${id}` : `pedal:${source}/${id}`, t("Add hotkey"), t("Hotkey for {name}", { name }))
    : el("small", {}, account.busy === id ? t("Downloading...") : exists(it) ? t("Install") : t("Coming soon"));
  return el("li", {},
    el("button", {
      className: `disc ${p.color} ${on ? "on" : ""}`, title: p.summary, disabled: !item && (!exists(it) || account.busy !== null || account.waiting.includes(id)), onclick: click,
      "aria-label": item ? t("{name} on", { name }) : t("Add {name}", { name }), ...(item && { "aria-pressed": on }),
    }, icon(id, "sound")),
    el("b", {}, name), below);
}

function boardPage() {
  const voices = account.plugins.filter((p) => p.manifest.pedal);
  const missing = voices.filter((p) => exists(p) && !pluginOf(p.manifest.id) && !account.waiting.includes(p.manifest.id));
  const rank = (p) => (pluginOf(p.manifest.id) ? 0 : exists(p) ? 1 : 2);
  const all = sources();
  if (!all.some(({ id }) => id === source)) source = "mic";
  const tab = ({ id, title }) => el("button", { onclick: () => { source = id; render(); }, ...(id === source && { "aria-current": "true" }) }, title);
  return [
    status.installed
      ? el("section", { className: "stage scope" }, canvas,
          el("div", { className: "legend" }, legend("var(--surface-4)", t("Your voice")), legend("var(--glow)", t("What they hear"))))
      : setup(),
    ...problems(),
    voices.length > 0 && el("section", { className: "voices" },
      el("div", { className: "row" }, el("h2", {}, t("Effects")),
        all.length > 1 && el("nav", { className: "tabs", "aria-label": t("What the effects are for") }, ...all.map(tab)),
        missing.length > 1 && el("button", { className: "button small plain", disabled: account.busy !== null, onclick: () => missing.forEach((p) => ask("install", p.manifest.id)) }, t("Install all of them ({n})", { n: missing.length })),
        el("label", { className: "only", title: t("Choosing a voice takes off the one you had. Without it, they add up.") },
          el("input", { type: "checkbox", checked: settings.oneVoice, onchange: (e) => set({ oneVoice: e.target.checked }) }), t("One at a time"))),
      el("ul", { className: settings.effects || source !== "mic" ? "" : "bypassed" }, ownVoice(), randomVoice(), ...voices.sort((a, b) => rank(a) - rank(b)).map(voice))),
    el("section", { className: "patch" }, el("h2", {}, t("My board")), graph.build(all, settings.board.length > 0)),
  ];
}

/** What stops working without a plugin, directly or through another one. */
function dependents(id) {
  const lost = new Set([id]);
  for (let before = 0; before !== lost.size;) {
    before = lost.size;
    for (const { manifest: m } of account.here) if (m.requires.some((r) => lost.has(r.id))) lost.add(m.id);
  }
  lost.delete(id);
  return [...lost];
}
const names = (ids) => new Intl.ListFormat(language()).format(ids.map((id) => pluginOf(id)?.name ?? listed(id)?.manifest.name ?? id));

function remove(id) {
  const lost = dependents(id);
  if (!lost.length) return ask("remove", id);
  popup("remove", t("Uninstall {name}?", { name: names([id]) }), [el("p", {}, t("These need it, so they go too: {names}.", { names: names(lost) }))],
    [t("Uninstall all"), () => ask("remove", id)], [t("Keep them")]);
}

// Updates that were seen on the plugins page don't get a dot any more.
const seen = new Set(JSON.parse(localStorage.seenUpdates ?? "[]"));
const updateKeys = () => account.updates.map((id) => `${id} ${listed(id)?.manifest.version}`);

function updates() {
  if (!account.updates.length) return null;
  const row = (id) => {
    const { name, version } = listed(id).manifest;
    return el("li", {}, el("span", {}, el("b", {}, name), " ", el("span", { className: "muted" }, `${pluginOf(id)?.version} → ${version}`)),
      el("button", { className: "button small", disabled: account.busy !== null, "aria-label": t("Update {name}", { name }), onclick: () => ask("update", id) },
        account.busy === id ? t("Downloading...") : t("Update")));
  };
  return el("section", { className: "plugins" },
    el("div", { className: "row" }, el("span", { className: "pill" }, t("New version")),
      account.updates.length > 1 && el("button", { className: "text-button", disabled: account.busy !== null, onclick: () => ask("update") }, t("Update all"))),
    el("ul", {}, ...account.updates.map(row)));
}

const KINDS = {
  all: () => true,
  here: (p) => !!pluginOf(p.manifest.id),
  voices: (p) => !!p.manifest.pedal,
  tools: (p) => !p.manifest.pedal,
};

function card({ manifest: m, ...it }) {
  const { id, name } = m;
  const here = pluginOf(id);
  const item = settings.board.find((other) => other.id === id);
  const waiting = account.waiting.includes(id);
  return el("li", {},
    el("span", { className: `tile ${m.color}` }, icon(id, m.pedal ? "sound" : "plugin")),
    el("div", {}, el("b", {}, name), " ", here && el("span", { className: "muted" }, here.version), el("p", {}, m.summary)),
    el("div", { className: "row" }, ...(here ? [
      ...here.pages.map((p) => el("button", { className: "button small plain", "aria-label": t("Open {name}", { name: p.title }), onclick: () => open(`${id}/${p.id}`) }, t("Open"))),
      item && (item.onBoard
        ? el("button", { className: "button small plain", "aria-label": t("Take {name} off the board", { name }), onclick: () => putOnBoard(id, false) }, t("Take off the board"))
        : el("button", { className: "button small", "aria-label": t("Put {name} on the board", { name }), onclick: () => putOnBoard(id, true) }, t("Put on the board"))),
      item && el("button", { className: "text-button", "aria-label": t("Settings of {name}", { name }), onclick: () => voiceSettings("mic", id) }, t("Settings")),
      el("button", { className: "text-button", disabled: account.busy !== null, "aria-label": t("Uninstall {name}", { name }), onclick: () => remove(id) }, t("Uninstall")),
    ] : [exists(it)
      ? el("button", { className: "button small", disabled: account.busy !== null || waiting, "aria-label": t("Add {name}", { name }), onclick: () => ask("install", id) }, account.busy === id ? t("Downloading...") : t("Install"))
      : el("span", { className: "muted" }, t("Coming soon"))]).filter(Boolean)));
}

function pluginsPage() {
  // One that's here but no longer in the store has to stay reachable.
  const all = [...account.plugins, ...account.here.filter((p) => !listed(p.manifest.id))].sort((a, b) => exists(b) - exists(a));
  const list = el("ul", { className: "cards" });
  const show = () => {
    const words = search.toLowerCase().split(/\s+/);
    const found = all.filter(KINDS[kind]).filter(({ manifest: m }) => words.every((word) => `${m.name} ${m.summary}`.toLowerCase().includes(word)));
    list.replaceChildren(...found.map(card));
    if (!found.length) list.append(el("li", { className: "nothing" }, t("Nothing found.")));
  };
  show();
  const field = el("input", { type: "text", value: search, placeholder: t("Search plugins"), "aria-label": t("Search plugins") });
  field.oninput = () => {
    search = field.value;
    show();
  };
  const chip = (id, title) => el("button", { "aria-pressed": kind === id, onclick: () => { kind = id; render(); } }, title);
  return [
    el("label", { className: "search" }, icon("search"), field),
    el("div", { className: "chips" }, chip("all", t("All")), chip("here", t("Installed")), chip("voices", t("Voices")), chip("tools", t("Sounds and tools"))),
    ...problems(),
    updates(),
    list,
  ];
}

/** For a new version of the app itself. */
const updateButton = () => app.newest && el("button", { className: "button small", disabled: app.progress !== null, onclick: () => invoke("install_update") }, t("Update to {version}", { version: app.newest }));

/** Over everything while the app gets its new version, as it's about to close. */
function showProgress() {
  const open = dialog.open && dialog.dataset.about === "app";
  if (app.progress === null) {
    if (open) dialog.close();
    if (app.failed) popup("app-failed", t("The update didn't work"), [el("p", {}, t("Stompbox still works as before. Try again in a while."))], [t("OK")]);
    app.failed = false;
    return;
  }
  if (!open) {
    if (dialog.open) dialog.close();
    asked = "";
    popup("app", t("Updating to {version}", { version: app.newest }), [
      el("p", {}, t("Stompbox closes and opens again by itself. Nobody hears you for a few seconds.")),
      el("progress", { max: 100, "aria-label": t("Downloading...") }),
    ], [t("Not now"), () => invoke("cancel_update")]);
    dialog.querySelector(".button").classList.add("plain");
  }
  dialog.querySelector("progress").value = app.progress;
}

const dialog = document.querySelector("dialog");
// Escape is another way to say no.
dialog.addEventListener("cancel", () => {
  if (dialog.dataset.about === "app") invoke("cancel_update");
  if (dialog.dataset.about === "news") sawNews();
});
/** Each of the buttons is [text, work]. The first is the main one. */
function popup(about, title, content, ...buttons) {
  if (dialog.open) return;
  dialog.dataset.about = about;
  dialog.replaceChildren(el("div", {}, el("h2", {}, title), ...content,
    el("div", { className: "row" }, ...buttons.map(([text, work], i) => el("button", {
      className: `button ${i ? "plain" : ""}`,
      onclick: () => {
        dialog.close();
        work?.();
      },
    }, text)))));
  dialog.showModal();
}

const changelog = await fetch("changelog.json").then((file) => file.json());
const versionOrder = (a, b) => a.localeCompare(b, "en", { numeric: true });
const sawNews = () => settings.lastVersion !== app.current && set({ lastVersion: app.current });
/** `list` is some of the changelog. The first version is in the title. */
function showChanges(about, list) {
  const points = ({ changes }) => el("ul", {}, ...(changes[language()] ?? changes.en).map((text) => el("li", {}, text)));
  popup(about, t("What's new in {version}", { version: list[0].version }), [
    el("div", { className: "changes", tabIndex: 0 }, ...list.flatMap((one, i) => [i > 0 && el("h3", {}, one.version), points(one)])),
  ], [t("OK"), sawNews]);
  // Not the list, which can also be scrolled with the keyboard.
  dialog.querySelector(".button").focus();
}
/** Once after every update, with the versions that were skipped. */
function showNews() {
  if (settings.lastVersion === app.current) return;
  const after = settings.lastVersion;
  const news = changelog.filter(({ version }) => versionOrder(version, app.current) <= 0 && (after ? versionOrder(version, after) > 0 : version === app.current));
  if (!settings.showChangelog || !news.length) return sawNews();
  showChanges("news", news);
}

/** Asks about what was added on the website. Closing it with Escape leaves the question for the next time. */
let asked = "";
function askAboutNew() {
  const about = account.waiting.join(" ");
  if (about !== asked && dialog.open && dialog.dataset.about === "new") dialog.close();
  if (!about) asked = "";
  if (!about || about === asked || account.busy !== null || dialog.open) return;
  asked = about;
  const news = account.waiting.map((id) => listed(id).manifest);
  popup("new", news.length === 1 ? t("{name} was added to your account", { name: news[0].name }) : t("{n} plugins were added to your account", { n: news.length }),
    [el("ul", {}, ...news.map((m) => el("li", {}, el("span", { className: `mini ${m.color}` }), el("b", {}, m.name), el("small", {}, m.summary)))),
      el("p", {}, t("Install on this PC? If you say no, it's removed from your account."))],
    [t("Install"), () => ask("accept")], [t("No, remove"), () => ask("decline")]);
}

function legend(color, text) {
  const mark = el("span", {}, text);
  mark.style.setProperty("--mark", color);
  return mark;
}

function setup() {
  return el("section", { className: "stage setup" },
    el("h1", {}, t("Stompbox needs its own microphone")),
    el("p", {}, t("Discord and games listen to it instead of yours. Windows asks for your permission once, and there's no restart.")),
    el("button", { className: "button", disabled: status.installing, onclick: () => invoke("add_microphone") },
      status.installing ? t("Adding it...") : t("Add the microphone")));
}

function problems() {
  const found = [];
  if (account.error) found.push(accountError());
  if (status.error) {
    const what = !status.installed ? t("The microphone couldn't be added.") : status.running ? "" : t("Can't hear your microphone. Trying again every few seconds.");
    found.push(`${what} ${status.error}`.trim());
  }
  if (status.running && lanes.isCut(settings, "mic")) found.push(t("Your voice isn't connected, so nobody hears you. Plug its cable in on your board."));
  for (const plugin of new Set(status.broken.map((key) => pluginOf(key.split("/")[1])).filter(Boolean))) {
    found.push(t("{name} crashed, so the sound goes past it. Switch it off and on to try again.", { name: plugin.name }));
  }
  return found.map((text) => el("p", { className: "notice", role: "alert" }, text));
}

const accountError = () => ({
  offline: t("Can't reach the Stompbox website. Check your internet connection and try again."),
  ended: t("You've been logged out. Log in again to continue."),
})[account.error] ?? account.error;

function loginPage() {
  return [
    el("img", { src: "icon.png", alt: "" }),
    el("h1", {}, account.connecting ? t("Continue in your browser") : t("Log in to Stompbox")),
    el("p", {}, account.connecting ? t("Log in with Discord there and choose Connect. This window follows by itself.") : t("Your plugins and your board come with your account.")),
    account.error && el("p", { className: "notice", role: "alert" }, accountError()),
    account.connecting
      ? el("button", { className: "text-button", onclick: () => ask("cancel") }, t("Cancel"))
      : el("button", { className: "button discord", onclick: () => ask("login") }, t("Log in with Discord")),
    updateButton(),
  ];
}

/** A hotkey from a keydown event, or null while only Ctrl, Alt or Shift are down. The same as in stompbox.js. */
function keysFrom(e) {
  if (["Control", "Shift", "Alt", "AltGraph", "Meta"].includes(e.key) || !e.code) return null;
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.code.replace(/^(Key|Digit)/, "")].filter(Boolean).join("+");
}

// Hotkeys wait while someone chooses one.
let choosing = false;
function choose(on) {
  if (on !== choosing) invoke("typing", { on });
  choosing = on;
}

function hotkeyField(id, placeholder = t("Press keys"), label) {
  const input = el("input", { className: "keys", readOnly: true, value: settings.hotkeys[id] ?? "", placeholder, onfocus: () => choose(true), onblur: () => choose(false), ...(label && { "aria-label": label }) });
  input.onkeydown = (e) => {
    if (e.key === "Tab") return;
    e.preventDefault();
    const keys = e.key === "Backspace" || e.key === "Delete" ? "" : keysFrom(e);
    if (keys === null) return;
    // One combination does one thing.
    const hotkeys = Object.fromEntries(Object.entries(settings.hotkeys).filter(([other, used]) => other !== id && used !== keys));
    if (keys) hotkeys[id] = keys;
    input.blur();
    set({ hotkeys });
    drawAgain();
  };
  return input;
}
const hotkey = (id, title, hint) => el("label", { className: "hotkey" }, el("span", {}, title, hint && el("small", {}, hint)), hotkeyField(id));

async function copyDetails(e) {
  const button = e.currentTarget;
  await navigator.clipboard.writeText(details);
  button.textContent = t("Copied");
  setTimeout(() => (button.textContent = t("Copy")), 2000);
}

const check = (key, title, hint, disabled = false) => el("label", { className: "check" },
  el("input", { type: "checkbox", checked: settings[key], disabled, onchange: (e) => set({ [key]: e.target.checked }) }),
  title, hint && el("small", {}, hint));

function select(value, options, onpick, label) {
  const list = el("select", { onchange: (e) => onpick(e.target.value), ...(label && { "aria-label": label }) }, ...options.map(([id, name]) => el("option", { value: id }, name)));
  list.value = value;
  return list;
}

/** The first one is whatever Windows uses. One that's unplugged stays chosen. */
function devices(key, all, usual, label) {
  const known = settings[key] === null || all.some(([id]) => id === settings[key]);
  return select(settings[key] ?? "", [["", usual], ...all, ...(known ? [] : [[settings[key], t("Not connected")]])], (id) => set({ [key]: id || null }), label);
}

/** Shows how loud one of the numbers in "levels" is. */
const meter = (level) => el("div", { className: "meter", "aria-hidden": true, level }, el("i"));

// What a volume goes back to after silencing it.
const loud = {};
function strip(key, level, iconName, title, device) {
  const most = key === "mic" ? 200 : 100;
  const output = el("output");
  const speaker = el("button", { className: "speaker" });
  const fader = el("input", { type: "range", min: 0, max: most, step: 1, "aria-label": t("Volume of {name}", { name: title }) });
  // The last one has a switch already, the big one below.
  const silent = () => (key === "out" ? settings.muted : settings.volumes[key] === 0);
  const show = () => {
    const value = settings.volumes[key];
    fader.value = value;
    fader.style.setProperty("--full", `${(value / most) * 100}%`);
    output.value = value;
    speaker.replaceChildren(icon(silent() ? "soundOff" : "sound"));
    speaker.classList.toggle("off", silent());
    speaker.setAttribute("aria-pressed", silent());
  };
  const turn = (value) => {
    settings.volumes[key] = value;
    show();
    save();
  };
  speaker.setAttribute("aria-label", t("Silence {name}", { name: title }));
  speaker.onclick = () => {
    if (key === "out") return set({ muted: !settings.muted });
    if (!silent()) loud[key] = settings.volumes[key];
    turn(silent() ? loud[key] ?? 100 : 0);
  };
  fader.oninput = () => turn(Number(fader.value));
  fader.ondblclick = () => turn(100);
  show();
  return el("div", { className: "strip" }, el("h3", {}, icon(iconName), title), device ?? el("span"), el("div", { className: "fader" }, meter(level), fader), el("div", { className: "strip-foot" }, speaker, output));
}

function amount(key, title, hint, extra) {
  const output = el("output");
  const show = () => (output.value = settings[key] ? `${settings[key]} %` : t("Off"));
  const input = el("input", { type: "range", min: 0, max: 100, step: 1, value: settings[key] });
  input.value = settings[key];
  input.oninput = () => {
    settings[key] = Number(input.value);
    show();
    save();
  };
  show();
  return el("label", {}, el("span", { className: "between" }, title, output), extra, input, el("small", {}, hint));
}

const PARTS = {
  audio: () => [
    el("div", { className: "audio-status" },
      el("span", { className: `dot ${status.running ? "on" : ""}` }),
      el("p", {}, status.running ? t("It's working. In Discord or your game, choose the microphone called Stompbox.") : t("Stompbox isn't listening right now.")),
      el("button", {
        className: "button small plain",
        onclick: () => set({ volumes: { mic: 100, voice: 100, sounds: 100, headphones: 100, out: 100 }, gate: 0, clean: 0, hearSounds: true }),
      }, t("Reset"))),
    el("div", { className: "mixer" },
      el("section", {}, el("h2", {}, t("Input")), strip("mic", 0, "mic", t("Microphone"), devices("mic", mics, t("Windows' default microphone"), t("Your microphone")))),
      el("section", { className: "two" }, el("h2", {}, t("Voices and sounds")), strip("voice", 2, "bleep", t("Voice")), strip("sounds", 3, "pads", t("Sounds"))),
      el("section", { className: "two" }, el("h2", {}, t("Output")), strip("headphones", 4, "headphones", t("Headphones"), devices("headphones", outputs, t("Windows' default output"), t("Your headphones"))), strip("out", 1, "people", t("What they hear")))),
    el("div", { className: "settings" },
      el("div", {},
        el("h2", {}, t("Noise")),
        amount("clean", t("Noise reduction"), t("Takes out fans, keyboards and hum. Your voice arrives 20 ms later while it's on.")),
        amount("gate", t("Noise gate"), t("Nothing goes through until your voice passes this point. Stay quiet, and put it just above what you see."), meter(0))),
      el("div", {},
        el("h2", {}, t("Audio")),
        check("hearSounds", t("Hear my own sounds"), t("The others always hear them.")),
        check("defaultMic", t("Be the default microphone while Stompbox is open"), t("Apps that use the default one need no setting up. In others, choose Stompbox. Your own comes back when you quit.")))),
  ],
  general: () => [el("div", { className: "settings" },
    el("div", {},
      el("h2", {}, t("Over your game")),
      check("overlay", t("Show my voice and sounds over the game"), t("It doesn't show over games in exclusive full screen. Choose borderless there.")),
      settings.overlay && el("label", {}, t("Where"), select(settings.corner, [["topLeft", t("Top left")], ["topRight", t("Top right")], ["bottomLeft", t("Bottom left")], ["bottomRight", t("Bottom right")]], (corner) => set({ corner })))),
    el("div", {},
      el("h2", {}, t("In the background")),
      check("keepRunning", t("Keep running when I close the window"), t("Find it by the clock on the taskbar. Right-click it there to quit.")),
      check("autostart", t("Open when Windows starts")),
      check("startHidden", t("Open without a window when Windows starts"), null, !settings.autostart)),
    el("div", {},
      el("h2", {}, t("Updates")),
      el("p", {}, app.newest ? t("You have Stompbox {version}.", { version: app.current }) : t("You have Stompbox {version}, the newest one.", { version: app.current })),
      updateButton() && el("div", {}, updateButton()),
      check("autoUpdate", t("Install updates when I open Stompbox"), t("Never while you're using it.")),
      check("showChangelog", t("Show what's new after an update")),
      el("div", {}, el("button", { className: "text-button", onclick: () => showChanges("changes", changelog) }, t("See the changes of every version")))),
    inSeason() && el("div", {}, el("h2", {}, t("Look")), check("christmas", t("Christmas look"), t("It goes away by itself on January 7."))),
    el("label", {}, t("Language"), select(language(), Object.entries(LANGUAGES), async (code) => {
      settings.language = code;
      await translate();
      set({});
    })))],
  hotkeys: () => [el("div", { className: "settings" },
    el("p", { className: "muted" }, t("They also work in games. Backspace clears one.")),
    el("div", {},
      el("h2", {}, t("Press once")),
      hotkey("effects", t("Voice effects")), hotkey("monitor", t("Hear myself")), hotkey("muted", t("Mute")),
      hotkey("hearSounds", t("Hear my own sounds")), hotkey("stop", t("Stop all sounds")), hotkey("overlay", t("Show or hide it over the game"))),
    el("div", {},
      el("h2", {}, t("While you hold them")),
      hotkey("hold:muted", t("Mute"), t("If you're muted, you can talk while you hold it.")),
      hotkey("hold:effects", t("Voice effects"), t("If they're off, they're on while you hold it.")),
      hotkey("bleep", t("Bleep"), t("A beep covers what you say."))),
    el("p", { className: "muted" }, t("Each voice has its own hotkeys in its settings.")))],
  account: () => [el("div", { className: "settings" },
    el("div", {},
      el("h2", {}, t("Account")),
      el("p", {}, t("Logged in as {name}.", { name: account.name })),
      el("div", {}, el("button", { className: "text-button", onclick: () => ask("logout") }, t("Log out")))),
    el("div", {},
      el("h2", {}, t("If something goes wrong")),
      el("p", { className: "muted" }, t("Send this along when you tell someone about a problem. It has nothing personal in it.")),
      el("pre", { className: "details" }, details),
      el("div", {}, el("button", { className: "button small plain", onclick: copyDetails }, t("Copy")))))],
};

function settingsPage() {
  const tab = (id, title) => el("button", { onclick: () => { part = id; open("settings"); }, ...(part === id && { "aria-current": "page" }) }, title);
  return [
    el("nav", { className: "tabs", "aria-label": t("Settings") }, tab("audio", t("Audio")), tab("general", t("General")), tab("hotkeys", t("Hotkeys")), tab("account", t("Account and help"))),
    ...problems(),
    ...PARTS[part](),
  ];
}

const bleep = (on) => invoke("bleep", { on });
// The button may have been drawn again since it went down.
for (const event of ["pointerup", "pointercancel", "blur"]) addEventListener(event, () => status.bleep && bleep(false));

const quiet = () => !playing.length && !sharing;
function showStop() {
  const button = document.querySelector(".dock .stop");
  if (button) button.disabled = quiet();
}
function stopSounds() {
  invoke("stop_sound", { id: null });
  invoke("stop_sharing");
}

/** Always within reach. */
function dock() {
  const key = (className, name, title, hint, props) => el("button", { className, title: hint ?? title, ...props }, el("span", {}, icon(name)), title);
  const onOff = (name, iconName, title, hint) => key(settings[name] ? "on" : "", iconName, title, hint, { "aria-pressed": settings[name], onclick: () => set({ [name]: !settings[name] }) });
  return [
    onOff("effects", "power", t("Voice effects")),
    onOff("monitor", "ear", t("Hear myself"), t("Use headphones, or it will echo.")),
    el("button", { className: `big live ${settings.muted ? "off" : ""}`, title: t("Mute"), "aria-label": t("Mute"), "aria-pressed": settings.muted, onclick: () => set({ muted: !settings.muted }) }, icon(settings.muted ? "micOff" : "mic")),
    key("stop", "stop", t("Stop sounds"), null, { disabled: quiet(), onclick: stopSounds }),
    key(status.bleep ? "on" : "", "bleep", t("Bleep"), t("Hold it, and a beep covers what you say."), {
      "aria-pressed": status.bleep,
      onpointerdown: () => bleep(true),
      onkeydown: (e) => [" ", "Enter"].includes(e.key) && !e.repeat && bleep(true),
      onkeyup: () => bleep(false),
    }),
  ];
}

document.querySelector(".snow").after(lights());
for (const event of ["focus", "blur"]) addEventListener(event, () => document.body.classList.toggle("away", !document.hasFocus()));

function render() {
  // Whatever is being dragged would be gone.
  late = graph.busy();
  if (late) return;
  const look = lookOf(settings);
  document.documentElement.dataset.look = look;
  host.dress(look);
  // Everything is drawn again, so what has focus is found by where it was.
  const all = () => [...document.querySelectorAll("body > :not(dialog) :is(button, select, input, [tabindex])")];
  const focused = all().indexOf(document.activeElement);
  const [rail, main, foot] = ["header", "main", "footer"].map((name) => document.querySelector(name));
  const scrolled = [main.scrollTop, graph.scroller()?.scrollLeft ?? 0];
  const dotted = (dot) => dot && el("span", { className: "new-dot", role: "img", "aria-label": t("New version"), title: t("New version") });
  const tab = (id, iconName, title, dot) => el("button", { onclick: () => open(id), ...(page === id && { "aria-current": "page" }) }, icon(iconName), title, dotted(dot));
  const loggedIn = account.name !== null;
  rail.hidden = foot.hidden = !loggedIn;
  main.classList.toggle("login", !loggedIn);
  host.run(account.here, language());
  const own = loggedIn && host.show(page);
  main.hidden = own;
  if (!loggedIn) {
    page = "board";
    if (dialog.open) dialog.close();
    main.replaceChildren(...loginPage().filter(Boolean));
    return;
  }
  // The plugin with this page may be gone.
  if (!own && !(page in PAGES)) page = "board";
  if (page === "plugins" && !document.hidden) {
    updateKeys().forEach((key) => seen.add(key));
    localStorage.seenUpdates = JSON.stringify([...seen].slice(-200));
  }
  rail.replaceChildren(
    el("img", { src: "icon.png", alt: "Stompbox" }), look ? hat() : "",
    el("nav", {},
      tab("board", "mic", t("Voice")),
      // Our own plugins' titles are translated here: t("Sounds"), t("Sound editor"), t("Share")
      ...host.pages().map(({ key, title }) => tab(key, key.split("/")[0], t(title))),
      tab("plugins", "plugin", t("Plugins"), updateKeys().some((key) => !seen.has(key)))),
    app.newest ? el("button", { className: "app-update", disabled: app.progress !== null, title: t("Update to {version}", { version: app.newest }), onclick: () => invoke("install_update") }, icon("update"), t("Update")) : "",
    tab("settings", "settings", t("Settings")));
  foot.replaceChildren(...dock());
  askAboutNew();
  if (own) return;
  main.replaceChildren(...PAGES[page]().filter(Boolean));
  main.scrollTop = scrolled[0];
  if (page === "board") {
    graph.scroller().scrollLeft = scrolled[1];
    graph.draw();
  }
  const again = all()[focused];
  again?.focus({ preventScroll: true });
  if (again?.type === "text") again.setSelectionRange(again.value.length, again.value.length);
}

const PAGES = { board: boardPage, plugins: pluginsPage, settings: settingsPage };

async function open(id) {
  if (page !== id) document.querySelector("main").scrollTop = 0;
  page = id;
  if (id === "settings") [mics, outputs, details] = await Promise.all([invoke("microphones").catch(() => []), invoke("outputs").catch(() => []), invoke("details")]);
  render();
}

await listen("levels", ({ payload }) => {
  pushLevels(payload);
  const loudest = [0, 1, 2, 3, 4, 5].map((i) => Math.max(...payload.map((level) => level[i])));
  for (const node of document.querySelectorAll(".live")) node.style.setProperty("--level", loudest[node.level ?? 1] ** 0.6);
  // From -60 to 0 dB, like the noise gate.
  for (const node of document.querySelectorAll(".meter")) node.style.setProperty("--level", Math.min(1, Math.max(0, 1 + Math.log10(loudest[node.level] || 1e-9) / 3)));
});
await listen("playing", ({ payload }) => {
  playing = payload;
  showStop();
});
await listen("sharing", ({ payload }) => {
  sharing = payload;
  showStop();
});
await listen("status", ({ payload }) => {
  status = payload;
  render();
});
await listen("account", ({ payload }) => {
  account = payload;
  chooseWanted();
  render();
});
await listen("app-update", ({ payload }) => {
  const { newest } = app;
  app = payload;
  showProgress();
  if (app.newest !== newest || app.progress === null) render();
});
// The boards after a hotkey, or after changing something on the website.
await listen("boards", ({ payload }) => {
  Object.assign(settings, payload);
  chooseWanted();
  render();
});
await listen("settings", ({ payload }) => {
  // Mostly what this window just sent. Drawing it again would interrupt whoever is turning a knob.
  const same = ["effects", "muted", "monitor", "hearSounds", "overlay", "autostart"].every((key) => payload[key] === settings[key]);
  if (same) return;
  const { board, soundsBoard, programsBoard, loose } = settings;
  Object.assign(settings, { ...payload, board, soundsBoard, programsBoard, loose });
  render();
});
// Again, because something may have changed before it was listening.
({ account, settings, status, app, sharing } = await invoke("load"));
host.startWith(sharing);
await translate();
render();
if (app.progress !== null) showProgress();
else showNews();
