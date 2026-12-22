// Drawn on a 24 by 24 grid, with lines unless they say otherwise.
const ICONS = {
  mic: `<rect x="9" y="2.5" width="6" height="11.5" rx="3"/><path d="M5 11.5a7 7 0 0 0 14 0M12 18.5v3"/>`,
  micOff: `<path d="M9 9.5V11a3 3 0 0 0 4.8 2.4M15 11V5.5a3 3 0 0 0-5.6-1.5M5 11.5a7 7 0 0 0 11.2 5.6M19 11.5a7 7 0 0 1-.7 3M12 18.5v3M3.5 3l17 17"/>`,
  power: `<path d="M12 3v8M6.5 6.5a8 8 0 1 0 11 0"/>`,
  ear: `<path d="M7 9.5a5 5 0 0 1 10 0c0 3.5-3 4-3.5 7a3 3 0 0 1-5.5 1.5M10 10a2 2 0 0 1 4 0c0 1.5-1.5 1.8-1.7 3.2"/>`,
  stop: `<rect x="6" y="6" width="12" height="12" rx="2.5"/>`,
  bleep: `<path d="M4 9v6M8 6v12M12 9v6M16 4v16M20 9v6"/>`,
  sound: `<path d="M11 5 6.5 9H3v6h3.5l4.5 4zM15 9a4.5 4.5 0 0 1 0 6M17.8 6.5a8 8 0 0 1 0 11"/>`,
  soundOff: `<path d="M11 5 6.5 9H3v6h3.5l4.5 4zM16 9.5l5 5M21 9.5l-5 5"/>`,
  pads: `<rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/>`,
  scissors: `<circle cx="6" cy="6.5" r="2.8"/><circle cx="6" cy="17.5" r="2.8"/><path d="M8.4 8 20 16.5M8.4 16 20 7.5"/>`,
  plugin: `<path d="M9 7V5.2a2.2 2.2 0 0 1 4.4 0V7H18v4.6h1.6a2.2 2.2 0 0 1 0 4.4H18v5H5V7z"/>`,
  settings: `<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.8"/><circle cx="8" cy="17" r="2.8"/>`,
  update: `<path d="M12 3.5v11M7.5 10.5 12 15l4.5-4.5M4.5 20h15"/>`,
  headphones: `<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="4.5" height="6.5" rx="2"/><rect x="16.5" y="14" width="4.5" height="6.5" rx="2"/>`,
  people: `<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.8a3.5 3.5 0 0 1 0 6.4M18 14.2a6.5 6.5 0 0 1 3.5 5.8"/>`,
  search: `<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/>`,
  share: `<rect x="2.5" y="4" width="19" height="13" rx="2.5"/><path d="M8 21h8M10 8.200v4.600l4-2.300z"/>`,
  // The voices, by the id of their plugin
  robot: `<rect x="4" y="8" width="16" height="11" rx="2.5"/><path d="M12 8V4.5M9 12.5v1M15 12.5v1M9.5 16.2h5M2 12.5v3M22 12.5v3"/><circle cx="12" cy="3.5" r="1"/>`,
  cave: `<path d="M2.5 20 7 9l3 3 3.5-8L21.5 20zM9.5 20v-2.5a2.5 2.5 0 0 1 5 0V20"/>`,
  demon: `<path d="M4 3c0 3 1 4.5 2.5 5.5a7.5 7.5 0 1 0 11 0C19 7.500 20 6 20 3c-1.500 1.800-3 2.700-4.500 3a8 8 0 0 0-7 0C7 5.700 5.500 4.800 4 3zM8.500 12l2 1M15.500 12l-2 1M9 16.500c2 1.200 4 1.200 6 0"/>`,
  helium: `<path d="M12 2.500a6 6 0 0 1 6 6.300c0 3.700-3 6.700-6 6.700s-6-3-6-6.700a6 6 0 0 1 6-6.300zM12 15.500l-1.300 2h2.600zM12 17.500c0 2-1.500 2-1.500 4M14.500 6a3 3 0 0 1 1 2"/>`,
  megaphone: `<path d="M3 10v4h3.500L17 19V5L6.500 10zM7 14l1.500 5.500h2.500L9.700 15M20 9.500a4 4 0 0 1 0 5"/>`,
  walkie: `<rect x="6.500" y="8" width="11" height="13.500" rx="2"/><path d="M9 8V2.500M9.500 11.500h5M9.500 14.500h1M13.500 14.500h1M9.500 17.500h1M13.500 17.500h1M14 8V6"/>`,
  "body-swap": `<circle cx="7" cy="7.500" r="3"/><circle cx="17" cy="7.500" r="3"/><path d="M4 16.500h14l-3-3M20 20H6l3 3"/>`,
  autotune: `<path d="M9 17.500V5l11-2v12.500"/><circle cx="6.500" cy="17.500" r="2.500"/><circle cx="17.500" cy="15.500" r="2.500"/>`,
  alien: `<path d="M12 3c4.500 0 7.500 3 7.500 7 0 4.500-4.500 11-7.500 11S4.500 14.500 4.500 10c0-4 3-7 7.500-7zM7.500 10.500c2 0 3.200 1.200 3.200 3-2 0-3.200-1.200-3.200-3zM16.500 10.500c-2 0-3.200 1.200-3.200 3 2 0 3.200-1.200 3.200-3z"/>`,
  underwater: `<path d="M2.500 17c1.600 0 1.600 1.500 3.200 1.500S7.300 17 8.900 17s1.600 1.500 3.100 1.500 1.600-1.500 3.200-1.500 1.600 1.500 3.200 1.500 1.500-1.500 3.100-1.500"/><circle cx="9" cy="11" r="2.500"/><circle cx="15.500" cy="7.500" r="1.800"/><circle cx="10.500" cy="4" r="1.200"/>`,
  ghost: `<path d="M5 21V10.500a7 7 0 0 1 14 0V21l-2.400-2-2.300 2-2.300-2-2.300 2-2.300-2zM9.500 10v1.200M14.500 10v1.200"/>`,
  cyborg: `<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M10 10h4v4h-4zM9 6V3M15 6V3M9 21v-3M15 21v-3M6 9H3M6 15H3M21 9h-3M21 15h-3"/>`,
  echo: `<path d="M5 9.500v5M9 7v10M13.500 5a10 10 0 0 1 0 14M17.500 3a14 14 0 0 1 0 18"/>`,
  crowd: "people",
  glitch: `<path d="M3 12h4l2-6 3 13 2.500-9 1.500 4H18M18 14h3M15 20h5M4 4h4"/>`,
  dice: `<rect x="4" y="4" width="16" height="16" rx="3.500"/><path d="M8.500 8.500h.01M15.500 8.500h.01M12 12h.01M8.500 15.500h.01M15.500 15.500h.01"/>`,
  // The plugins with pages
  soundboard: "pads",
  "sound-editor": "scissors",
};

/** `other` is for when there's none with this name. */
export function icon(name, other = "plugin") {
  let lines = Object.hasOwn(ICONS, name) ? ICONS[name] : ICONS[other];
  if (!lines.startsWith("<")) lines = ICONS[lines];
  const box = document.createElement("template");
  box.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${lines}</svg>`;
  return box.content.firstChild;
}
