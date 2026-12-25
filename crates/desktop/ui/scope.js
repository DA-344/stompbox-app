// The voice as it goes by, in chunky bars like the ones on the logo.
const BAR = 5;
const GAP = 2;
const BLOCK = 4;
/** Levels in each bar. There are 200 a second. */
const PER_BAR = 4;

/** Draws on `canvas` from now on. Returns a function that takes the newest [before, after] levels, from 0 to 1. */
export function drawScope(canvas) {
  const ctx = canvas.getContext("2d");
  const style = getComputedStyle(document.documentElement);
  let bars = [];
  let rest = [];

  function draw() {
    const { clientWidth: width, clientHeight: height } = canvas;
    // Every time, because the look can change.
    const [dim, bright] = ["--surface-4", "--glow"].map((name) => style.getPropertyValue(name));
    const scale = devicePixelRatio;
    if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
    }
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const middle = Math.round(height / 2);
    // Quiet voices have to be visible too, so it isn't drawn in proportion.
    const tall = (level) => Math.max(1, Math.round((level ** 0.6 * middle) / BLOCK)) * BLOCK;
    const fits = Math.ceil(width / (BAR + GAP));
    bars = bars.slice(-fits);
    for (let i = 0; i < fits; i++) {
      const [before, after] = bars[bars.length - 1 - i] ?? [0, 0];
      const x = width - (i + 1) * (BAR + GAP) + GAP;
      const [a, b] = [tall(before), tall(after)];
      ctx.fillStyle = dim;
      ctx.fillRect(x, middle - a, BAR, a * 2);
      if (after > 0.002) {
        ctx.fillStyle = bright;
        ctx.fillRect(x, middle - b, BAR, b * 2);
      }
    }
  }

  new ResizeObserver(draw).observe(canvas);
  return (levels) => {
    rest.push(...levels);
    while (rest.length >= PER_BAR) {
      const part = rest.splice(0, PER_BAR);
      bars.push([0, 1].map((i) => Math.max(...part.map((level) => level[i]))));
    }
    if (canvas.isConnected) draw();
  };
}
