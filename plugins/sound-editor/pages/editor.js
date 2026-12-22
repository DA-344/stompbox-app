import { RATE, edit, outline } from "./edit.js";
import { languages } from "./texts.js";

const t = stompbox.translator(languages);
const board = stompbox.plugin("soundboard");
const START = { fadeIn: 0, fadeOut: 0, volume: 100, even: false };
const SHORTEST = 0.02;

/** { name, samples, length } */
let sound = null;
let cut = { start: 0, end: 0, ...START };
let message = null;
let player = null;
let audio = null;

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) key.includes("-") || key === "role" ? node.setAttribute(key, value) : (node[key] = value);
  node.append(...children.filter((child) => child != null && child !== false));
  return node;
}
const say = (text, bad) => {
  message = text && { text, bad };
  render();
};

async function open(name, file) {
  stop();
  let read;
  try {
    read = await new OfflineAudioContext(1, 1, RATE).decodeAudioData(file);
  } catch {
    return say(t("That file has no sound this app can read."), true);
  }
  const samples = new Float32Array(read.length);
  for (let c = 0; c < read.numberOfChannels; c++) read.getChannelData(c).forEach((s, i) => (samples[i] += s / read.numberOfChannels));
  sound = { name: name.slice(0, 40), samples, length: samples.length / RATE };
  cut = { start: 0, end: sound.length, ...START };
  say(null);
}

function stop() {
  player?.stop();
  player = null;
}

/** Only the user hears this, until it's on the soundboard. */
function listen() {
  if (player) {
    stop();
    return render();
  }
  audio ??= new AudioContext({ sampleRate: RATE });
  const samples = edit(sound.samples, cut);
  const buffer = audio.createBuffer(1, samples.length, RATE);
  buffer.copyToChannel(samples, 0);
  const mine = new AudioBufferSourceNode(audio, { buffer });
  mine.connect(audio.destination);
  mine.onended = () => {
    if (player !== mine) return;
    player = null;
    render();
  };
  mine.start();
  player = mine;
  const [from, began] = [cut.start, audio.currentTime];
  render();
  const move = () => {
    const head = document.querySelector(".head");
    if (player !== mine || !head) return;
    head.style.left = `${((from + audio.currentTime - began) / sound.length) * 100}%`;
    requestAnimationFrame(move);
  };
  move();
}

async function save() {
  try {
    await board.addSound(sound.name, edit(sound.samples, cut));
    say(t("{name} is on your soundboard.", sound));
  } catch (error) {
    say(error.message === "too-long" ? t("Sounds can be up to 10 minutes long.") : error.message, true);
  }
}

const time = (s) => `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`;

function wave() {
  const canvas = el("canvas", { "aria-hidden": "true" });
  const [left, right] = [el("div", { className: "cut" }), el("div", { className: "cut" })];
  const box = el("div", { className: "stage wave" }, canvas, left, right);
  const times = el("div", { className: "times" });
  const place = () => {
    const at = (s) => (s / sound.length) * 100;
    left.style.cssText = `left:0;width:${at(cut.start)}%`;
    right.style.cssText = `right:0;width:${100 - at(cut.end)}%`;
    for (const [name, handle] of Object.entries(handles)) {
      handle.style.left = `${at(cut[name])}%`;
      handle.setAttribute("aria-valuenow", cut[name].toFixed(2));
      handle.setAttribute("aria-valuetext", time(cut[name]));
    }
    times.replaceChildren(...[cut.start, cut.end - cut.start, cut.end].map((s, i) => el("span", {}, i === 1 ? t("{time} long", { time: time(s) }) : time(s))));
  };
  const set = (name, value) => {
    stop();
    cut[name] = name === "start" ? Math.max(0, Math.min(value, cut.end - SHORTEST)) : Math.min(sound.length, Math.max(value, cut.start + SHORTEST));
    place();
  };
  const handle = (name, label) => el("div", {
    className: "handle", role: "slider", tabIndex: 0, "aria-label": label, "aria-valuemin": 0, "aria-valuemax": sound.length.toFixed(2),
    onpointerdown: (e) => e.currentTarget.setPointerCapture(e.pointerId),
    onpointermove: (e) => {
      if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
      const { left: x, width } = box.getBoundingClientRect();
      set(name, ((e.clientX - x) / width) * sound.length);
    },
    onkeydown: (e) => {
      const by = { ArrowLeft: -0.01, ArrowRight: 0.01, PageDown: -0.5, PageUp: 0.5 }[e.key];
      if (!by) return;
      e.preventDefault();
      set(name, cut[name] + by);
    },
  });
  const handles = { start: handle("start", t("Start")), end: handle("end", t("End")) };
  box.append(handles.start, handles.end, ...(player ? [el("div", { className: "head" })] : []));
  requestAnimationFrame(() => draw(canvas));
  place();
  return [box, times];
}

function draw(canvas) {
  const { width, height } = canvas.getBoundingClientRect();
  if (!width) return;
  const scale = devicePixelRatio;
  Object.assign(canvas, { width: width * scale, height: height * scale });
  const context = canvas.getContext("2d");
  context.scale(scale, scale);
  context.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--glow");
  outline(sound.samples, Math.floor(width / 4)).forEach(([low, high], i) => {
    const tall = Math.max(2, (high - low) * (height / 2 - 12));
    context.fillRect(i * 4, height / 2 - high * (height / 2 - 12) - (tall === 2 ? 1 : 0), 3, tall);
  });
}

function slider(name, label, { max, step, unit }) {
  const show = () => `${cut[name]} ${unit}`;
  const output = el("output", {}, show());
  const input = el("input", { type: "range", min: 0, max, step, value: cut[name] });
  input.value = cut[name];
  input.oninput = () => {
    stop();
    cut[name] = Number(input.value);
    output.value = show();
  };
  return el("label", {}, el("span", {}, label, output), input);
}

const picker = el("input", { type: "file", accept: "audio/*,video/*,.mp3,.wav,.ogg,.opus,.m4a,.flac", onchange: async () => {
  const [file] = picker.files;
  picker.value = "";
  if (file) await openFile(file);
} });
const openFile = async (file) => open(file.name.replace(/\.[^.]*$/, ""), await file.arrayBuffer());
const pick = (className) => el("button", { className, onclick: () => picker.click() }, t("Open a file"));

function render() {
  const name = el("input", { value: sound?.name ?? "", maxLength: 40, oninput: () => (sound.name = name.value) });
  document.body.replaceChildren(...[
    el("header", { className: "row" }, el("h1", {}, t("Sound editor")), sound && pick("button plain")),
    message && el("p", { className: message.bad ? "notice" : "done", role: message.bad ? "alert" : "status" }, message.text),
    ...(sound
      ? [
          ...wave(),
          el("div", { className: "controls" },
            slider("fadeIn", t("Fade in"), { max: 3, step: 0.05, unit: "s" }),
            slider("fadeOut", t("Fade out"), { max: 3, step: 0.05, unit: "s" }),
            slider("volume", t("Volume"), { max: 200, step: 1, unit: "%" }),
            el("label", { className: "check" }, el("input", { type: "checkbox", checked: cut.even, onchange: (e) => { stop(); cut.even = e.target.checked; } }), t("Even out the volume"))),
          el("div", { className: "row save" },
            el("label", {}, t("Name"), name),
            el("button", { className: "button plain", onclick: listen }, player ? t("Stop") : t("Listen")),
            el("button", { className: "button", onclick: save }, t("Add to the soundboard"))),
        ]
      : [el("section", { className: "stage empty" }, el("h2", {}, t("Open a sound to cut it")), el("p", {}, t("Drop an audio file or a video here, or choose Edit on a sound of your soundboard.")), pick("button"))]),
    picker,
  ].filter(Boolean));
}
stompbox.on("open", async (what) => {
  if (!what?.sound) return;
  const { name } = (await stompbox.sounds.list()).find((s) => s.id === what.sound) ?? {};
  if (name) await open(name, await stompbox.sounds.read(what.sound));
});
for (const name of ["dragover", "dragleave", "drop"]) {
  addEventListener(name, (e) => {
    e.preventDefault();
    document.body.classList.toggle("dropping", name === "dragover");
    if (name === "drop" && e.dataTransfer.files[0]) openFile(e.dataTransfer.files[0]);
  });
}
addEventListener("resize", () => sound && draw(document.querySelector("canvas")));
render();
