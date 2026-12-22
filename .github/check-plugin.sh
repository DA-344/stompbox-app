#!/usr/bin/env bash
# Checks one plugin: bash .github/check-plugin.sh <id>
set -euo pipefail
export CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never

id=$1
if ! [[ $id =~ ^[a-z][a-z0-9-]{0,39}$ && -f plugins/$id/plugin.json ]]; then
  echo "There's no plugins/$id/plugin.json, which is what the branch plugin/$id is for."
  exit 1
fi

echo "All plugins fit together:"
cargo test --quiet -p plugin-format
echo "The plugin's own tests:"
cargo test --quiet -p "plugin-$id"

if ! grep -Eq '"pedal"[[:space:]]*:[[:space:]]*null' "plugins/$id/plugin.json"; then
  echo "It builds for the app:"
  rustup target add wasm32-unknown-unknown 2>/dev/null
  cargo build --quiet --release --target wasm32-unknown-unknown -p "plugin-$id"
  if ! grep -qs stompbox_process "target/wasm32-unknown-unknown/release/plugin_${id//-/_}.wasm"; then
    echo "It has a pedal but no effect yet: write one and call plugin_sdk::export_effect! with it."
    exit 1
  fi
fi
for page in $(node -p 'JSON.parse(fs.readFileSync(process.argv[1])).pages.map((p) => p.id).join(" ")' "plugins/$id/plugin.json"); do
  if [ ! -f "plugins/$id/pages/$page.html" ]; then echo "The page $page needs a file, pages/$page.html."; exit 1; fi
done
if compgen -G "plugins/$id/pages/*.js" > /dev/null; then
  echo "Its scripts can be read:"
  for script in plugins/"$id"/pages/*.js; do node --input-type=module --check < "$script"; done
  if compgen -G "plugins/$id/pages/*-test.js" > /dev/null; then node --test plugins/"$id"/pages/*-test.js; fi
fi
echo "Passed."
