// What's connected to what. Every source has its own pedals in a row: the microphone, the sounds and other programs.
// These change the settings, and nothing else.

/** Where the settings have each source's pedals. */
export const BOARDS = { mic: "board", sounds: "soundsBoard", programs: "programsBoard" };
export const SOURCES = Object.keys(BOARDS);
/** The setting that says whether the user hears a source. They already hear other programs. */
export const EARS = { mic: "monitor", sounds: "hearSounds" };

const key = (source, id) => `${source}/${id}`;
export const boardOf = (settings, source) => settings[BOARDS[source]];
export const itemOf = (settings, source, id) => boardOf(settings, source).find((item) => item.id === id);
export const isLoose = (settings, source, id) => settings.loose.includes(key(source, id));
/** What a source goes through, in order. */
export const chainOf = (settings, source) => boardOf(settings, source).filter((item) => item.onBoard && !isLoose(settings, source, item.id));
export const isOn = (settings, source, item) => item.on && item.onBoard && !isLoose(settings, source, item.id);
export const isCut = (settings, source) => settings.cut.includes(source);

function setLoose(settings, source, id, loose) {
  settings.loose = settings.loose.filter((other) => other !== key(source, id));
  if (loose) settings.loose.push(key(source, id));
}

function setCut(settings, source, cut) {
  settings.cut = settings.cut.filter((other) => other !== source);
  if (cut) settings.cut.push(source);
}

/** Puts a voice on, or takes it off if it was. `alone` takes the others off the board. The same as `Settings::choose` in the app. */
export function choose(settings, source, id, alone) {
  const was = isOn(settings, source, itemOf(settings, source, id));
  setLoose(settings, source, id, false);
  for (const item of boardOf(settings, source)) {
    if (item.id === id) Object.assign(item, { on: !was, onBoard: true });
    else if (alone) Object.assign(item, { on: false, onBoard: false });
  }
}

export function takeOff(settings, source, id) {
  itemOf(settings, source, id).onBoard = false;
  setLoose(settings, source, id, false);
}

/** Whether a pedal can go to a source. Each has room for one of every kind. */
export const canPlace = (settings, from, source, id) => from === source || !itemOf(settings, source, id)?.onBoard;

/** Puts a pedal in a source's row, before another one, or at the end. It can come from another source. */
export function place(settings, from, id, source, before = null) {
  if (before === id) return true;
  if (!canPlace(settings, from, source, id)) return false;
  if (from !== source) {
    const { on, knobs } = itemOf(settings, from, id);
    takeOff(settings, from, id);
    Object.assign(itemOf(settings, source, id), { on, knobs: { ...knobs } });
  }
  const board = boardOf(settings, source);
  const [item] = board.splice(board.findIndex((other) => other.id === id), 1);
  item.onBoard = true;
  setLoose(settings, source, id, false);
  const last = chainOf(settings, source).filter((other) => other !== item).at(-1);
  const at = before ? board.findIndex((other) => other.id === before) : last ? board.indexOf(last) + 1 : board.length;
  board.splice(at, 0, item);
  return true;
}

/** Leaves it on the board, with nothing connected to it. The rest closes the gap. */
export const loosen = (settings, source, id) => setLoose(settings, source, id, true);

/**
 * Plugs a cable in. `from` is { source, id }, without an id for the source itself. `to` is the same for a pedal, or
 * { source, pin } for one of the ends: "out" for the others, "ears" for the user. Says whether that's possible.
 */
export function connect(settings, from, to) {
  const { source, id } = from;
  const chain = chainOf(settings, source);
  const inChain = !id || chain.some((item) => item.id === id);
  if (to.pin) {
    // A pedal in a row stays there: only one that's loose goes to where its cable does.
    if (!inChain) {
      if (!place(settings, source, id, to.source)) return false;
    } else if (source !== to.source) return false;
    else if (to.pin === "out") for (const { id: skipped } of chain.slice(chain.findIndex((item) => item.id === id) + 1)) loosen(settings, source, skipped);
    if (to.pin === "out") setCut(settings, to.source, false);
    else settings[EARS[to.source]] = true;
    return true;
  }
  if (source === to.source && id === to.id) return false;
  if (!inChain) {
    // Neither is connected to anything, or it goes right before the other one.
    return !isLoose(settings, to.source, to.id) && place(settings, source, id, to.source, to.id);
  }
  const at = chain.findIndex((item) => item.id === id);
  const target = to.source === source ? chain.findIndex((item) => item.id === to.id) : -1;
  if (target > at) {
    for (const { id: skipped } of chain.slice(at + 1, target)) loosen(settings, source, skipped);
    return true;
  }
  return place(settings, to.source, to.id, source, chain[at + 1]?.id);
}

/** Pulls a cable out of `to`, see `connect`. Nothing gets past it, so what came after isn't connected any more. */
export function disconnect(settings, to) {
  if (to.pin === "ears") return void (settings[EARS[to.source]] = false);
  setCut(settings, to.source, true);
  if (to.pin) return;
  const chain = chainOf(settings, to.source);
  for (const { id } of chain.slice(chain.findIndex((item) => item.id === to.id))) loosen(settings, to.source, id);
}
