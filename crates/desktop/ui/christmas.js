// How the app dresses up at Christmas. The colors are in look.css, as plugins' pages have them too, and the rest is in
// christmas.css.

/** From December 1 to January 6. */
export const inSeason = (day = new Date()) => day.getMonth() === 11 || (day.getMonth() === 0 && day.getDate() <= 6);
/** For `data-look` on the page. Empty for the usual one. */
export const lookOf = (settings) => (settings.christmas && inSeason() ? "christmas" : "");

function draw(className, box, content) {
  const template = document.createElement("template");
  template.innerHTML = `<svg class="${className}" viewBox="0 0 ${box}" aria-hidden="true">${content}</svg>`;
  return template.content.firstChild;
}

/** For the logo. */
export const hat = () => draw("hat", "48 36", `<path fill="#d3323d" d="M7 27C9 13 18 4 29 5c7 .600 11 6 12 13l-5 1c-1-3-2.500-4.500-4.500-5 2 4 3.500 8 4 13z"/>
  <rect x="3" y="25" width="37" height="9" rx="4.500" fill="#f6f3ee"/><circle cx="39" cy="20" r="5" fill="#f6f3ee"/>`);

const COLORS = ["#ff5a52", "#ffc83d", "#3ccf7e", "#6ab8ff"];
/** How wide each arc of the cable is, how many there are, enough for a 4K screen, and the bulbs on each. */
const [ARC, ARCS, BULBS] = [160, 24, 5];

/** A string of lights. What the others hear makes them glow, see "levels" in main.js. */
export function lights() {
  const cable = Array.from({ length: ARCS }, (_, i) => `M${i * ARC} 3q${ARC / 2} 24 ${ARC} 0`).join("");
  const bulbs = Array.from({ length: ARCS * BULBS }, (_, i) => {
    const along = ((i % BULBS) + 0.5) / BULBS;
    return [(i + 0.5) * (ARC / BULBS), 3 + 48 * along * (1 - along)];
  });
  const oval = (x, y, w, h) => `M${x - w} ${y}a${w} ${h} 0 1 0 ${w * 2} 0a${w} ${h} 0 1 0 ${-w * 2} 0`;
  // One path for each color, because all of them change many times a second.
  const each = (w, h) => COLORS.map((color, c) => `<path fill="${color}" d="${bulbs.filter((_, i) => i % COLORS.length === c).map(([x, y]) => oval(x, y + 10, w, h)).join("")}"/>`).join("");
  const sockets = bulbs.map(([x, y]) => `M${x - 2.5} ${y - 1}h5v6h-5z`).join("");
  return draw("lights", `${ARC * ARCS} 40`, `<path class="cable" d="${cable}"/><g class="glow live">${each(12, 13)}</g>${each(4, 6)}<path class="sockets" d="${sockets}"/>`);
}
