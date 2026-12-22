# Stompbox app

The Windows app: voice effects, a soundboard and anything else plugins add. It looks like the website, runs
in the background, and has a command line for making plugins.
The website is a separate repo, normally checked out next to this one as `../web`.

    crates/plugin-format   plugin.json, and which plugins need which
    crates/engine          microphone, pedals, output
    crates/cable           the Stompbox microphone that games and Discord listen to
    crates/listen          windows of other programs, and the sound they play
    crates/plugin-host     runs plugin code in a WebAssembly sandbox
    crates/plugin-sdk      what plugins are built with
    crates/desktop         the app: its window (`ui/`), tray icon and settings
    crates/stompbox        the command line
    plugins/<id>           one project per plugin

    cargo run -p desktop                                     # the app
    cd crates/desktop && npx @tauri-apps/cli@2 build         # its installer, in target/release/bundle/nsis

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
`crates/cable/driver`. The app's first screen or the first `talk` installs it: one permission prompt, no restart, nothing to
download. While either runs, Stompbox is the default microphone, and the user's own comes back afterwards. If the app was killed, it comes back
the next time it starts. Uninstalling the app, or `remove-mic`, uninstalls the driver.

    cargo test -p cable -- --ignored --test-threads 1        # tests it for real, once installed

## Releasing a version

Change `version` in `Cargo.toml`, tell what's new at the top of `crates/desktop/ui/changelog.json` in every language (the app
shows it after updating, the website at `/changelog`, and a test fails without it), run `cargo check` so `Cargo.lock` follows, and push to `master`. Once the tests pass, CI
makes a GitHub release with the installer and the portable exe, and the website's download page offers it within a minute.
Older ones stay available there. Changes without a new version only reach people through the next one, except plugins,
which the app downloads by itself.

The app finds new versions through the website and updates itself (`src/updates.rs`): when it opens, unless that's turned
off in the settings, or with a button. It checks the file against the hash GitHub has for it. An installed app runs the
installer, and the portable one replaces its own file. Each version is tried only once by itself. To try it for real,
build two debug installers with STOMPBOX_SITE set and a `--config` that gives them another `productName`,
`mainBinaryName`, `identifier` and `version`, and no `installerHooks`, so they leave the real app and its microphone alone. Give them
another LOCALAPPDATA too, or they put back the default microphone while the real app is using it.

### Signing

Antivirus programs distrust apps that nobody signed. CI signs the app, its uninstaller and the installer with
`.github/sign.ps1` when the repo has the variable `SIGN_CERT`, the thumbprint of a code signing certificate. Until then it
warns and releases them unsigned. The certificate has to come from an authority Windows trusts: one made by ourselves
changes nothing for other people. Those keep the key in their cloud, so CI also needs a step before the build that logs in
to the one that's bought.

## The window

`crates/desktop/ui` is plain HTML, CSS and JavaScript, with no build step. It sends all settings back after every change, and
`src/voice.rs` works out what's different. The volumes, the noise gate, the noise reduction and the beep are in
`crates/engine/src/desk.rs`. `overlay.html` is a second window, over the user's game, that only opens when they want it. The look comes from the website's `globals.css`. Texts are in English in the
code and translated in `ui/locales`: a test fails if one is missing.

The microphone, the sounds and other programs each go through their own pedals (`Chains` in `crates/engine`). On the board,
`ui/lanes.js` decides what's connected to what, and `ui/graph.js` draws it and handles dragging. Sounds from the internet
come from myinstants.com, which has no API: when `src/online.rs` stops finding any, their pages have changed.

## The account

The app needs a login. It opens the website in the browser, the user logs in with Discord there, and the website sends a
one-time code to a port the app listens on. Discord's secret stays on the website. The app's key is kept by Windows'
Credential Manager. `src/account.rs` then keeps the board the same in both places and downloads the installed plugins,
which also work without internet.

After every change to `master` that passes the tests, GitHub builds the plugins and puts them on the `built` branch, where
the website gets them. To try it all on one PC:

    bash .github/build-plugins.sh                            # the website reads target/built while developing
    cd ../web && npm run dev
    STOMPBOX_SITE=http://localhost:3000 cargo run -p desktop # debug builds only, with settings of its own

## Plugins

A plugin is a folder in `plugins/` named after its id. It always has a `plugin.json`. Its code is a normal Rust project
in the same folder (`Cargo.toml`, `src/lib.rs`), and its pages, shown inside the app, go in `pages/<page id>.html`.
Voice effects implement `plugin_sdk::Effect` and call `export_effect!`, see `plugins/robot`. `plugin_sdk::voice` has the
parts they share, like changing the pitch. The rest of what plugins can do is in
`.claude/skills/stompbox-plugin/SKILL.md`.

Pages run in frames without access to the app, the PC or the internet. They ask with messages through `ui/stompbox.js`, and
`ui/plugins.js` checks what each plugin may do. `src/pages.rs` serves their files. Sounds are kept as WAV files in the
app's settings folder, and those uploaded to the website are copied there.

The app asks before it installs what was added on the website. Updates wait for the user too, except when they asked for
them on the website, or when only the build changed and not the version.

Plugins can need other plugins, which get installed first. A plugin can't need itself, and plugins can't need each other
in a loop: the tests fail if they do.
