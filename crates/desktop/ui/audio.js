const RATE = 48_000;
const LONGEST = 600;

/** Any audio file, or a Float32Array of mono samples, as the 16 bit ones that get saved. */
export async function toSamples(audio) {
  let samples = audio;
  if (!(audio instanceof Float32Array)) {
    let sound;
    try {
      // Reads whatever the browser can play, and brings it to our rate.
      sound = await new OfflineAudioContext(1, 1, RATE).decodeAudioData(audio);
    } catch {
      throw new Error("not-audio");
    }
    samples = new Float32Array(sound.length);
    for (let c = 0; c < sound.numberOfChannels; c++) sound.getChannelData(c).forEach((s, i) => (samples[i] += s / sound.numberOfChannels));
  }
  if (samples.length > LONGEST * RATE) throw new Error("too-long");
  const out = new Int16Array(samples.length);
  for (let i = 0; i < out.length; i++) out[i] = Math.round(Math.max(-1, Math.min(1, samples[i])) * 32_767);
  return out.buffer;
}
