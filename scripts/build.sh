#!/usr/bin/env bash
# Build semua bagian Rust → artefak yang dilayani Cloudflare Pages:
#   _worker.js/   worker Rust (WASM) — Pages "advanced mode" (direktori)
#   app/          modul browser Rust (WASM) + loader
# Butuh: rustup target wasm32-unknown-unknown, worker-build, wasm-bindgen-cli (versi = Cargo.lock).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "== worker (Cloudflare) =="
( cd crates/worker && worker-build --release )
OUT=crates/worker/build
ls -R "$OUT"
rm -rf _worker.js
mkdir -p _worker.js
cp -R "$OUT"/. _worker.js/
# wasm-pack/worker-build menaruh .gitignore "*" dan package.json/.tmp: buang supaya artefak bisa di-commit
rm -rf _worker.js/.gitignore _worker.js/package.json _worker.js/.tmp
python3 scripts/compat.py _worker.js/index.js
# entry Pages advanced mode harus _worker.js/index.js
if [ ! -f _worker.js/index.js ]; then
  if [ -f _worker.js/worker/shim.mjs ]; then
    printf 'export { default } from "./worker/shim.mjs";\nexport * from "./worker/shim.mjs";\n' > _worker.js/index.js
  else
    echo "entry worker tidak ditemukan" >&2; exit 1
  fi
fi

echo "== client (browser) =="
cargo build -p aevora-client --release --target wasm32-unknown-unknown
rm -rf app
wasm-bindgen --target web --no-typescript --out-dir app --out-name aevora_client \
  target/wasm32-unknown-unknown/release/aevora_client.wasm
if command -v wasm-opt >/dev/null; then wasm-opt -Oz -o app/aevora_client_bg.wasm app/aevora_client_bg.wasm || true; fi
rm -f app/.gitignore app/package.json
printf '// dibuat otomatis oleh scripts/build.sh — memuat modul Rust/WASM\nimport init from "./aevora_client.js";\ninit();\n' > app/boot.js
ls -la _worker.js app
du -sh _worker.js app
