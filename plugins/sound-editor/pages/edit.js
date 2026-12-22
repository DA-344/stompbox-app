// The sound itself, apart from the page so it can be tested. Everything is mono at 48000 samples a second.
export const RATE = 48_000;
/** As loud as it gets when evened out, with a little room left. */
const PEAK = 0.9;

/** The highest and lowest sample of each of `count` equal parts. */
export function outline(samples, count) {
  return Array.from({ length: count }, (_, i) => {
    let [low, high] = [0, 0];
    for (let j = Math.floor((i * samples.length) / count); j < Math.floor(((i + 1) * samples.length) / count); j++) {
      if (samples[j] < low) low = samples[j];
      if (samples[j] > high) high = samples[j];
    }
    return [low, high];
  });
}

/** Cuts from `start` to `end` seconds, fades the ends and changes the volume. `even` makes the loudest part always the same. */
export function edit(samples, { start, end, fadeIn, fadeOut, volume, even }) {
  const out = samples.slice(Math.round(start * RATE), Math.round(end * RATE));
  let gain = volume / 100;
  if (even) {
    const loudest = out.reduce((most, s) => Math.max(most, Math.abs(s)), 0);
    if (loudest > 0) gain *= PEAK / loudest;
  }
  const [a, b] = [fadeIn * RATE, fadeOut * RATE];
  return out.map((s, i) => {
    const fade = Math.min(a ? i / a : 1, b ? (out.length - 1 - i) / b : 1, 1);
    return Math.max(-1, Math.min(1, s * gain * fade));
  });
}
