#!/usr/bin/env bash
# Salin hanya file yang perlu dilayani ke dist/ (untuk uji lokal `wrangler pages dev dist`).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
rm -rf dist && mkdir -p dist/assets
cp -R _worker.js app dist/
cp assets/*.css dist/assets/
cp aevora.css data.json logo-aevora.png logo-vg.png favicon-aevora.png aevora-papan.png dist/
# file "rahasia" palsu: harus TIDAK bisa diakses lewat website
cp Cargo.toml dist/Cargo.toml
