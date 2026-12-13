#!/usr/bin/env python3
"""Jadikan output worker-build kompatibel dengan bundler Cloudflare Pages (wrangler/esbuild lama):
- `import source X from "./x.wasm"` (sintaks baru) -> `import X from "./x.wasm"` (WebAssembly.Module, sama)
- `import { tracing as t } from "cloudflare:workers"` -> import namespace (tidak gagal walau runtime belum punya)."""
import re, sys
p = sys.argv[1]
s = open(p, encoding="utf-8").read()
s, n1 = re.subn(r'import\s+source\s+([A-Za-z_$][\w$]*)\s+from\s*("[^"]+\.wasm")', r'import \1 from\2', s)
s, n2 = re.subn(r'import\s*\{\s*tracing\s+as\s+([A-Za-z_$][\w$]*)\s*\}\s*from\s*"cloudflare:workers";?',
                lambda m: f'import*as __cfw_{m.group(1)} from"cloudflare:workers";var {m.group(1)}=__cfw_{m.group(1)}.tracing;', s)
if "import source" in s:
    sys.exit("masih ada 'import source'")
open(p, "w", encoding="utf-8").write(s)
print(f"compat: {n1} import wasm, {n2} import tracing diubah")
