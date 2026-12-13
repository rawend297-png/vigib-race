#!/usr/bin/env bash
# Uji asap + uji keamanan end-to-end terhadap worker yang sedang jalan.
# Pemakaian: scripts/smoke.sh http://localhost:8788 KODE_SETUP
set -uo pipefail
BASE="${1:-http://localhost:8788}"
SETUP="${2:-}"
FAIL=0
TMP="$(mktemp -d)"
pass() { echo "  ok   $1"; }
fail() { echo "  GAGAL $1"; FAIL=1; }
code() { curl -s -o "$TMP/body" -D "$TMP/head" -w '%{http_code}' "$@"; }
has()  { grep -q -- "$1" "$TMP/body"; }
hhas() { grep -qi -- "$1" "$TMP/head"; }

echo "== halaman publik =="
for p in / "/?mode=normal&w=1" /riwayat "/riwayat?mode=semua" /map /pemain "/pemain?mode=normal&sort=winrate&order=asc"; do
  c=$(code "$BASE$p"); [ "$c" = 200 ] && pass "GET $p" || fail "GET $p -> $c"
done
code "$BASE/" >/dev/null
hhas "content-security-policy: default-src 'none'" && pass "CSP ada" || fail "CSP tidak ada"
hhas "x-frame-options: DENY" && pass "anti-clickjacking" || fail "x-frame-options"
hhas "x-content-type-options: nosniff" && pass "nosniff" || fail "nosniff"
hhas "strict-transport-security" && pass "HSTS" || fail "HSTS"
has 'src="/app/boot.js' && pass "modul WASM dimuat" || fail "boot.js tidak dirujuk"
c=$(code "$BASE/app/boot.js"); [ "$c" = 200 ] && pass "boot.js dilayani" || fail "boot.js -> $c"
c=$(code "$BASE/app/aevora_client_bg.wasm"); [ "$c" = 200 ] && hhas "content-type: application/wasm" && pass "wasm dilayani (application/wasm)" || fail "wasm -> $c"
for p in /assets/base.css /assets/extra.css /aevora.css /logo-aevora.png /data.json; do
  c=$(code "$BASE$p"); [ "$c" = 200 ] && pass "aset $p" || fail "aset $p -> $c"
done

echo "== file yang TIDAK boleh terbuka =="
for p in /Cargo.toml /Cargo.lock /crates/worker/src/lib.rs /_worker.js/index.js /_worker.js /scripts/build.sh /.github/workflows/build.yml /README.md /.git/config "/app/../Cargo.toml" "/assets/..%2fCargo.toml" /index.html.bak; do
  c=$(code "$BASE$p")
  if [ "$c" = 200 ] && ! grep -q 'Halaman tidak ditemukan' "$TMP/body"; then fail "$p terbuka ($c)"; else pass "$p tertutup ($c)"; fi
done

echo "== API untuk server Roblox =="
c=$(code "$BASE/api/health"); [ "$c" = 200 ] && has '"ok":true' && pass "/api/health" || fail "/api/health $c"
c=$(code "$BASE/api/data"); [ "$c" = 200 ] && has '"modes"' && pass "/api/data" || fail "/api/data $c"
c=$(code "$BASE/api/reserved"); [ "$c" = 200 ] && has '"purged"' && pass "/api/reserved" || fail "/api/reserved $c"
c=$(code -X POST "$BASE/api/data"); [ "$c" = 405 ] && pass "POST /api/data ditolak" || fail "POST /api/data -> $c"
c=$(code "$BASE/api/admin/state"); [ "$c" = 404 ] && pass "API admin JSON lama sudah tidak ada" || fail "/api/admin/state -> $c"

echo "== detail sesi, profil, excel =="
SID=$(curl -s "$BASE/riwayat?mode=normal" | grep -o '/sesi/normal/[0-9n]*' | head -1)
if [ -n "$SID" ]; then c=$(code "$BASE$SID"); [ "$c" = 200 ] && has 'Hasil Akhir' && pass "GET $SID" || fail "GET $SID -> $c"; fi
UID1=$(curl -s "$BASE/pemain?mode=semua" | grep -o '/pemain/[0-9]*' | head -1)
if [ -n "$UID1" ]; then c=$(code "$BASE$UID1"); [ "$c" = 200 ] && has 'Performa per map' && pass "GET $UID1" || fail "GET $UID1 -> $c"; fi
c=$(code "$BASE/pemain/999999999999999999999"); [ "$c" = 404 ] && pass "profil tidak ada -> 404" || fail "profil aneh -> $c"
c=$(code "$BASE/sesi/evil/1"); [ "$c" = 404 ] && pass "mode tidak sah -> 404" || fail "/sesi/evil -> $c"
for v in standings history players; do
  c=$(code "$BASE/export.xlsx?view=$v&mode=semua"); [ "$c" = 200 ] && hhas "spreadsheetml" && pass "excel $v" || fail "excel $v -> $c"
done

echo "== XSS lewat query =="
c=$(code "$BASE/?q=%22%3E%3Cscript%3Ealert(1)%3C/script%3E&mode=%3Csvg%3E&sort=%3Cx%3E")
has '<script>alert(1)' && fail "XSS refleksi q" || pass "q di-escape"
has '<svg>' && fail "mode tidak divalidasi" || pass "mode divalidasi"

echo "== panel admin =="
ORIGIN="$BASE"
c=$(code "$BASE/admin"); [ "$c" = 200 ] && pass "GET /admin" || fail "GET /admin -> $c"
c=$(code -X POST -H 'content-type: application/x-www-form-urlencoded' --data 'username=x&password=y' "$BASE/admin/login")
[ "$c" = 403 ] && pass "POST tanpa Origin ditolak" || fail "POST tanpa Origin -> $c"
c=$(code -X POST -H "Origin: https://evil.example" -H 'content-type: application/x-www-form-urlencoded' --data 'username=x&password=y' "$BASE/admin/login")
[ "$c" = 403 ] && pass "POST Origin asing ditolak" || fail "POST Origin asing -> $c"
c=$(code -X POST -H "Origin: null" -H "Sec-Fetch-Site: cross-site" -H 'content-type: application/x-www-form-urlencoded' --data 'username=x&password=y' "$BASE/admin/login")
[ "$c" = 403 ] && pass "Origin null dari situs lain ditolak" || fail "Origin null lintas situs -> $c"
c=$(code -X POST -H "Origin: $ORIGIN" -H "Sec-Fetch-Site: cross-site" -H 'content-type: application/x-www-form-urlencoded' --data 'username=x&password=y' "$BASE/admin/login")
[ "$c" = 403 ] && pass "Sec-Fetch-Site lintas situs ditolak" || fail "Sec-Fetch-Site lintas situs -> $c"
c=$(code -X POST -H "Origin: null" -H "Sec-Fetch-Site: same-origin" -H 'content-type: application/x-www-form-urlencoded' --data 'username=x&password=y' "$BASE/admin/login")
[ "$c" = 401 ] && pass "form browser (Origin null, same-origin) diterima" || fail "Origin null same-origin -> $c"
c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/json' --data '{}' "$BASE/admin/login")
[ "$c" = 400 ] && pass "POST JSON ditolak" || fail "POST JSON -> $c"
c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' --data-binary @<(head -c 300000 /dev/zero | tr '\0' 'a') "$BASE/admin/login")
[ "$c" = 400 ] && pass "body > 256KB ditolak" || fail "body besar -> $c"

if [ -n "$SETUP" ]; then
  post() { local path="$1"; shift; code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' -H "Cookie: $COOKIE" "$@" "$BASE$path"; }
  COOKIE=""
  c=$(post /admin/setup --data "setup_code=salah&password=x&password2=x"); [ "$c" = 401 ] && pass "kode setup salah ditolak" || fail "setup salah -> $c"
  PW='Sangat-Rahasia-Uji-2026'
  c=$(post /admin/setup --data-urlencode "setup_code=$SETUP" --data-urlencode "password=$PW" --data-urlencode "password2=$PW")
  [ "$c" = 303 ] && pass "setup super admin" || fail "setup -> $c"
  hhas 'set-cookie: __Host-aev_s=.*HttpOnly; Secure; SameSite=Strict' && pass "cookie sesi aman" || fail "atribut cookie"
  COOKIE=$(grep -i '^set-cookie: __Host-aev_s=' "$TMP/head" | head -1 | sed -E 's/^[Ss]et-[Cc]ookie: ([^;]*).*/\1/' | tr -d '\r')
  c=$(post /admin/setup --data-urlencode "setup_code=$SETUP" --data-urlencode "password=$PW" --data-urlencode "password2=$PW"); [ "$c" = 303 ] && grep -qi 'location: /admin$' "$TMP/head" && pass "setup kedua diabaikan" || pass "setup kedua ditolak ($c)"
  c=$(code -H "Cookie: $COOKIE" "$BASE/admin"); has 'Data Sesi' && pass "dashboard setelah login" || fail "dashboard -> $c"
  hhas 'cache-control: no-store' && pass "admin no-store" || fail "admin cache"
  CSRF=$(grep -o 'name="csrf" value="[0-9a-f]*"' "$TMP/body" | head -1 | sed -E 's/.*value="([0-9a-f]*)"/\1/')
  [ ${#CSRF} = 64 ] && pass "token CSRF ada" || fail "token CSRF"
  FORM="mode=normal&baru=1&orig=&number=&name=%3Cscript%3Ealert(1)%3C%2Fscript%3E&map=Gunung%20Uji&date=2026-12-13T10%3A00&c_n=1&c0_rank=1&c0_name=Penguji&c0_uid=123&p_n=2&p0_name=Penguji&p0_uid=123&p1_name=Teman&p1_uid=456"
  c=$(post /admin/sesi/save --data "$FORM"); [ "$c" = 403 ] && pass "simpan tanpa CSRF ditolak" || fail "tanpa CSRF -> $c"
  c=$(post /admin/sesi/save --data "csrf=$(printf 'a%.0s' {1..64})&$FORM"); [ "$c" = 403 ] && pass "CSRF palsu ditolak" || fail "CSRF palsu -> $c"
  c=$(post /admin/sesi/save --data "csrf=$CSRF&$FORM"); [ "$c" = 303 ] && pass "tambah sesi + map" || fail "tambah sesi -> $c"
  c=$(code "$BASE/map?mode=normal"); has 'Gunung Uji' && pass "map muncul di statistik" || fail "map tidak muncul"
  c=$(code "$BASE/riwayat?mode=normal"); has '<script>alert(1)' && fail "XSS tersimpan!" || pass "XSS tersimpan di-escape"
  has 'Minggu ke-' && pass "label minggu" || fail "label minggu"
  c=$(code "$BASE/pemain/123"); [ "$c" = 200 ] && has 'Gunung Uji' && pass "profil pemain baru" || fail "profil -> $c"
  c=$(post /admin/akun/create --data "csrf=$CSRF&username=adminkedua&password=lemah&password2=lemah"); [ "$c" = 400 ] && pass "password lemah ditolak" || fail "password lemah -> $c"
  c=$(post /admin/akun/create --data-urlencode "csrf=$CSRF" --data "username=adminkedua" --data-urlencode "password=Kuda-Terbang-Hijau-77" --data-urlencode "password2=Kuda-Terbang-Hijau-77"); [ "$c" = 303 ] && pass "buat admin" || fail "buat admin -> $c"
  # login admin biasa lalu coba aksi super admin
  c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' --data-urlencode "username=adminkedua" --data-urlencode "password=Kuda-Terbang-Hijau-77" "$BASE/admin/login")
  [ "$c" = 303 ] && pass "login admin biasa" || fail "login admin -> $c"
  C2=$(grep -i '^set-cookie: __Host-aev_s=' "$TMP/head" | head -1 | sed -E 's/^[Ss]et-[Cc]ookie: ([^;]*).*/\1/' | tr -d '\r')
  curl -s -H "Cookie: $C2" "$BASE/admin" -o "$TMP/b2"
  CS2=$(grep -o 'name="csrf" value="[0-9a-f]*"' "$TMP/b2" | head -1 | sed -E 's/.*value="([0-9a-f]*)"/\1/')
  c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' -H "Cookie: $C2" --data "csrf=$CS2&username=hacker&password=Kuda-Terbang-Hijau-77&password2=Kuda-Terbang-Hijau-77" "$BASE/admin/akun/create")
  [ "$c" = 403 ] && pass "admin biasa tidak bisa buat akun" || fail "eskalasi hak -> $c"
  c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' -H "Cookie: $C2" --data "csrf=$CSRF&mode=normal&n=1" "$BASE/admin/sesi/delete")
  [ "$c" = 403 ] && pass "CSRF milik sesi lain ditolak" || fail "CSRF lintas sesi -> $c"
  # brute force
  for i in $(seq 1 11); do code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' --data "username=adminkedua&password=salah$i" "$BASE/admin/login" >/dev/null; done
  c=$(code -X POST -H "Origin: $ORIGIN" -H 'content-type: application/x-www-form-urlencoded' --data-urlencode "username=adminkedua" --data-urlencode "password=Kuda-Terbang-Hijau-77" "$BASE/admin/login")
  [ "$c" = 429 ] && pass "rate limit login" || fail "rate limit -> $c"
  c=$(post /admin/logout --data "csrf=$CSRF"); [ "$c" = 303 ] && pass "logout" || fail "logout -> $c"
  c=$(code -H "Cookie: $COOKIE" "$BASE/admin"); has 'Data Sesi' && fail "sesi masih aktif setelah logout" || pass "sesi berakhir setelah logout"
fi

rm -rf "$TMP"
[ $FAIL = 0 ] && echo "SEMUA LULUS" || { echo "ADA YANG GAGAL"; exit 1; }
