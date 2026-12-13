#!/usr/bin/env python3
"""Uji panel admin di browser sungguhan (Chromium), bukan curl:
setup → pasang kode akses berkarakter khusus → perangkat baru memasukkan kode → login → edit sesi.
Pemakaian: python3 scripts/browser_test.py http://localhost:8788 KODE_SETUP"""
import asyncio, sys
from playwright.async_api import async_playwright

B = sys.argv[1].rstrip("/")
SETUP = sys.argv[2]
PW = "Sangat-Rahasia-Uji-2026"
# kode uji 64 karakter dengan simbol yang harus di-encode form (& + % = # $ ! ( ) ~ ^ *)
GATE = "Zq7#Lm$2pX!8vR&4tN*6wB@0yC^3kD(9sF)1hG_5jH-7aJ+2eK=8uM~4oP%6iQ!3"
assert len(GATE) == 64
fails = []


def check(ok, msg):
    print(("  ok   " if ok else "  GAGAL ") + msg)
    if not ok:
        fails.append(msg)


async def main():
    async with async_playwright() as p:
        b = await p.chromium.launch()
        c1 = await b.new_context()
        pg = await c1.new_page()
        await pg.goto(B + "/admin")
        await pg.fill("input[name=setup_code]", SETUP)
        await pg.fill("#sp", PW)
        await pg.fill("#sp2", PW)
        await pg.click("button[type=submit]")
        await pg.wait_for_load_state()
        check("Data Sesi" in await pg.inner_text("body"), "setup lewat browser → dashboard")

        await pg.goto(B + "/admin/kode-akses")
        await pg.fill("input[name=code]", GATE)
        await pg.fill("input[name=code2]", GATE)
        await pg.click("form[action='/admin/kode-akses'] button[type=submit]")
        await pg.wait_for_load_state()
        check("Kode akses panel disimpan" in await pg.inner_text("body"), "pasang kode akses lewat browser")

        c2 = await b.new_context()
        p2 = await c2.new_page()
        await p2.goto(B + "/admin")
        check(await p2.locator("#k").count() == 1, "perangkat baru diminta kode akses")
        await p2.fill("#k", "kode-salah-123")
        await p2.click("button[type=submit]")
        await p2.wait_for_load_state()
        check("Kode akses salah" in await p2.inner_text("body"), "kode salah ditolak")
        await p2.fill("#k", GATE)
        await p2.click("button[type=submit]")
        await p2.wait_for_load_state()
        body = await p2.inner_text("body")
        check("Username" in body and "Masuk" in body, "kode benar → halaman login")
        await p2.fill("#u", "Hanrietsuki")
        await p2.fill("#p", PW)
        await p2.click("button[type=submit]")
        await p2.wait_for_load_state()
        check("Data Sesi" in await p2.inner_text("body"), "login lewat browser")

        await p2.goto(B + "/admin/sesi/edit?mode=normal&baru=1")
        await p2.fill("#sessMap", "Map Browser")
        await p2.fill("input[name=c0_name]", "Uji")
        await p2.fill("input[name=c0_rank]", "1")
        await p2.fill("input[name=c0_uid]", "77")
        await p2.click("form[action='/admin/sesi/save'] button[type=submit]")
        await p2.wait_for_load_state()
        check("Sesi ditambahkan" in await p2.inner_text("body"), "tambah sesi lewat browser")
        await p2.click("form[action='/admin/logout'] button")
        await p2.wait_for_load_state()
        check("Anda sudah keluar" in await p2.inner_text("body"), "logout lewat browser")
        await b.close()
    print("SEMUA LULUS" if not fails else "ADA YANG GAGAL")
    sys.exit(1 if fails else 0)


asyncio.run(main())
