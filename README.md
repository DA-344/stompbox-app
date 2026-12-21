# Stompbox app

The Windows app: voice effects, a soundboard, and anything else plugins add. So far it has the plugin system's
foundations, and no audio or window yet.
The website is a separate repo, normally checked out next to this one as `../web`.

    crates/plugin-format   plugin.json, and which plugins need which
    crates/plugin-sdk      what plugins are built with
    crates/stompbox        the app
    plugins/<id>           one project per plugin

    cargo test --workspace
    cargo run -p stompbox -- check
    cargo run -p stompbox -- plan sound-editor

## Plugins

A plugin is a folder in `plugins/` named after its id. It always has a `plugin.json`. Its code is a normal Rust project
in the same folder (`Cargo.toml`, `src/lib.rs`), and its pages, shown inside the app, go in `pages/<page id>.html`.
Voice effects add `plugin-sdk.workspace = true` to their dependencies. Only `robot` has code so far.

Plugins can need other plugins, which get installed first. A plugin can't need itself, and plugins can't need each other
in a loop: the tests fail if they do.
