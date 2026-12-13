# aevora-race

AEVORA Race — Buku Juara & Klasemen Live (ÆVORA OBSTACLE) · https://aevora-race.pages.dev

Seluruh logika ditulis dalam **Rust**:

| Bagian | Crate | Jalan di |
| --- | --- | --- |
| Data, overlay admin, statistik, render HTML, ekspor Excel | `crates/core` | dipakai worker (dan bisa diuji dengan `cargo test`) |
| Server (`_worker.js`, Cloudflare Pages advanced mode) | `crates/worker` | Cloudflare (WASM) |
| Interaksi di browser | `crates/client` | browser (WASM) |

Website tetap berfungsi penuh walaupun WebAssembly/JavaScript dimatikan (semua halaman dirender server);
modul browser hanya menambah navigasi tanpa reload, pencarian & urut tabel instan, auto-refresh 30 detik,
notifikasi dan konfeti saat ada sesi baru.

## Fitur

- **Klasemen** per mode (Liga / Normal / Team), bisa difilter **per minggu**.
- **Riwayat Sesi** dikelompokkan per minggu (**Minggu ke-N** dihitung sejak minggu sesi pertama, Senin–Minggu WIB),
  rekap per minggu, filter map.
- **Hasil per sesi** (`/sesi/<mode>/<id>`): posisi lengkap, poin, tim, peserta yang tidak finish, minggu & map,
  tombol sesi sebelumnya/berikutnya.
- **Statistik Map** (`/map`): jumlah sesi, rata-rata peserta, finish rate, pemain unik, juara terbanyak per map.
- **Statistik Pemain** (`/pemain`): sesi, juara 1, podium, finish, % finish, % menang, posisi rata-rata,
  poin liga, minggu aktif, map favorit — bisa diurutkan & dicari.
- **Profil pemain** (`/pemain/<userId>`): ringkasan per mode, grafik aktivitas per minggu, performa per map,
  riwayat sesi.
- **Download Excel** untuk klasemen, riwayat, dan statistik pemain.
- **Panel Admin** (`/admin`): edit/tambah/hapus sesi (termasuk **Map**), klasemen liga, akun admin, kode akses, log.

### Data map dari game

Tambahkan field `map` (teks, maks. 48 karakter) di setiap sesi yang dikirim server Roblox ke `data.json`:

```json
{ "sessionNumber": 27, "timestamp": 1795967724, "map": "Gunung Emas", "champions": [...], "participants": [...] }
```

`mapName` juga diterima. Sesi lama tanpa map bisa diisi dari Panel Admin → Edit.

## Endpoint untuk server Roblox (tidak berubah)

- `GET /api/data` — data publik setelah edit admin.
- `GET /api/reserved` — nomor sesi terpakai & daftar hapus permanen (`purged`).
- `GET /api/health`

## Konfigurasi Cloudflare Pages

- KV namespace binding: `RACE_KV` (sama seperti sebelumnya; akun admin, overlay, dan log lama tetap terbaca).
- Secret opsional:
  - `GITHUB_TOKEN` — fine-grained token, **hanya repo ini**, izin *Contents: Read and write*. Hapus permanen
    ikut membersihkan `data.json`.
  - `SETUP_CODE` — hanya dibutuhkan untuk membuat Super Admin di deployment baru (min. 12 karakter).
- Variabel opsional: `GITHUB_REPO`, `GITHUB_BRANCH`, `PBKDF2_ITER` (10000–100000, default 10000 — naikkan ke 100000 kalau memakai Workers Paid; hash lama otomatis di-upgrade saat login).
- Build command: *kosong*, output directory: `/` (artefak WASM sudah di-commit oleh GitHub Actions).

## Keamanan

- Semua HTML dirender server dengan escape ketat; tidak ada script inline. CSP: `default-src 'none'`,
  `script-src 'self' 'wasm-unsafe-eval'`, `frame-ancestors 'none'`, dll. + HSTS, nosniff, COOP/CORP,
  Permissions-Policy.
- Hanya file dalam daftar putih yang dilayani (source code, Cargo, workflow tidak pernah terbuka).
- Login: PBKDF2-SHA256 (WebCrypto) dengan rehash otomatis ke iterasi lebih tinggi, perbandingan waktu-konstan,
  hitungan palsu untuk username yang tidak ada, rate limit per IP dan per username.
- Sesi: token 256-bit di cookie `__Host-` (HttpOnly, Secure, SameSite=Strict); KV hanya menyimpan hash token.
  Ganti/reset password atau "Keluarkan semua sesi" langsung mematikan sesi lain.
- Setiap POST: cek `Origin`/`Sec-Fetch-Site`, `Content-Type`, batas ukuran 256 KB, dan token CSRF per sesi.
- Setup awal dikunci dengan secret `SETUP_CODE`; kode akses panel (gerbang) opsional di depan login.
- Ekspor Excel menulis teks sebagai string, bukan rumus (aman dari formula injection).
- URL avatar hanya dari `tr.rbxcdn.com`, warna tim hanya hex valid.

## Pengembangan

```bash
cargo test -p aevora-core -p aevora-worker               # unit test
cargo run -p aevora-core --example preview -- data.json /tmp/prev   # render halaman ke HTML statis
scripts/build.sh && scripts/stage.sh                      # build WASM (butuh worker-build & wasm-bindgen-cli)
npx wrangler pages dev dist --kv RACE_KV --binding SETUP_CODE=kode-setup-lokal-123
scripts/smoke.sh http://localhost:8788 kode-setup-lokal-123   # uji end-to-end + keamanan
```
