# Stompbox app

- `plugins/` is the only place plugins exist. The website reads it from GitHub and only stores who installed what.
- A new plugin is a new folder in `plugins/`, on a branch called `plugin/<id>`. Pushing it opens the pull request, as
  github-actions. Don't open one yourself.
- Plugin pages are part of this app, not the website. Sounds and other personal files stay on the user's PC.
- `crates/plugin-format` defines the format shared with the website (`lib/manifest.ts` and `lib/deps.ts` in its repo).
  When it changes, change both and keep the files in `contract/` identical in the two repos.
- Plugin code only runs inside `plugin-host`, which gives it no access to the PC. A plugin that crashes or hangs is skipped.
- `Effect::process`, `Chain::process` and the callbacks in `engine/src/live.rs` run live on audio. No allocating, locking or waiting in them.
