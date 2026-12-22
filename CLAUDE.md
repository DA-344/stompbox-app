# Stompbox app

- `plugins/` is the only place plugins exist. The website reads it from GitHub and only stores who installed what.
- To make or change a plugin, follow `.claude/skills/stompbox-plugin/SKILL.md`. The website also sends that file to admins
  who connect their own Claude Code, so keep it true and complete.
- Each plugin gets a branch called `plugin/<id>`. Pushing it opens the pull request as github-actions, so don't open one.
- Plugin pages are part of this app, not the website. Sounds and other personal files stay on the user's PC.
- `crates/plugin-format` defines the format shared with the website (`lib/manifest.ts` and `lib/deps.ts` in its repo).
  When it changes, change both and keep the files in `contract/` identical in the two repos.
- Plugin code only runs inside `plugin-host`, which gives it no access to the PC. A plugin that crashes or hangs is skipped.
- `Effect::process`, `Chain::process` and the callbacks in `engine/src/live.rs` run live on audio. No allocating, locking or waiting in them.
- `crates/cable/driver` is signed by Microsoft: never edit, reformat or rebuild those files, only replace them all with a newer release.
