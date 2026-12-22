#!/usr/bin/env bash
# Builds every plugin that has code into target/built, the way the website hands them to the app:
# index.json with each one's manifest and hash, and <id>.wasm.
set -euo pipefail
export target=wasm32-unknown-unknown out=target/built
rustup target add $target 2>/dev/null
rm -rf $out && mkdir -p $out

for file in $(grep -l 'export_effect!' plugins/*/src/lib.rs); do
  id=$(basename "$(dirname "$(dirname "$file")")")
  cargo build --quiet --release --target $target -p "plugin-$id"
  cp "target/$target/release/plugin_${id//-/_}.wasm" "$out/$id.wasm"
done

node -e '
  const fs = require("fs"), { out } = process.env;
  const index = fs.readdirSync(out).sort().map((file) => ({
    manifest: JSON.parse(fs.readFileSync(`plugins/${file.replace(".wasm", "")}/plugin.json`, "utf8")),
    sha256: require("crypto").createHash("sha256").update(fs.readFileSync(`${out}/${file}`)).digest("hex"),
  }));
  fs.writeFileSync(`${out}/index.json`, JSON.stringify(index, null, 2) + "\n");
  console.log(index.map((p) => `${p.manifest.id} ${p.manifest.version} ${p.sha256}`).join("\n"));
'
