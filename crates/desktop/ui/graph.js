// The board: blocks with cables between them. Blocks are dragged by their dots, cables by their ends.
import { icon } from "./icons.js";
import { BOARDS, EARS, canPlace, chainOf, connect, disconnect, isCut, isLoose, loosen, place, takeOff } from "./lanes.js";

const SVG = "http://www.w3.org/2000/svg";
/** Which of the levels each source has, see "levels" in main.js. */
const LEVELS = { mic: 2, sounds: 3, programs: 5 };
/** Further than this it's a drag, and not a click. */
const CLICK = 4;
/** How close to an edge it starts to scroll. */
const EDGE = 48;
/** The most it scrolls at once. */
const FASTEST = 12;
/** A cable that's let go this close to a port goes into it. */
const REACH = 40;
/** Blocks are held at the top, so where one is counts a bit lower than the pointer. */
const HELD = 16;

/**
 * Made once. `el` and `t` are the window's, `change(work)` lets `work` change the settings, and `pedal(source, item)`
 * says what's inside of a block. `changed()` is called when a drag is over, if the window had to wait.
 */
export function createGraph({ el, t, settings, change, pedal, nameOf, changed }) {
  const wires = document.createElementNS(SVG, "svg");
  wires.setAttribute("aria-hidden", "true");
  wires.classList.add("wires");
  let floor = null;
  let stage = null;
  /** Set while something is being dragged. */
  let drag = null;

  const parse = (port) => ({ source: port.dataset.source, id: port.dataset.id, pin: port.dataset.pin });
  const port = (kind, data, props = {}, ...inside) => {
    const node = el(props.onclick ? "button" : "span", { className: `port ${kind}`, ...props }, el("i"), ...inside);
    Object.assign(node.dataset, data);
    node.onpointerdown = (e) => pull(e, node);
    return node;
  };

  function centre(node) {
    const [box, own] = [node.querySelector("i") ?? node, floor].map((n) => n.getBoundingClientRect());
    return [box.left + box.width / 2 - own.left, box.top + box.height / 2 - own.top];
  }
  const outOf = (source, id) => floor.querySelector(`.port.out[data-source="${source}"]${id ? `[data-id="${id}"]` : ":not([data-id])"}`);
  const into = (source, id) => floor.querySelector(`.port.in[data-source="${source}"][data-id="${id}"]`);
  const pinOf = (source, pin) => floor.querySelector(`.port[data-source="${source}"][data-pin="${pin}"]`);

  function curve([x1, y1], [x2, y2]) {
    const bend = Math.max(26, Math.min(130, Math.abs(x2 - x1) / 2));
    return `M${x1} ${y1}C${x1 + bend} ${y1} ${x2 - bend} ${y2} ${x2} ${y2}`;
  }
  function wire(d, className, level) {
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    path.setAttribute("class", `wire ${className}`);
    if (level !== undefined) path.level = level;
    wires.append(path);
    return path;
  }
  /** The end of a cable that hangs in the air. */
  function hanging([x, y]) {
    wire(`M${x} ${y}c22 0 26 6 30 22`, "hanging");
    const end = document.createElementNS(SVG, "circle");
    for (const [name, value] of Object.entries({ cx: x + 31, cy: y + 27, r: 5 })) end.setAttribute(name, value);
    end.setAttribute("class", "plug");
    wires.append(end);
  }

  /** `without` is the end of a cable that's in someone's hand. */
  function draw(without) {
    if (!floor?.isConnected) return;
    wires.replaceChildren();
    // Not its scroll size: that has these wires in it, so it would only ever grow.
    wires.setAttribute("width", floor.clientWidth);
    wires.setAttribute("height", floor.clientHeight);
    const held = (to) => without && without.source === to.source && without.id === to.id && without.pin === to.pin;
    for (const lane of floor.querySelectorAll(".lane")) {
      const { source } = lane.dataset;
      const level = LEVELS[source];
      let last = outOf(source);
      for (const node of lane.querySelectorAll(".node[data-id]")) {
        const to = into(source, node.dataset.id);
        if (!held(parse(to))) wire(curve(centre(last), centre(to)), "live", level).dataset.before = node.dataset.id;
        last = outOf(source, node.dataset.id);
      }
      const [out, ears] = [pinOf(source, "out"), pinOf(source, "ears")];
      const hears = ears && settings()[EARS[source]];
      const cut = isCut(settings(), source);
      if (cut) hanging(centre(last));
      if (hears && !held(parse(ears))) wire(curve(centre(last), centre(ears)), "live quiet", level);
      if (!cut && !held(parse(out))) wire(curve(centre(last), centre(out)), "live", level).dataset.before = "";
    }
  }

  /** Follows the pointer until it's let go. */
  function follow(e, node, { move, end }) {
    e.preventDefault();
    node.setPointerCapture(e.pointerId);
    // On the board, which can scroll meanwhile.
    const place = (e) => {
      const box = floor.getBoundingClientRect();
      return [e.clientX - box.left, e.clientY - box.top];
    };
    const start = place(e);
    let far = false;
    let latest = e;
    const moved = (e) => {
      latest = e;
      const now = place(e);
      far ||= Math.hypot(now[0] - start[0], now[1] - start[1]) > CLICK;
      if (far) move(e, now[0] - start[0], now[1] - start[1]);
    };
    const [wide, tall] = [stage.querySelector(".scroller"), stage.closest("main")];
    // What's dragged past the end makes room there, and it would never stop scrolling.
    const furthest = wide.scrollWidth - wide.clientWidth;
    /** Close to an edge, it brings what's behind it. Only towards where it's being dragged, as it may have started there. */
    const scroll = () => {
      if (!drag) return;
      requestAnimationFrame(scroll);
      if (!far) return;
      const side = (at, began, from, to) => {
        const past = at < from + EDGE && at < began ? at - from - EDGE : at > to - EDGE && at > began ? at - to + EDGE : 0;
        return Math.max(-FASTEST, Math.min(FASTEST, past / 4));
      };
      const [a, b] = [wide.getBoundingClientRect(), tall.getBoundingClientRect()];
      const before = [wide.scrollLeft, tall.scrollTop];
      wide.scrollLeft = Math.min(furthest, wide.scrollLeft + side(latest.clientX, e.clientX, Math.max(a.left, b.left), Math.min(a.right, b.right)));
      tall.scrollTop += side(latest.clientY, e.clientY, b.top, b.bottom);
      if (before[0] !== wide.scrollLeft || before[1] !== tall.scrollTop) moved(latest);
    };
    const over = (e) => {
      node.removeEventListener("pointermove", moved);
      node.removeEventListener("pointerup", over);
      node.removeEventListener("lostpointercapture", over);
      drag = null;
      // The click that comes with letting go isn't one.
      if (far) {
        const stop = (e) => e.stopPropagation();
        addEventListener("click", stop, { capture: true, once: true });
        setTimeout(() => removeEventListener("click", stop, { capture: true }));
      }
      end(far && e.type === "pointerup");
      draw();
      changed();
    };
    drag = {};
    requestAnimationFrame(scroll);
    node.addEventListener("pointermove", moved);
    node.addEventListener("pointerup", over);
    node.addEventListener("lostpointercapture", over);
  }

  /** Takes a cable by one of its ends, or a new one out of a port. */
  function pull(e, node) {
    if (e.button || drag) return;
    const own = parse(node);
    const isOut = node.classList.contains("out");
    let from = isOut ? own : null;
    let plugged = null;
    if (!isOut) {
      const now = settings();
      const chain = chainOf(now, own.source);
      const at = own.pin ? chain.length : chain.findIndex((item) => item.id === own.id);
      const connected = own.pin === "ears" ? now[EARS[own.source]] : own.pin ? !isCut(now, own.source) : at >= 0;
      if (connected) {
        plugged = own;
        from = { source: own.source, id: chain[at - 1]?.id };
      }
    }
    const same = (a, b) => a.source === b.source && a.id === b.id && a.pin === b.pin;
    /** What plugging it in there does to the settings. False when that isn't possible. */
    const plugIn = (now, to) => {
      // The cable to the others only moves. A pedal in between doesn't cut the sound.
      if (plugged?.pin && (to.pin || plugged.pin === "ears")) disconnect(now, plugged);
      return from ? connect(now, from, to) : connect(now, to, own);
    };
    const tried = new Map();
    /** Whether it can go into a port. Where it came from always counts. */
    const fits = (port) => {
      if (port.classList.contains("out") === !!from) return false;
      if (!tried.has(port)) tried.set(port, plugged && same(parse(port), plugged) ? true : port !== node && plugIn(structuredClone(settings()), parse(port)));
      return tried.get(port);
    };
    const away = (port, x, y) => {
      const box = (port.querySelector("i") ?? port).getBoundingClientRect();
      return Math.hypot(box.left + box.width / 2 - x, box.top + box.height / 2 - y);
    };
    function portAt(x, y) {
      const under = document.elementsFromPoint(x, y).map((n) => n.closest(".port, .node")).find((n) => n && floor.contains(n));
      if (under?.classList.contains("port") && fits(under)) return under;
      // A block is easier to hit than its port. The ends have several, so it's the closest one that fits.
      const near = (ports) => ports.filter(fits).sort((a, b) => away(a, x, y) - away(b, x, y))[0];
      const block = under?.closest(".node");
      const inside = block && near([...block.querySelectorAll(".port")]);
      if (inside) return inside;
      const close = near([...floor.querySelectorAll(".port")]);
      if (close && away(close, x, y) <= REACH) return close;
      // Over a block that it can't go into it stays where it was. Only letting go of it in the air cuts the sound.
      return block && plugged ? node : null;
    }
    let target = null;
    follow(e, node, {
      move(e) {
        const own = floor.getBoundingClientRect();
        const pointer = [e.clientX - own.left, e.clientY - own.top];
        target?.classList.remove("target");
        target = portAt(e.clientX, e.clientY);
        target?.classList.add("target");
        stage.classList.add("pulling");
        draw(plugged);
        const other = target ? centre(target) : pointer;
        const still = centre(from ? outOf(from.source, from.id) : node);
        wire(from ? curve(still, other) : curve(other, still), "held");
      },
      end(done) {
        stage.classList.remove("pulling");
        target?.classList.remove("target");
        if (!done) return;
        const to = target && parse(target);
        // Back where it was.
        if (to && plugged && same(to, plugged)) return;
        if (to) change((now) => plugIn(now, to));
        else if (plugged) change((now) => disconnect(now, plugged));
      },
    });
  }

  /** Where a block would go: { source, before }, or null for loose. Undefined where it can't. It's always the closest row. */
  function spot(e, from, id) {
    const y = e.clientY + HELD;
    const away = (row) => {
      const box = row.getBoundingClientRect();
      return Math.max(box.top - y, y - box.bottom, 0);
    };
    const row = [...floor.querySelectorAll(".lane, .park")].reduce((best, row) => (away(row) < away(best) ? row : best));
    if (row.classList.contains("park")) return null;
    const { source } = row.dataset;
    if (!canPlace(settings(), from, source, id)) return undefined;
    const next = [...row.querySelectorAll(".node[data-id]")].filter((n) => n.dataset.id !== id || source !== from).find((n) => {
      const box = n.getBoundingClientRect();
      return e.clientX < box.left + box.width / 2;
    });
    return { source, before: next?.dataset.id ?? null };
  }

  function carry(e, grip, source, id) {
    if (e.button || drag) return;
    const node = grip.closest(".node");
    let to;
    const clean = () => floor.querySelectorAll(".split, .over").forEach((n) => n.classList.remove("split", "over"));
    follow(e, grip, {
      move(e, x, y) {
        stage.classList.add("carrying");
        node.classList.add("carried");
        node.style.translate = `${x}px ${y}px`;
        clean();
        to = spot(e, source, id);
        node.classList.toggle("no", to === undefined);
        draw();
        if (to) {
          floor.querySelector(`.lane[data-source="${to.source}"]`).classList.add("over");
          for (const path of wires.querySelectorAll(".live:not(.quiet)")) {
            const own = path.dataset.before === (to.before ?? "") && path.level === LEVELS[to.source];
            path.classList.toggle("split", own);
          }
        } else if (to === null) stage.querySelector(".park").classList.add("over");
      },
      end(done) {
        stage.classList.remove("carrying");
        node.classList.remove("carried", "no");
        node.style.translate = "";
        clean();
        if (!done || to === undefined) return;
        change((now) => {
          if (!to) return loosen(now, source, id);
          return place(now, source, id, to.source, to.before);
        });
      },
    });
  }

  /** For the keyboard. */
  function step(e, source, id) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!by) return;
    e.preventDefault();
    const chain = chainOf(settings(), source);
    const at = chain.findIndex((item) => item.id === id);
    if (at < 0) return change((now) => place(now, source, id, source));
    if (!chain[at + by]) return;
    change((now) => place(now, source, id, source, by < 0 ? chain[at - 1].id : chain[at + 2]?.id ?? null));
  }

  function block(source, item) {
    const name = nameOf(item.id);
    const grip = el("button", { className: "grip", title: t("Drag it by here"), "aria-label": t("Move {name}. Use the left and right arrows.", { name }), onkeydown: (e) => step(e, source, item.id) }, el("i"));
    grip.onpointerdown = (e) => carry(e, grip, source, item.id);
    const node = el("li", { className: "node" }, pedal(source, item, grip,
      el("button", { className: "off", title: t("Take it off"), "aria-label": t("Take {name} off the board", { name }), onclick: () => change((now) => takeOff(now, source, item.id)) }, "×")),
      port("in", { source, id: item.id }), port("out", { source, id: item.id }));
    Object.assign(node.dataset, { source, id: item.id });
    return node;
  }

  const plug = (source, pin, on, title, label) => {
    const toggle = () => change((now) => {
      if (on) return disconnect(now, { source, pin });
      connect(now, { source, id: chainOf(now, source).at(-1)?.id }, { source, pin });
    });
    return port("in", { source, pin }, { onclick: toggle, title: on ? t("Connected") : t("Not connected"), "aria-label": label, "aria-pressed": on }, el("span", {}, title));
  };

  /** `sources` is [{ id, icon, title }]. */
  function build(sources, pedalsExist) {
    const now = settings();
    const shown = (items) => items.filter((item) => nameOf(item.id));
    const loose = sources.flatMap(({ id: source }) => shown(now[BOARDS[source]]).filter((item) => item.onBoard && isLoose(now, source, item.id)).map((item) => block(source, item)));
    const lanes = sources.map(({ id, icon: name, title }) => {
      const lane = el("ol", { className: `lane ${id === "mic" && !now.effects ? "bypassed" : ""}` },
        el("li", { className: "node end" }, icon(name), el("b", {}, title), port("out", { source: id })),
        ...shown(chainOf(now, id)).map((item) => block(id, item)));
      lane.dataset.source = id;
      return lane;
    });
    const end = (name, title, pins, className = "") => el("div", { className: `node end pins ${className}` }, el("header", {}, icon(name), el("b", {}, title)), ...pins);
    floor = el("div", { className: "floor" }, wires,
      el("div", { className: "lanes" }, ...lanes),
      el("div", { className: "ends" },
        end("people", t("What they hear"), sources.map(({ id, title }) => plug(id, "out", !isCut(now, id), title, t("The others hear {name}", { name: title }))), now.muted ? "muted" : ""),
        end("headphones", t("Your headphones"), sources.filter(({ id }) => EARS[id]).map(({ id, title }) => plug(id, "ears", now[EARS[id]], title, t("You hear {name}", { name: title }))))),
      el("ul", { className: `park ${loose.length ? "" : "empty"}` }, el("li", { className: "muted hint" }, loose.length ? t("Not connected") : t("Drop it here to disconnect it")), ...loose));
    const scroller = el("div", { className: "scroller" }, floor);
    stage = el("div", { className: "graph stage" }, scroller,
      pedalsExist && el("p", { className: "muted tip" }, t("Drag a block by its dots to move it. Pull a cable by its end to plug it in somewhere else, or let go of it to cut the sound.")));
    watcher.disconnect();
    watcher.observe(floor);
    return stage;
  }
  const watcher = new ResizeObserver(() => drag || draw());

  return { build, draw: () => draw(), busy: () => !!drag, scroller: () => stage?.querySelector(".scroller") };
}
