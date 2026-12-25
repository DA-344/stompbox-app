// Shows how the user sounds right now over a game. It only looks, and nobody can click on it.
import { lookOf } from "./christmas.js";
import { icon } from "./icons.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
/** More don't fit. */
const MOST = 2;

let now;
let sounds = [];
let playing = [];

function line(name, className, text) {
  const node = document.createElement("p");
  const words = document.createElement("span");
  words.textContent = text;
  node.className = className;
  node.append(icon(name), words);
  return node;
}

function render() {
  const { settings, account, status, sharing } = now;
  const name = (id) => account.here.find((p) => p.manifest.id === id)?.manifest.name;
  const voices = settings.effects ? settings.board.filter((p) => p.on && p.onBoard && !settings.loose.includes(`mic/${p.id}`)).map((p) => name(p.id)).filter(Boolean) : [];
  const [icon, className] = status.bleep ? ["bleep", "bleep"] : settings.muted ? ["micOff", "off"] : ["mic", ""];
  document.documentElement.dataset.look = lookOf(settings);
  document.body.className = settings.corner.replace(/[A-Z]/, " $&").toLowerCase();
  document.body.replaceChildren(
    line(icon, className, voices.join(" + ") || "Stompbox"),
    ...(sharing && !sharing.paused ? [line("share", "sound", sharing.title || "Windows")] : []),
    ...sounds.filter((s) => playing.includes(s.id)).slice(0, MOST).map((s) => line("sound", "sound", s.name)));
}

async function load() {
  [now, sounds] = await Promise.all([invoke("load"), invoke("sounds")]);
  render();
}
for (const event of ["settings", "status", "account", "board", "sounds", "sharing"]) await listen(event, load);
await listen("playing", ({ payload }) => {
  playing = payload;
  render();
});
await load();
