// What the hotkey does, apart from Stompbox so it can be tested.

export const USUAL = { volume: 100, muteVoice: false, keys: "", hold: false };

/** What was saved, without anything that makes no sense. */
export function clean(saved) {
  const { volume, muteVoice, keys, hold } = { ...USUAL, ...saved };
  return {
    volume: Number.isFinite(volume) ? Math.min(100, Math.max(0, Math.round(volume))) : 100,
    muteVoice: muteVoice === true,
    keys: typeof keys === "string" ? keys : "",
    hold: hold === true,
  };
}

/** Whether something new starts paused: with a key to hold, it only goes through meanwhile. */
export const startsPaused = ({ keys, hold }) => hold && keys !== "";

/** Whether it's paused after the hotkey went down or up. */
export const afterKey = ({ hold }, paused, down) => (hold ? !down : down ? !paused : paused);
