import assert from "node:assert/strict";
import { test } from "node:test";
import { afterKey, clean, startsPaused, USUAL } from "./how.js";

test("what was saved is checked", () => {
  assert.deepEqual(clean(null), USUAL);
  assert.deepEqual(clean({ volume: 300, muteVoice: "yes", keys: 5, hold: 1 }), USUAL);
  assert.deepEqual(clean({ volume: 40, muteVoice: true, keys: "F8", hold: true }), { volume: 40, muteVoice: true, keys: "F8", hold: true });
});

test("a key pauses and goes on, or lets it through while it's held", () => {
  const press = { hold: false, keys: "F8" };
  assert.equal(startsPaused(press), false);
  assert.equal(afterKey(press, false, true), true);
  assert.equal(afterKey(press, true, false), true, "letting go changes nothing");
  assert.equal(afterKey(press, true, true), false);
  const hold = { hold: true, keys: "F8" };
  assert.equal(startsPaused(hold), true);
  assert.equal(afterKey(hold, true, true), false);
  assert.equal(afterKey(hold, false, false), true);
  assert.equal(startsPaused({ hold: true, keys: "" }), false, "nothing could let it through");
});
