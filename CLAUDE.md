# Stompbox app

- `plugins/` is the only place plugins exist. The website reads it from GitHub and only stores who installed what.
- To make or change a plugin, follow `.claude/skills/stompbox-plugin/SKILL.md`. The website also sends that file to admins
  who connect their own Claude Code, so keep it true and complete.
- Each plugin gets a branch called `plugin/<id>`. Pushing it opens the pull request as github-actions, so don't open one.
- The website sends source editors' changes to the app to `source/<id>` branches, and the same workflow opens and checks them.
  It gives them this file and the README too. The rules for which files they can change are in `lib/source.ts` in its repo.
- This repo is public: nothing secret or personal in code, commits, or pull requests.
- Plugin pages only run in the frames of `ui/plugins.js`, never in the window itself: that page can run the app's commands.
  What `ui/stompbox.js` and `ui/look.css` offer is used by published plugins, so don't break it, and keep the skill file true.
- Plugin pages are part of this app, not the website. Sounds and other personal files stay on the user's PC.
- `crates/plugin-format` defines the format shared with the website (`lib/manifest.ts` and `lib/deps.ts` in its repo).
  When it changes, change both and keep the files in `contract/` identical in the two repos.
- Plugin code only runs inside `plugin-host`, which gives it no access to the PC. A plugin that crashes or hangs is skipped.
- `Effect::process`, `Chain::process` and the callbacks in `engine/src/live.rs` run live on audio. No allocating, locking or waiting in them.
- `crates/cable/driver` is signed by Microsoft: never edit, reformat or rebuild those files, only replace them all with a newer release.
- The app downloads plugins through the website (`src/site.rs`, `app/api/app` in its repo). When one side changes, change both.
- A new `version` in `Cargo.toml` on `master` releases the app to everyone. Only change it when asked to release.
- Every version needs its changes in `crates/desktop/ui/changelog.json`, in every language, written for the people who use it.
- Installed apps update themselves from the releases. The names `*-setup.exe` and `*-portable.exe`, and `/api/app/version` and
  `/download/<version>/<kind>` on the website, have to stay as they are, or people get stuck on an old version.
- Never commit to the `built` branch. CI replaces it with the plugins built from `master`.
- `crates/desktop/ui` copies the website's look and its 7 languages. A new text needs a translation in every `ui/locales` file.
