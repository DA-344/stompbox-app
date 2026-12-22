import { languages } from "./texts.js";
const t = stompbox.translator(languages);

stompbox.provide({
  /** Opens one of the user's sounds in the editor. */
  openInEditor: (sound) => stompbox.openPage("editor", { sound }),
});
await stompbox.plugin("soundboard").addSoundAction({ id: "edit", label: t("Edit"), call: "openInEditor" });
