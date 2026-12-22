const t = stompbox.translator({
  es: { Pitch: "Tono" }, ca: { Pitch: "To" }, fr: { Pitch: "Hauteur" }, de: { Pitch: "Tonhöhe" }, it: { Pitch: "Tonalità" }, "pt-BR": { Pitch: "Tom" },
});

stompbox.provide({});
await stompbox.plugin("soundboard").addSoundEffect({ id: "pitch", label: t("Pitch"), min: -12, max: 12, step: 1, default: 0, unit: "st", option: "pitch" });
