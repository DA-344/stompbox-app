---
name: stompbox-plugin
description: How to make or change a Stompbox plugin, from the idea to the pull request. Use for anything in plugins/.
---

# Making a Stompbox plugin

Stompbox is a Windows app that changes your voice in games. Everything it can do comes from plugins. A plugin can be a
voice effect (a "pedal" with knobs), pages inside the app, functions other plugins call, or a mix.

## What works today

- **Pedals** work: Rust code, run live on the microphone.
- **Sharing** what other programs play works since Stompbox 0.6, see `share` below.
- **Pages, functions, sounds and hotkeys** work since Stompbox 0.2: HTML, CSS and JavaScript, see "Pages" below.
- The **`network`** permission only gives sounds from myinstants.com, since Stompbox 0.8, see `online` below. There's no
  other way to the internet yet. Say so to the person before making a plugin that depends on it.

## Steps

1. Settle what it should do. If the person was vague, choose something sensible and tell them, instead of asking a lot.
2. Look at the existing plugins, so you don't repeat one or reuse an id. `robot` is the example for
   pedals, `soundboard` for pages, and `soundboard-pitch` for adding to another plugin.
3. Write it and test it on this computer. If the tests can't run here, for example because Rust isn't installed, say so
   and offer to install it from https://rustup.rs. Never send untested code without the person knowing it's untested.
4. Send it. That puts it on its own branch, `plugin/<id>`, and opens a pull request. The owner reviews and merges it.
   Show the person what it does first, and send only when they're happy with it.
5. Look at its status a few minutes later. Fix failed checks and review comments, raise nothing but what was asked, and
   send again. It goes to the same pull request.

## Files

    plugins/<id>/plugin.json      required
    plugins/<id>/Cargo.toml       required, the package is called plugin-<id>
    plugins/<id>/src/lib.rs       required, more files can go next to it
    plugins/<id>/pages/<page>.html   one per page, with .css and .js next to it
    plugins/<id>/pages/main.js       optional, runs in the background while the app is open
    plugins/<id>/README.md        optional

Nothing outside the plugin's folder can change. There are no build scripts.

## plugin.json

```json
{
  "apiVersion": 2,
  "id": "robot",
  "name": "Robot",
  "version": "1.0.0",
  "author": "Stompbox",
  "summary": "Flat, metallic and slightly annoyed.",
  "description": "Multiplies your voice with a steady tone, which wipes out most of its natural pitch.",
  "color": "sky",
  "requires": [],
  "permissions": [],
  "pedal": {
    "controls": [
      { "id": "tone", "label": "Tone", "min": 20, "max": 400, "default": 90, "unit": "Hz" }
    ]
  },
  "pages": [],
  "api": []
}
```

- `id`: lowercase letters, numbers and dashes, starting with a letter. It never changes afterwards.
- `name` up to 24 characters, `summary` up to 90, `description` up to 2000, `author` is the person's name.
- `version`: raise it with every change to a merged plugin. Major when something that used it would break.
- `color`: tangerine, mint, bubblegum, sun, sky or lilac.
- `pedal`: `null` if it isn't a voice effect. Up to 4 controls. `label` up to 12 characters, `unit` up to 4. Without a unit,
  or with a range over 20, it turns in whole numbers.
- `requires`: `[{ "id": "soundboard", "version": "1.0.0" }]`, meaning that version or later within the same major one.
  They get installed first. A plugin can't need itself, and plugins can't need each other in a loop.
- `permissions`: `files` (the user's sounds), `hotkeys`, `share` (see the open windows and share their sound),
  `network` (look for sounds on the internet). Ask only for what it uses.
- `pages`: `[{ "id": "sounds", "title": "Sounds" }]`, each a tab in the app that shows `pages/sounds.html`.
- `api`: names of the functions other plugins can call, like `playSound`.

## Pedal code

```toml
[package]
name = "plugin-robot"
version.workspace = true
edition.workspace = true
publish.workspace = true

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
plugin-sdk.workspace = true
```

```rust
use plugin_sdk::Effect;

pub struct Louder;

impl Effect for Louder {
    fn new(_sample_rate: f32) -> Self {
        Self
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[gain] = knobs else { return };
        samples.iter_mut().for_each(|s| *s *= gain);
    }
}

plugin_sdk::export_effect!(Louder);
```

- `samples` are mono, from -1.0 to 1.0, at most 256 at a time. The size varies between calls.
- `knobs` are in the order of `controls`, and can change between any two calls.
- Keep phase, filters and delay lines in the struct, so the sound continues across calls. Otherwise it clicks.
- Use the sample rate you're given. It's often 48000 or 44100.
- `process` runs live: no allocating, printing or waiting. Create buffers in `new`.
- `plugin_sdk::voice` has parts to build with, so nobody writes them again: `Shifter` changes the pitch and the size of the
  throat separately and tells the pitch of the voice (`heard()`), `Vocoder` makes a buzz or noise speak, `Room` is a reverb,
  and there are `Delay`, `Filter`, `Follower` (how loud it is), `Smooth`, `Turn` (sine and saw) and `Noise`. Create them in
  `new`. Read `crates/plugin-sdk/src/voice.rs` if you can. `body-swap`, `ghost`, `cave` and `echo` are short examples.
- People also put pedals on their sounds and on other programs, so it can get music. It should do something sensible with it.
- Whatever makes noise of its own has to be quiet while nobody speaks. A `Follower` says when they do.
- Never return anything louder than what came in by accident, and keep feedback below 1.
- It runs as WebAssembly with no files, network, clock or threads, and 64 MB of memory. Avoid other crates.

## Pages

A page is a normal HTML file that starts like this, and then loads its own files with relative addresses:

```html
<link rel="stylesheet" href="../stompbox.css">
<script src="../stompbox.js"></script>
<script type="module" src="sounds.js"></script>
```

`stompbox.css` has the app's look: its colors as variables (`--surface`, `--text-2`, `--accent`...), which change at Christmas,
so use them instead of your own, and the classes
`button` (with `plain` or `small`), `text-button`, `stage`, `row`, `notice` and `muted`. Read `crates/desktop/ui/look.css`
if you can. Without it, follow the soundboard's page.

Pages run in a sandbox: no internet, no `localStorage`, no inline scripts, no `alert`, and only .html, .css and .js files.
Everything else goes through `window.stompbox`. Everything that asks something returns a promise.

`pages/main.js` is a module that runs from when the app starts, also while its window is hidden. Pages are only loaded once
they're opened, so hotkeys, state and functions belong in `main.js`. A plugin with only a `main.js` needs no `pages` in
plugin.json. A plugin without a pedal still has a `src/lib.rs`, with just a comment.

```js
// main.js
stompbox.provide({
  count: () => 3,                          // your pages use it with stompbox.self.count()
  greet: (name, caller) => `Hi ${name}`,   // other plugins too, if it's in "api". `caller` is the id of who calls
});
stompbox.emit("changed", 3);               // for your pages and connected plugins

// a page
stompbox.self.on("changed", (value) => {});
```

- `provide(functions)`: call it once in `main.js`, even with `{}`. Calls wait until then, and fail after 20 seconds.
- `plugin(id).someFunction(...)`, `plugin(id).on(event, listener)`: another plugin's. Only with one that yours requires, or
  that requires yours. Values must be plain data, not functions.
- `openPage(page, value)`: shows one of your own pages, which gets `value` with `stompbox.on("open", listener)`.
- `storage.get()`, `storage.set(value)`: one value that's remembered, up to 1 MB as JSON.
- With `files`: `sounds.list()` gives `{ id, name, hotkey, volume }`, and there's `sounds.add(name, audio)`, `change(sound)`,
  `remove(id)`, `read(id)`, `play(id, { volume, pitch, loop, overlap, muteOthers, muteVoice })`, `pause(id)` (again to go on)
  and `stop(id)`. Everything after `pitch`, and `pause`, works since Stompbox 0.5: older ones ignore it or fail. `audio` is any audio file as an ArrayBuffer, or
  a mono Float32Array at 48000 Hz. `volume` is 0 to 100 and `pitch` in semitones. Sounds reach everyone who hears the
  user. `stompbox.on("sounds", ...)` tells about changes and `stompbox.on("playing", ...)` gives the ids that sound now.
- With `hotkeys`: `hotkeys.set([{ id, keys: "Ctrl+1" }])` replaces all of yours, and `stompbox.on("hotkey", (id) => ...)`
  hears them, also in games. Since 0.5, `stompbox.on("hotkey-up", (id) => ...)` tells when they're let go. `keysFrom(event)` turns a keydown into such a text, or null.
- With `share`, since Stompbox 0.6 (older ones leave the plugin out): `share.windows()` gives `{ id, title, program }`,
  `share.preview(id)` and `share.icon(id)` a BMP picture as an ArrayBuffer, empty when there's none. `share.start(id, { volume, paused, muteVoice })`
  lets everyone who hears the user hear that window's program, or all except calls with the id 0. There's one at a time, and
  `share.change({ volume, paused, muteVoice })` needs all three. Also `share.stop()` and `share.now()`. `stompbox.on("sharing", ...)`
  tells when it changes, also when the program closes, and `stompbox.on("share-level", ...)` how loud it is, from 0 to 1.
  The user isn't played anything, because they already hear the program. See `plugins/share`.
- With `network`, since Stompbox 0.8 (`stompbox.online` is missing in older ones, so check for it): `online.find(text, page)`
  gives some of `{ file, name }` from myinstants.com, and what's popular without a text. `online.get(file)` is the sound as
  an ArrayBuffer, for `sounds.add`. Both fail with "offline" when it can't be reached. See `plugins/soundboard`.
- `translator(languages)`: texts are in English in the code and translated to es, ca, fr, de, it and pt-BR, see
  `plugins/soundboard/pages/texts.js`. Use it for every text.

What the soundboard offers others:

- `listSounds()`, `playSound(id)`, `stopSound(id)`, `addSound(name, audio)`.
- `addSoundEffect({ id, label, min, max, step, default, unit, option })`: a slider for each sound. `option` is "pitch" or "volume".
- `addSoundAction({ id, label, call })`: a button for each sound, that calls `call` in your `api` with the sound's id.

Call the last two from `main.js` every time it runs. The app restarts all plugins' pages when any of them changes.

## Tests

Pages: put anything worth testing in a module without `stompbox` or the page in it, and its tests in `pages/<name>-test.js`,
for `node --test`. They don't reach the user. See `plugins/sound-editor/pages/edit-test.js`.

Pedals: put them in `src/lib.rs`. Cover at least: a neutral setting leaves the voice alone (if it has one), the effect does what
its description says, small blocks sound the same as one big one, and extreme knobs stay finite and don't blow up.
`plugin_sdk::testing::check::<MyEffect>(&[(min, max, default), ...])` does the last two, and also checks its loudness and
that it's quiet in silence. There's also `vowel`, `play`, `pitch`, `around` and `loudness`, see `plugins/helium`.

    cargo test -p plugin-<id>
    rustup target add wasm32-unknown-unknown
    cargo build --release --target wasm32-unknown-unknown -p plugin-<id>

In the full app repo you can also hear it: `cargo run --release -- hear <id>`, or put a recording through it with
`cargo run --release -- render <id> in.wav out.wav`. Don't start `hear` yourself, it turns on the person's microphone.
You can't hear the result, so don't claim it sounds good. Say what you measured, and suggest what to listen for.

## Writing

Names and texts are for people playing games, not developers. Short, plain, a bit playful. No sales talk.
