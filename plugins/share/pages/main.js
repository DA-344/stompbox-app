import { afterKey, clean, startsPaused } from "./how.js";

const { share, storage, hotkeys } = stompbox;
let how = clean(await storage.get());
// Before Stompbox 0.6 there's nothing to share with.
let now = share ? await share.now() : null;

const setKeys = () => hotkeys.set(how.keys ? [{ id: "pause", keys: how.keys }] : []);
const change = (paused) => share.change({ volume: how.volume, muteVoice: how.muteVoice, paused });

stompbox.on("sharing", (sharing) => {
  now = sharing;
  stompbox.emit("changed");
});
stompbox.on("share-level", (level) => stompbox.emit("level", level));

function key(down) {
  if (!now) return;
  // At once, because letting go can come before the answer.
  now = { ...now, paused: afterKey(how, now.paused, down) };
  change(now.paused);
}
stompbox.on("hotkey", () => key(true));
stompbox.on("hotkey-up", () => key(false));

stompbox.provide({
  state: () => ({ how, now, works: !!share }),
  start: (id) => share.start(id, { volume: how.volume, muteVoice: how.muteVoice, paused: startsPaused(how) }),
  pause: (paused) => change(paused),
  stop: () => share.stop(),
  async set(part) {
    const before = how;
    how = clean({ ...how, ...part });
    if (how.keys !== before.keys) await setKeys();
    if (now) {
      const other = startsPaused(how) !== startsPaused(before);
      await change(other ? startsPaused(how) : now.paused);
    }
    stompbox.emit("changed");
    await storage.set(how);
  },
});
if (share) await setKeys();
