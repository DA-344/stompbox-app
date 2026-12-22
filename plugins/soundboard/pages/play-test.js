import assert from "node:assert/strict";
import { test } from "node:test";
import { MODES, moved, sorted, whatNow } from "./play.js";

test("each way of playing does what it says", () => {
  const pressed = (playing) => MODES.map((mode) => whatNow(mode, true, playing)).join();
  assert.equal(pressed(false), "play,play,play,overlap,loop");
  assert.equal(pressed(true), "play,stop,pause,overlap,loop");
  assert.equal(MODES.map((mode) => whatNow(mode, false, true)).join(), ",,,,stop");
});

test("sounds keep the user's order, and new ones go last", () => {
  const sounds = [{ id: "a" }, { id: "b" }, { id: "c" }, { id: "d" }];
  assert.equal(sorted(sounds, ["c", "gone", "a"]).map((s) => s.id).join(""), "cabd");
  assert.equal(moved(["a", "b", "c"], "a", "c").join(""), "bca");
  assert.equal(moved(["a", "b", "c"], "c", "a").join(""), "cab");
  assert.equal(moved(["a", "b"], "gone", "a").join(""), "ab");
});
