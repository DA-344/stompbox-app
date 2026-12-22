// What pressing a sound does.
export const MODES = ["restart", "stop", "pause", "overlap", "hold"];

/** What a sound has until the user changes it. */
export const USUAL = { mode: "restart", loop: false, stopOthers: false, muteOthers: false, muteVoice: false, emoji: "", board: "" };

/** `down` is whether it was pressed or let go. Gives "play", "overlap", "loop", "pause", "stop" or null for nothing. */
export function whatNow(mode, down, playing) {
  if (mode === "hold") return down ? "loop" : "stop";
  if (!down) return null;
  if (mode === "overlap") return "overlap";
  return playing && ["stop", "pause"].includes(mode) ? mode : "play";
}

/** The user's order. New sounds go last. */
export function sorted(sounds, order) {
  const at = (s) => (order.includes(s.id) ? order.indexOf(s.id) : order.length);
  return [...sounds].sort((a, b) => at(a) - at(b));
}

/** The order after moving `id` to where `target` is. */
export function moved(ids, id, target) {
  const [from, to] = [ids.indexOf(id), ids.indexOf(target)];
  if (from < 0 || to < 0) return ids;
  const rest = ids.filter((other) => other !== id);
  rest.splice(to, 0, id);
  return rest;
}
