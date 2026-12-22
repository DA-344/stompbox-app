#!/usr/bin/env bash
# Builds every plugin that has something in it into target/built, the way the website hands them to the app:
# index.json with each one's manifest and hashes, <id>.wasm for pedals, and <id>.json with the files of its pages.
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
  const hash = (file) => fs.existsSync(file) ? require("crypto").createHash("sha256").update(fs.readFileSync(file)).digest("hex") : null;
  const index = fs.readdirSync("plugins").sort().flatMap((id) => {
    const pages = fs.globSync(`plugins/${id}/pages/*.{html,css,js}`).sort().filter((f) => !f.endsWith("-test.js"));
    if (pages.length) {
      const files = Object.fromEntries(pages.map((f) => [`pages/${require("path").basename(f)}`, fs.readFileSync(f, "utf8").replaceAll("\r\n", "\n")]));
      fs.writeFileSync(`${out}/${id}.json`, JSON.stringify(files));
    }
    const built = { manifest: JSON.parse(fs.readFileSync(`plugins/${id}/plugin.json`, "utf8")), sha256: hash(`${out}/${id}.wasm`), pages: hash(`${out}/${id}.json`) };
    return built.sha256 || built.pages ? [built] : [];
  });
  fs.writeFileSync(`${out}/index.json`, JSON.stringify(index, null, 2) + "\n");
  console.log(index.map((p) => `${p.manifest.id} ${p.manifest.version} ${[p.sha256 && "code", p.pages && "pages"].filter(Boolean).join(" and ")}`).join("\n"));
'
