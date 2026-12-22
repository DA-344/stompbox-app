import assert from "node:assert/strict";
import { test } from "node:test";
import { RATE, edit, outline } from "./edit.js";

const plain = { start: 0, end: 1, fadeIn: 0, fadeOut: 0, volume: 100, even: false };
const quiet = new Float32Array(RATE).fill(0.25);

test("without changes the sound stays as it is", () => assert.deepEqual(edit(quiet, plain), quiet));

test("it cuts where it should", () => {
  const ramp = Float32Array.from({ length: RATE }, (_, i) => i / RATE);
  const out = edit(ramp, { ...plain, start: 0.25, end: 0.75 });
  assert.equal(out.length, RATE / 2);
  assert.equal(out[0], 0.25);
});

test("it fades both ends and keeps the middle", () => {
  const out = edit(quiet, { ...plain, fadeIn: 0.1, fadeOut: 0.2 });
  assert.equal(out[0], 0);
  assert.equal(out.at(-1), 0);
  assert.ok(Math.abs(out[RATE * 0.05] - 0.125) < 0.001);
  assert.equal(out[RATE / 2], 0.25);
});

test("evening out brings it to one volume, and nothing gets too loud", () => {
  const peak = (s) => s.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  assert.ok(Math.abs(peak(edit(quiet, { ...plain, even: true })) - 0.9) < 0.001);
  assert.equal(peak(edit(quiet, { ...plain, even: true, volume: 200 })), 1);
  assert.equal(peak(edit(new Float32Array(RATE), { ...plain, even: true })), 0);
});

test("the outline finds the loudest of each part", () => {
  const spike = new Float32Array(100);
  spike[60] = -0.5;
  assert.deepEqual(outline(spike, 2), [[0, 0], [-0.5, 0]]);
});
