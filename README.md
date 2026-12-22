# Stompbox app

The Windows app: voice effects, a soundboard, and anything else plugins add. So far it runs voice effects live from a
terminal. There's no window yet.
The website is a separate repo, normally checked out next to this one as `../web`.

    crates/plugin-format   plugin.json, and which plugins need which
    crates/engine          microphone, pedals, output
    crates/cable           the Stompbox microphone that games and Discord listen to
    crates/plugin-host     runs plugin code in a WebAssembly sandbox
    crates/plugin-sdk      what plugins are built with
    crates/stompbox        the app
    plugins/<id>           one project per plugin

    cargo test --workspace
    cargo run -p stompbox -- check
    cargo run -p stompbox -- plan sound-editor

    rustup target add wasm32-unknown-unknown                 # once, plugins are built for it
    cargo run --release -- talk robot                        # games and Discord hear you through it
    cargo run --release -- hear robot                        # hear yourself through it, with headphones
    cargo run --release -- hear robot tone=200 --mic usb     # other knobs, other microphone
    cargo run --release -- render robot in.wav out.wav

## The microphone

Windows can't have a virtual microphone without a driver, so a small signed one is built into the app, see
`crates/cable/driver`. The first `talk` installs it: one permission prompt, no restart, nothing to download. While `talk`
runs, Stompbox is the default microphone, and the user's own comes back afterwards. If the app was killed, it comes back
the next time it starts. `remove-mic` uninstalls the driver.

    cargo test -p cable -- --ignored --test-threads 1        # tests it for real, once installed

## Plugins

A plugin is a folder in `plugins/` named after its id. It always has a `plugin.json`. Its code is a normal Rust project
in the same folder (`Cargo.toml`, `src/lib.rs`), and its pages, shown inside the app, go in `pages/<page id>.html`.
Voice effects implement `plugin_sdk::Effect` and call `export_effect!`, see `plugins/robot`. Only `robot` has code so far.

Plugins can need other plugins, which get installed first. A plugin can't need itself, and plugins can't need each other
in a loop: the tests fail if they do.
