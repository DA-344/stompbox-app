import { pluginHost } from "./plugins.js";
import { drawScope } from "./scope.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const LANGUAGES = { en: "English", es: "Español", ca: "Català", fr: "Français", de: "Deutsch", it: "Italiano", "pt-BR": "Português (Brasil)" };

let { account, settings, status, app } = await invoke("load");
let mics = [];
let details = "";
let page = "board";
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

// Whole numbers for wide ranges, tenths for narrow ones.
const stepOf = (c) => (c.max - c.min > 20 ? 1 : 0.1);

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

/** What the voice goes through. The rest is installed, but off the board. */
const inChain = () => settings.board.filter((item) => item.onBoard && pluginOf(item.id));

function putOnBoard(id, onBoard) {
  settings.board.find((item) => item.id === id).onBoard = onBoard;
  set({});
}

function pedal(item, i) {
  const { name, color, pedal: { controls } } = pluginOf(item.id);
  const others = inChain();
  const move = (by) => {
    // Changes places with its neighbor, past those that are off the board.
    const board = [...settings.board];
    const [from, to] = [item, others[i + by]].map((it) => board.indexOf(it));
    [board[from], board[to]] = [board[to], board[from]];
    set({ board });
  };
  const tool = (text, label, disabled, onclick) => el("button", { className: "text-button", "aria-label": label, disabled, onclick }, text);
  return el("li", {},
    el("div", { className: `pedal ${color} ${item.on ? "on" : ""}` },
      el("div", { className: "knobs" }, ...controls.map((c) => knob(c, item))),
      el("div", { className: "pedal-name" }, name),
      el("div", { className: "foot" },
        el("span", { className: "light" }),
        el("button", {
          className: "switch", role: "switch", "aria-checked": item.on, "aria-label": t("{name} on", { name }),
          onclick: () => { item.on = !item.on; set({}); },
        })),
      el("div", { className: "pedal-tools" },
        tool(t("Left"), t("Move {name} earlier", { name }), i === 0, () => move(-1)),
        tool(t("Take off"), t("Take {name} off the board", { name }), false, () => putOnBoard(item.id, false)),
        tool(t("Right"), t("Move {name} later", { name }), i === others.length - 1, () => move(1)))));
}

// Kept between renders, so the picture doesn't start over.
const canvas = el("canvas", { "aria-hidden": true });
const pushLevels = drawScope(canvas);

function boardPage() {
  const shelf = account.plugins.filter((p) => !pluginOf(p.manifest.id) && !account.waiting.includes(p.manifest.id)).sort((a, b) => exists(b) - exists(a));
  const chain = el("ol", { className: `chain stage live ${settings.effects ? "" : "bypassed"}` },
    el("li", { className: "jack" }, t("Mic")),
    ...inChain().map(pedal),
    el("li", { className: "jack" }, t("Game")));
  return [
    status.installed
      ? el("section", { className: "stage scope" }, canvas,
          el("div", { className: "legend" }, legend("var(--surface-4)", t("Your voice")), legend("var(--glow)", t("What they hear"))))
      : setup(),
    ...problems(),
    updates(),
    chain,
    inChain().length === 0 && el("p", {}, t("Nothing between your mic and the game yet. Add a pedal to change how you sound.")),
    shelf.length > 0 && el("section", { className: "shelf" },
      el("h2", {}, t("Add plugins")),
      el("ul", {}, ...shelf.map((it) => [it, it.manifest]).map(([it, p]) => el("li", {},
        el("button", {
          disabled: !exists(it) || account.busy !== null, "aria-label": t("Add {name}", { name: p.name }), onclick: () => ask("install", p.id),
        }, el("span", { className: `mini ${p.color}` }), el("b", {}, p.name),
          el("small", {}, account.busy === p.id ? t("Downloading...") : exists(it) ? p.summary : t("Coming soon"))))))),
    yourPlugins(),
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

// Updates that were seen on the board don't get a dot any more.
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

function yourPlugins() {
  const mine = account.here.map((p) => p.manifest);
  const board = (id, name) => {
    const item = settings.board.find((it) => it.id === id);
    return item && (item.onBoard
      ? el("button", { className: "button small plain", "aria-label": t("Take {name} off the board", { name }), onclick: () => putOnBoard(id, false) }, t("Take off the board"))
      : el("button", { className: "button small", "aria-label": t("Put {name} on the board", { name }), onclick: () => putOnBoard(id, true) }, t("Put on the board")));
  };
  return mine.length > 0 && el("section", { className: "plugins" },
    el("h2", {}, t("Your plugins")),
    el("ul", {}, ...mine.map(({ id, name, version, pages }) => el("li", {},
      el("span", {}, el("b", {}, name), " ", el("span", { className: "muted" }, version)),
      ...pages.map((p) => el("button", { className: "button small plain", "aria-label": t("Open {name}", { name: p.title }), onclick: () => open(`${id}/${p.id}`) }, t("Open"))),
      board(id, name),
      el("button", { className: "text-button", disabled: account.busy !== null, "aria-label": t("Uninstall {name}", { name }), onclick: () => remove(id) }, t("Uninstall"))))));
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
dialog.addEventListener("cancel", () => dialog.dataset.about === "app" && invoke("cancel_update"));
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
  for (const plugin of status.broken.map((id) => pluginOf(id)).filter(Boolean)) {
    found.push(t("{name} crashed, so your voice goes past it. Switch it off and on to try again.", { name: plugin.name }));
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

function hotkey(id, title) {
  const input = el("input", { className: "keys", readOnly: true, value: settings.hotkeys[id] ?? "", placeholder: t("Press keys"), onfocus: () => choose(true), onblur: () => choose(false) });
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
  };
  return el("label", { className: "hotkey" }, title, input);
}

async function copyDetails(e) {
  const button = e.currentTarget;
  await navigator.clipboard.writeText(details);
  button.textContent = t("Copied");
  setTimeout(() => (button.textContent = t("Copy")), 2000);
}

function settingsPage() {
  const check = (key, title, hint, disabled = false) => el("label", { className: "check" },
    el("input", { type: "checkbox", checked: settings[key], disabled, onchange: (e) => set({ [key]: e.target.checked }) }),
    title, hint && el("small", {}, hint));
  const select = (value, options, onpick) => {
    const list = el("select", { onchange: (e) => onpick(e.target.value) }, ...options.map(([id, name]) => el("option", { value: id }, name)));
    list.value = value;
    return list;
  };
  const known = mics.some(([id]) => id === settings.mic) || settings.mic === null;
  const options = [["", t("Windows' default microphone")], ...mics, ...(known ? [] : [[settings.mic, t("Not connected")]])];
  return [
    ...problems(),
    el("div", { className: "settings" },
      el("h1", {}, t("Settings")),
      el("div", {},
        el("h2", {}, t("Sound")),
        el("label", {}, t("Your microphone"), select(settings.mic ?? "", options, (id) => set({ mic: id || null }))),
        check("defaultMic", t("Be the default microphone while Stompbox is open"), t("Apps that use the default one need no setting up. In others, choose Stompbox. Your own comes back when you quit."))),
      el("div", {},
        el("h2", {}, t("Hotkeys")),
        el("p", { className: "muted" }, t("They switch things on and off, also in games. Backspace clears one.")),
        hotkey("effects", t("Voice effects")), hotkey("monitor", t("Hear myself")), hotkey("muted", t("Mute")),
        ...inChain().map(({ id }) => hotkey(`pedal:${id}`, pluginOf(id).name))),
      el("div", {},
        el("h2", {}, t("In the background")),
        check("keepRunning", t("Keep running when I close the window"), t("Find it by the clock on the taskbar. Right-click it there to quit.")),
        check("autostart", t("Open when Windows starts")),
        check("startHidden", t("Open without a window when Windows starts"), null, !settings.autostart)),
      el("div", {},
        el("h2", {}, t("Updates")),
        el("p", {}, app.newest ? t("You have Stompbox {version}.", { version: app.current }) : t("You have Stompbox {version}, the newest one.", { version: app.current })),
        updateButton() && el("div", {}, updateButton()),
        check("autoUpdate", t("Install updates when I open Stompbox"), t("Never while you're using it."))),
      el("label", {}, t("Language"), select(language(), Object.entries(LANGUAGES), async (code) => {
        settings.language = code;
        await translate();
        set({});
      })),
      el("div", {},
        el("h2", {}, t("Account")),
        el("p", {}, t("Logged in as {name}.", { name: account.name })),
        el("div", {}, el("button", { className: "text-button", onclick: () => ask("logout") }, t("Log out")))),
      el("div", {},
        el("h2", {}, t("If something goes wrong")),
        el("p", { className: "muted" }, t("Send this along when you tell someone about a problem. It has nothing personal in it.")),
        el("pre", { className: "details" }, details),
        el("div", {}, el("button", { className: "button small plain", onclick: copyDetails }, t("Copy"))))),
  ];
}

function deck() {
  const key = (name, title, hint = "", className = "") => el("button", {
    className: `${className} ${settings[name] ? "on" : ""}`, "aria-pressed": settings[name], title: hint, onclick: () => set({ [name]: !settings[name] }),
  }, el("span", { className: "light" }), title);
  return [
    key("effects", t("Voice effects")),
    key("monitor", t("Hear myself"), t("Use headphones, or it will echo.")),
    key("muted", t("Mute"), "", "danger"),
  ];
}

function render() {
  // Everything is drawn again, so what has focus is found by where it was.
  const all = () => [...document.querySelectorAll("body > :not(dialog) :is(button, select, input, [tabindex])")];
  const focused = all().indexOf(document.activeElement);
  const [top, main, foot] = ["header", "main", "footer"].map((name) => document.querySelector(name));
  const scrolled = [main.scrollTop, document.querySelector(".chain")?.scrollLeft ?? 0];
  const tab = (id, title, dot) => el("button", { onclick: () => open(id), ...(page === id && { "aria-current": "page" }) }, title,
    dot && el("span", { className: "new-dot", role: "img", "aria-label": t("New version"), title: t("New version") }));
  const loggedIn = account.name !== null;
  top.hidden = foot.hidden = !loggedIn;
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
  if (!own && page !== "settings") page = "board";
  if (page === "board" && !document.hidden) {
    updateKeys().forEach((key) => seen.add(key));
    localStorage.seenUpdates = JSON.stringify([...seen].slice(-200));
  }
  top.replaceChildren(
    el("div", { className: "brand" }, el("img", { src: "icon.png", alt: "" }), "Stompbox"),
    el("nav", {}, tab("board", t("My board"), updateKeys().some((key) => !seen.has(key))),
      ...host.pages().map(({ key, title }) => tab(key, title)), tab("settings", t("Settings"))),
    updateButton() || "");
  foot.replaceChildren(...deck());
  askAboutNew();
  if (own) return;
  main.replaceChildren(...(page === "board" ? boardPage() : settingsPage()).filter(Boolean));
  main.scrollTop = scrolled[0];
  if (page === "board") document.querySelector(".chain").scrollLeft = scrolled[1];
  all()[focused]?.focus({ preventScroll: true });
}

async function open(id) {
  page = id;
  if (id === "settings") [mics, details] = await Promise.all([invoke("microphones").catch(() => []), invoke("details")]);
  render();
}

await listen("levels", ({ payload }) => {
  pushLevels(payload);
  document.querySelector(".live")?.style.setProperty("--level", Math.max(...payload.map(([, after]) => after)) ** 0.6);
});
await listen("status", ({ payload }) => {
  status = payload;
  render();
});
await listen("account", ({ payload }) => {
  account = payload;
  render();
});
await listen("app-update", ({ payload }) => {
  const { newest } = app;
  app = payload;
  showProgress();
  if (app.newest !== newest || app.progress === null) render();
});
// The board from the account, for example after changing it on the website.
await listen("board", ({ payload }) => {
  settings.board = payload;
  render();
});
await listen("settings", ({ payload }) => {
  // Mostly what this window just sent. Drawing it again would interrupt whoever is turning a knob.
  const same = ["effects", "muted", "monitor", "autostart"].every((key) => payload[key] === settings[key]);
  if (same) return;
  Object.assign(settings, { ...payload, board: settings.board });
  render();
});
// Again, because something may have changed before it was listening.
({ account, settings, status, app } = await invoke("load"));
await translate();
render();
if (app.progress !== null) showProgress();
