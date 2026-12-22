---
name: stompbox-plugin
description: How to make or change a Stompbox plugin, from the idea to the pull request. Use for anything in plugins/.
---

# Making a Stompbox plugin

Stompbox is a Windows app that changes your voice in games. Everything it can do comes from plugins. A plugin can be a
voice effect (a "pedal" with knobs), pages inside the app, functions other plugins call, or a mix.

## What works today

- **Pedals** work: Rust code, run live on the microphone.
- **Pages, functions and permissions** can be declared, and page files are kept, but the app doesn't show or run them
  yet. Say so to the person before making a plugin that depends on them, and don't invent an interface for them.

## Steps

1. Settle what it should do. If the person was vague, choose something sensible and tell them, instead of asking a lot.
2. Look at the existing plugins, so you don't repeat one or reuse an id. `robot` is the example to follow.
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
- `pedal`: `null` if it isn't a voice effect. Up to 4 controls. `label` up to 12 characters, `unit` up to 4.
- `requires`: `[{ "id": "soundboard", "version": "1.0.0" }]`, meaning that version or later within the same major one.
  They get installed first. A plugin can't need itself, and plugins can't need each other in a loop.
- `permissions`: `files` (the sounds folder), `hotkeys`, `network`. Ask only for what it uses.
- `pages`: `[{ "id": "sounds", "title": "Sounds" }]`. `api`: function names like `playSound`.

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
- Never return anything louder than what came in by accident, and keep feedback below 1.
- It runs as WebAssembly with no files, network, clock or threads, and 64 MB of memory. Avoid other crates.

## Tests

Put them in `src/lib.rs`. Cover at least: a neutral setting leaves the voice alone (if it has one), the effect does what
its description says, small blocks sound the same as one big one, and extreme knobs stay finite and don't blow up.

    cargo test -p plugin-<id>
    rustup target add wasm32-unknown-unknown
    cargo build --release --target wasm32-unknown-unknown -p plugin-<id>

In the full app repo you can also hear it: `cargo run --release -- hear <id>`, or put a recording through it with
`cargo run --release -- render <id> in.wav out.wav`. Don't start `hear` yourself, it turns on the person's microphone.
You can't hear the result, so don't claim it sounds good. Say what you measured, and suggest what to listen for.

## Writing

Names and texts are for people playing games, not developers. Short, plain, a bit playful. No sales talk.
