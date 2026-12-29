#!/usr/bin/env python3
"""Cross-language token benchmark on the 30-task F9/D1 corpus.

Compares LLIR compact (.llir), LLH readable (.llh), Python 3, JavaScript (Node.js),
Go, C (C11 via gcc), and Rust (rustc) on identical tasks. Every supported snippet is
compiled/executed and asserted to print the exact expected stdout. Tasks lacking a
zero-dependency stdlib primitive in a language are recorded explicitly as unsupported
(never fabricated).

Reports both o200k_base and cl100k_base token counts (plus UTF-8 bytes) for:
  1. All tasks supported by each language individually (with exact counts).
  2. The matched subset supported by ALL 7 languages with zero third-party deps.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import tiktoken

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from f9_task_corpus import LLIRC, TASKS

ENC_O200K = tiktoken.get_encoding("o200k_base")
ENC_CL100K = tiktoken.get_encoding("cl100k_base")

LANGS = ("llir", "llh", "python", "js", "go", "c", "rust")

# Idiomatic, minimal, zero-third-party-dep implementations for each task.
# Tuple form ("UNSUPPORTED", reason) marks tasks needing external deps or lacking stdlib primitives.
IMPL: dict[str, dict[str, str | tuple[str, str]]] = {
    "fibonacci_sum": {
        "python": "def fib(n):\n    if n <= 1:\n        return n\n    return fib(n - 1) + fib(n - 2)\nprint(fib(10))\n",
        "js": "function fib(n) {\n  if (n <= 1) return n;\n  return fib(n - 1) + fib(n - 2);\n}\nconsole.log(fib(10));\n",
        "go": "package main\nimport \"fmt\"\nfunc fib(n int) int {\n\tif n <= 1 {\n\t\treturn n\n\t}\n\treturn fib(n-1) + fib(n-2)\n}\nfunc main() { fmt.Println(fib(10)) }\n",
        "c": "#include <stdio.h>\nint fib(int n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }\nint main(void) { printf(\"%d\\n\", fib(10)); }\n",
        "rust": "fn fib(n: i64) -> i64 {\n    if n <= 1 { n } else { fib(n - 1) + fib(n - 2) }\n}\nfn main() { println!(\"{}\", fib(10)); }\n",
    },
    "capability_shell_gate": {
        "python": "import subprocess\nsubprocess.run([\"echo\", \"ok\"], check=True, stdout=subprocess.DEVNULL)\nprint(\"ok\")\n",
        "js": "const { execFileSync } = require(\"child_process\");\nexecFileSync(\"echo\", [\"ok\"]);\nconsole.log(\"ok\");\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"os/exec\"\n)\nfunc main() {\n\t_ = exec.Command(\"echo\", \"ok\").Run()\n\tfmt.Println(\"ok\")\n}\n",
        "c": "#include <stdio.h>\n#include <stdlib.h>\nint main(void) {\n    if (system(\"echo ok >/dev/null\") != 0) return 1;\n    puts(\"ok\");\n}\n",
        "rust": "use std::process::Command;\nfn main() {\n    let s = Command::new(\"echo\").arg(\"ok\").output().unwrap();\n    assert!(s.status.success());\n    println!(\"ok\");\n}\n",
    },
    "cli_args_default": {
        "python": "import sys\nargs = sys.argv[1:]\nprint(args[args.index(\"--missing\") + 1] if \"--missing\" in args else \"fallback\")\n",
        "js": "const args = process.argv.slice(2);\nconst i = args.indexOf(\"--missing\");\nconsole.log(i >= 0 && i + 1 < args.length ? args[i + 1] : \"fallback\");\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"os\"\n)\nfunc main() {\n\tval := \"fallback\"\n\tfor i := 1; i+1 < len(os.Args); i++ {\n\t\tif os.Args[i] == \"--missing\" {\n\t\t\tval = os.Args[i+1]\n\t\t}\n\t}\n\tfmt.Println(val)\n}\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(int argc, char **argv) {\n    const char *v = \"fallback\";\n    for (int i = 1; i + 1 < argc; i++)\n        if (strcmp(argv[i], \"--missing\") == 0) v = argv[i + 1];\n    puts(v);\n}\n",
        "rust": "fn main() {\n    let args: Vec<String> = std::env::args().collect();\n    let mut val = \"fallback\";\n    for i in 1..args.len().saturating_sub(1) {\n        if args[i] == \"--missing\" { val = &args[i + 1]; }\n    }\n    println!(\"{}\", val);\n}\n",
    },
    "cli_env_missing_gate": {
        "python": "import os\nprint(len(os.environ.get(\"LLIR_D1_DEFINITELY_UNSET_VAR\", \"\")))\n",
        "js": "console.log((process.env.LLIR_D1_DEFINITELY_UNSET_VAR || \"\").length);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"os\"\n)\nfunc main() { fmt.Println(len(os.Getenv(\"LLIR_D1_DEFINITELY_UNSET_VAR\"))) }\n",
        "c": "#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\nint main(void) {\n    const char *v = getenv(\"LLIR_D1_DEFINITELY_UNSET_VAR\");\n    printf(\"%zu\\n\", v ? strlen(v) : 0);\n}\n",
        "rust": "fn main() {\n    let v = std::env::var(\"LLIR_D1_DEFINITELY_UNSET_VAR\").unwrap_or_default();\n    println!(\"{}\", v.len());\n}\n",
    },
    "cli_exit_math": {
        "python": "def clamp(x, lo, hi):\n    if x < lo:\n        return lo\n    if x > hi:\n        return hi\n    return x\nprint(clamp(-5, 0, 10) + clamp(42, 0, 10))\n",
        "js": "function clamp(x, lo, hi) {\n  if (x < lo) return lo;\n  if (x > hi) return hi;\n  return x;\n}\nconsole.log(clamp(-5, 0, 10) + clamp(42, 0, 10));\n",
        "go": "package main\nimport \"fmt\"\nfunc clamp(x, lo, hi int) int {\n\tif x < lo { return lo }\n\tif x > hi { return hi }\n\treturn x\n}\nfunc main() { fmt.Println(clamp(-5, 0, 10) + clamp(42, 0, 10)) }\n",
        "c": "#include <stdio.h>\nint clamp(int x, int lo, int hi) { return x < lo ? lo : (x > hi ? hi : x); }\nint main(void) { printf(\"%d\\n\", clamp(-5, 0, 10) + clamp(42, 0, 10)); }\n",
        "rust": "fn clamp(x: i64, lo: i64, hi: i64) -> i64 {\n    if x < lo { lo } else if x > hi { hi } else { x }\n}\nfn main() { println!(\"{}\", clamp(-5, 0, 10) + clamp(42, 0, 10)); }\n",
    },
    "import_std_strings": {
        "python": "print(\"prefix_ok\".removeprefix(\"prefix_\"))\n",
        "js": "const s = \"prefix_ok\", p = \"prefix_\";\nconsole.log(s.startsWith(p) ? s.slice(p.length) : s);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\nfunc main() { fmt.Println(strings.TrimPrefix(\"prefix_ok\", \"prefix_\")) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) {\n    const char *s = \"prefix_ok\", *p = \"prefix_\";\n    size_t n = strlen(p);\n    puts(strncmp(s, p, n) == 0 ? s + n : s);\n}\n",
        "rust": "fn main() {\n    let s = \"prefix_ok\";\n    println!(\"{}\", s.strip_prefix(\"prefix_\").unwrap_or(s));\n}\n",
    },
    "conv_loop_sum": {
        "python": "s = 0\ni = 1\nwhile i <= 10:\n    s += i\n    i += 1\nprint(s)\n",
        "js": "let s = 0, i = 1;\nwhile (i <= 10) { s += i; i++; }\nconsole.log(s);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() {\n\ts, i := 0, 1\n\tfor i <= 10 { s += i; i++ }\n\tfmt.Println(s)\n}\n",
        "c": "#include <stdio.h>\nint main(void) {\n    int s = 0, i = 1;\n    while (i <= 10) { s += i; i++; }\n    printf(\"%d\\n\", s);\n}\n",
        "rust": "fn main() {\n    let (mut s, mut i) = (0, 1);\n    while i <= 10 { s += i; i += 1; }\n    println!(\"{}\", s);\n}\n",
    },
    "conv_branch_else": {
        "python": "def parity(n):\n    return \"even\" if n % 2 == 0 else \"odd\"\nprint(f\"{parity(4)}:{parity(7)}\")\n",
        "js": "const parity = (n) => (n % 2 === 0 ? \"even\" : \"odd\");\nconsole.log(`${parity(4)}:${parity(7)}`);\n",
        "go": "package main\nimport \"fmt\"\nfunc parity(n int) string {\n\tif n%2 == 0 { return \"even\" }\n\treturn \"odd\"\n}\nfunc main() { fmt.Println(parity(4) + \":\" + parity(7)) }\n",
        "c": "#include <stdio.h>\nconst char *parity(int n) { return n % 2 == 0 ? \"even\" : \"odd\"; }\nint main(void) { printf(\"%s:%s\\n\", parity(4), parity(7)); }\n",
        "rust": "fn parity(n: i64) -> &'static str {\n    if n % 2 == 0 { \"even\" } else { \"odd\" }\n}\nfn main() { println!(\"{}:{}\", parity(4), parity(7)); }\n",
    },
    "conv_nested_calls": {
        "python": "def inc(x): return x + 1\ndef dbl(x): return x * 2\nprint(dbl(inc(dbl(3))))\n",
        "js": "const inc = (x) => x + 1;\nconst dbl = (x) => x * 2;\nconsole.log(dbl(inc(dbl(3))));\n",
        "go": "package main\nimport \"fmt\"\nfunc inc(x int) int { return x + 1 }\nfunc dbl(x int) int { return x * 2 }\nfunc main() { fmt.Println(dbl(inc(dbl(3)))) }\n",
        "c": "#include <stdio.h>\nint inc(int x) { return x + 1; }\nint dbl(int x) { return x * 2; }\nint main(void) { printf(\"%d\\n\", dbl(inc(dbl(3)))); }\n",
        "rust": "fn inc(x: i64) -> i64 { x + 1 }\nfn dbl(x: i64) -> i64 { x * 2 }\nfn main() { println!(\"{}\", dbl(inc(dbl(3)))); }\n",
    },
    "conv_string_escapes": {
        "python": "msg = \"a\\tb\"\nprint(len(msg))\n",
        "js": "const msg = \"a\\tb\";\nconsole.log(msg.length);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { msg := \"a\\tb\"; fmt.Println(len(msg)) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) { const char *msg = \"a\\tb\"; printf(\"%zu\\n\", strlen(msg)); }\n",
        "rust": "fn main() { let msg = \"a\\tb\"; println!(\"{}\", msg.len()); }\n",
    },
    "dbg_result_ok_err": {
        "python": "def div_safe(a, b):\n    if b == 0:\n        return (False, \"zero\")\n    return (True, a // b)\nok, val = div_safe(20, 4)\nprint(f\"{int(ok)}:{val}\")\n",
        "js": "function divSafe(a, b) {\n  return b === 0 ? [false, \"zero\"] : [true, Math.trunc(a / b)];\n}\nconst [ok, val] = divSafe(20, 4);\nconsole.log(`${ok ? 1 : 0}:${val}`);\n",
        "go": "package main\nimport (\n\t\"errors\"\n\t\"fmt\"\n)\nfunc divSafe(a, b int) (int, error) {\n\tif b == 0 { return 0, errors.New(\"zero\") }\n\treturn a / b, nil\n}\nfunc main() {\n\tv, err := divSafe(20, 4)\n\tok := 0\n\tif err == nil { ok = 1 }\n\tfmt.Printf(\"%d:%d\\n\", ok, v)\n}\n",
        "c": "#include <stdio.h>\ntypedef struct { int ok; int val; const char *err; } Res;\nRes div_safe(int a, int b) {\n    if (b == 0) return (Res){0, 0, \"zero\"};\n    return (Res){1, a / b, NULL};\n}\nint main(void) { Res r = div_safe(20, 4); printf(\"%d:%d\\n\", r.ok, r.val); }\n",
        "rust": "fn div_safe(a: i64, b: i64) -> Result<i64, &'static str> {\n    if b == 0 { Err(\"zero\") } else { Ok(a / b) }\n}\nfn main() {\n    let r = div_safe(20, 4);\n    println!(\"{}:{}\", r.is_ok() as i32, r.unwrap());\n}\n",
    },
    "dbg_result_fail_msg": {
        "python": "def check_pos(n):\n    if n < 0:\n        return (False, \"neg\")\n    return (True, n)\nok, val = check_pos(-3)\nprint(f\"{int(ok)}:{val}\")\n",
        "js": "function checkPos(n) {\n  return n < 0 ? [false, \"neg\"] : [true, n];\n}\nconst [ok, val] = checkPos(-3);\nconsole.log(`${ok ? 1 : 0}:${val}`);\n",
        "go": "package main\nimport (\n\t\"errors\"\n\t\"fmt\"\n)\nfunc checkPos(n int) (int, error) {\n\tif n < 0 { return 0, errors.New(\"neg\") }\n\treturn n, nil\n}\nfunc main() {\n\t_, err := checkPos(-3)\n\tok := 0\n\tif err == nil { ok = 1 }\n\tfmt.Printf(\"%d:%s\\n\", ok, err.Error())\n}\n",
        "c": "#include <stdio.h>\ntypedef struct { int ok; int val; const char *err; } Res;\nRes check_pos(int n) {\n    if (n < 0) return (Res){0, 0, \"neg\"};\n    return (Res){1, n, NULL};\n}\nint main(void) { Res r = check_pos(-3); printf(\"%d:%s\\n\", r.ok, r.err); }\n",
        "rust": "fn check_pos(n: i64) -> Result<i64, &'static str> {\n    if n < 0 { Err(\"neg\") } else { Ok(n) }\n}\nfn main() {\n    let r = check_pos(-3);\n    println!(\"{}:{}\", r.is_ok() as i32, r.unwrap_err());\n}\n",
    },
    "dbg_byte_at_bounds": {
        "python": "s = b\"ABC\"\nprint(f\"{s[1] if 1 < len(s) else -1}:{s[99] if 99 < len(s) else -1}\")\n",
        "js": "const s = Buffer.from(\"ABC\");\nconst at = (i) => (i >= 0 && i < s.length ? s[i] : -1);\nconsole.log(`${at(1)}:${at(99)}`);\n",
        "go": "package main\nimport \"fmt\"\nfunc byteAt(s string, i int) int {\n\tif i < 0 || i >= len(s) { return -1 }\n\treturn int(s[i])\n}\nfunc main() { fmt.Printf(\"%d:%d\\n\", byteAt(\"ABC\", 1), byteAt(\"ABC\", 99)) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint byte_at(const char *s, size_t i) {\n    size_t n = strlen(s);\n    return i < n ? (unsigned char)s[i] : -1;\n}\nint main(void) { printf(\"%d:%d\\n\", byte_at(\"ABC\", 1), byte_at(\"ABC\", 99)); }\n",
        "rust": "fn byte_at(s: &str, i: usize) -> i32 {\n    s.as_bytes().get(i).map_or(-1, |b| *b as i32)\n}\nfn main() { println!(\"{}:{}\", byte_at(\"ABC\", 1), byte_at(\"ABC\", 99)); }\n",
    },
    "dbg_strbuf_stale_handle": {
        "python": "class SB:\n    def __init__(self): self.buf = []; self.freed = False\n    def push(self, s): self.buf.append(s)\n    def text(self): return \"\".join(self.buf)\n    def free(self): self.freed = True\n    def length(self): return -1 if self.freed else sum(len(x) for x in self.buf)\nsb = SB()\nsb.push(\"hi\")\nout = sb.text()\nsb.free()\nprint(f\"{out}:{sb.length()}\")\n",
        "js": "const sb = { buf: \"\", freed: false };\nsb.buf += \"hi\";\nconst out = sb.buf;\nsb.freed = true;\nconsole.log(`${out}:${sb.freed ? -1 : sb.buf.length}`);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\ntype SB struct { b strings.Builder; freed bool }\nfunc (s *SB) Len() int { if s.freed { return -1 }; return s.b.Len() }\nfunc main() {\n\tsb := &SB{}\n\tsb.b.WriteString(\"hi\")\n\tout := sb.b.String()\n\tsb.freed = true\n\tfmt.Printf(\"%s:%d\\n\", out, sb.Len())\n}\n",
        "c": "#include <stdio.h>\n#include <string.h>\ntypedef struct { char buf[64]; int freed; } SB;\nint sb_len(const SB *s) { return s->freed ? -1 : (int)strlen(s->buf); }\nint main(void) {\n    SB sb = {\"\", 0};\n    strcat(sb.buf, \"hi\");\n    char out[64]; strcpy(out, sb.buf);\n    sb.freed = 1;\n    printf(\"%s:%d\\n\", out, sb_len(&sb));\n}\n",
        "rust": "struct SB { buf: String, freed: bool }\nimpl SB { fn len(&self) -> isize { if self.freed { -1 } else { self.buf.len() as isize } } }\nfn main() {\n    let mut sb = SB { buf: String::new(), freed: false };\n    sb.buf.push_str(\"hi\");\n    let out = sb.buf.clone();\n    sb.freed = true;\n    println!(\"{}:{}\", out, sb.len());\n}\n",
    },
    "dbg_undef_guard": {
        "python": "a = 7\nb = 6\nprint(a * b)\n",
        "js": "const a = 7, b = 6;\nconsole.log(a * b);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { a, b := 7, 6; fmt.Println(a * b) }\n",
        "c": "#include <stdio.h>\nint main(void) { int a = 7, b = 6; printf(\"%d\\n\", a * b); }\n",
        "rust": "fn main() { let (a, b) = (7, 6); println!(\"{}\", a * b); }\n",
    },
    "data_strbuf_build": {
        "python": "buf = []\nfor i in range(5):\n    buf.append(chr(65 + i))\nprint(\"\".join(buf))\n",
        "js": "let s = \"\";\nfor (let i = 0; i < 5; i++) s += String.fromCharCode(65 + i);\nconsole.log(s);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\nfunc main() {\n\tvar b strings.Builder\n\tfor i := 0; i < 5; i++ { b.WriteByte(byte(65 + i)) }\n\tfmt.Println(b.String())\n}\n",
        "c": "#include <stdio.h>\nint main(void) {\n    char s[6];\n    for (int i = 0; i < 5; i++) s[i] = (char)(65 + i);\n    s[5] = '\\0';\n    puts(s);\n}\n",
        "rust": "fn main() {\n    let mut s = String::new();\n    for i in 0..5u8 { s.push((65 + i) as char); }\n    println!(\"{}\", s);\n}\n",
    },
    "data_vec_sum": {
        "python": "v = [10, 20, 12]\nprint(len(v))\n",
        "js": "const v = [10, 20, 12];\nconsole.log(v.length);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { v := []int{10, 20, 12}; fmt.Println(len(v)) }\n",
        "c": "#include <stdio.h>\nint main(void) { int v[] = {10, 20, 12}; printf(\"%zu\\n\", sizeof(v) / sizeof(v[0])); }\n",
        "rust": "fn main() { let v = vec![10, 20, 12]; println!(\"{}\", v.len()); }\n",
    },
    "data_map_lookup": {
        "python": "m = {\"k\": \"val\"}\nprint(m[\"k\"])\n",
        "js": "const m = { k: \"val\" };\nconsole.log(m.k);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { m := map[string]string{\"k\": \"val\"}; fmt.Println(m[\"k\"]) }\n",
        "c": ("UNSUPPORTED", "no stdlib hash map in C11"),
        "rust": "use std::collections::HashMap;\nfn main() {\n    let mut m = HashMap::new();\n    m.insert(\"k\", \"val\");\n    println!(\"{}\", m[\"k\"]);\n}\n",
    },
    "data_word_count_stream": {
        "python": "print(len(\"one two   three four\".split()))\n",
        "js": "console.log(\"one two   three four\".trim().split(/\\s+/).length);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\nfunc main() { fmt.Println(len(strings.Fields(\"one two   three four\"))) }\n",
        "c": "#include <ctype.h>\n#include <stdio.h>\nint main(void) {\n    const char *s = \"one two   three four\";\n    int words = 0, in_w = 0;\n    for (; *s; s++) {\n        if (isspace((unsigned char)*s)) in_w = 0;\n        else if (!in_w) { in_w = 1; words++; }\n    }\n    printf(\"%d\\n\", words);\n}\n",
        "rust": "fn main() { println!(\"{}\", \"one two   three four\".split_whitespace().count()); }\n",
    },
    "data_str_replace_len": {
        "python": "s = \"a-b-c\".replace(\"-\", \"_\")\nprint(f\"{s}:{len(s)}\")\n",
        "js": "const s = \"a-b-c\".replaceAll(\"-\", \"_\");\nconsole.log(`${s}:${s.length}`);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\nfunc main() {\n\ts := strings.ReplaceAll(\"a-b-c\", \"-\", \"_\")\n\tfmt.Printf(\"%s:%d\\n\", s, len(s))\n}\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) {\n    char s[] = \"a-b-c\";\n    for (char *p = s; *p; p++) if (*p == '-') *p = '_';\n    printf(\"%s:%zu\\n\", s, strlen(s));\n}\n",
        "rust": "fn main() {\n    let s = \"a-b-c\".replace('-', \"_\");\n    println!(\"{}:{}\", s, s.len());\n}\n",
    },
    "conc_loop_hash": {
        "python": "def step(h, i): return (h * 31 + i) % 1000\nh = 7\nfor i in range(5): h = step(h, i)\nprint(h)\n",
        "js": "const step = (h, i) => (h * 31 + i) % 1000;\nlet h = 7;\nfor (let i = 0; i < 5; i++) h = step(h, i);\nconsole.log(h);\n",
        "go": "package main\nimport \"fmt\"\nfunc step(h, i int) int { return (h*31 + i) % 1000 }\nfunc main() {\n\th := 7\n\tfor i := 0; i < 5; i++ { h = step(h, i) }\n\tfmt.Println(h)\n}\n",
        "c": "#include <stdio.h>\nint step(int h, int i) { return (h * 31 + i) % 1000; }\nint main(void) {\n    int h = 7;\n    for (int i = 0; i < 5; i++) h = step(h, i);\n    printf(\"%d\\n\", h);\n}\n",
        "rust": "fn step(h: i64, i: i64) -> i64 { (h * 31 + i) % 1000 }\nfn main() {\n    let mut h = 7;\n    for i in 0..5 { h = step(h, i); }\n    println!(\"{}\", h);\n}\n",
    },
    "conc_sha256_len": {
        "python": "import hashlib\nprint(len(hashlib.sha256(b\"llir\").hexdigest()))\n",
        "js": "const crypto = require(\"crypto\");\nconsole.log(crypto.createHash(\"sha256\").update(\"llir\").digest(\"hex\").length);\n",
        "go": "package main\nimport (\n\t\"crypto/sha256\"\n\t\"fmt\"\n)\nfunc main() { fmt.Println(len(fmt.Sprintf(\"%x\", sha256.Sum256([]byte(\"llir\"))))) }\n",
        "c": ("UNSUPPORTED", "no stdlib SHA-256 in C11 (requires OpenSSL/libcrypto)"),
        "rust": ("UNSUPPORTED", "no stdlib SHA-256 in Rust std (requires external crate)"),
    },
    "conc_channel_send_recv": {
        "python": "import queue\nch = queue.Queue(maxsize=4)\nch.put(\"ping\")\nout = ch.get()\nprint(f\"1:{1 if out == 'ping' else 0}\")\n",
        "js": ("UNSUPPORTED", "no stdlib bounded thread-safe channel in Node.js"),
        "go": "package main\nimport \"fmt\"\nfunc main() {\n\tch := make(chan string, 4)\n\tch <- \"ping\"\n\tout := <-ch\n\tclose(ch)\n\tok := 0\n\tif out == \"ping\" { ok = 1 }\n\tfmt.Printf(\"1:%d\\n\", ok)\n}\n",
        "c": ("UNSUPPORTED", "no stdlib bounded channel in C11"),
        "rust": "use std::sync::mpsc::sync_channel;\nfn main() {\n    let (tx, rx) = sync_channel(4);\n    let s = tx.send(\"ping\").is_ok() as i32;\n    let r = rx.recv().is_ok() as i32;\n    println!(\"{}:{}\", s, r);\n}\n",
    },
    "conc_mutex_critical": {
        "python": "import threading\nmu = threading.Lock()\nwith mu:\n    x = 99\nprint(x)\n",
        "js": ("UNSUPPORTED", "single-threaded event loop; no stdlib OS mutex"),
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"sync\"\n)\nfunc main() {\n\tvar mu sync.Mutex\n\tmu.Lock()\n\tx := 99\n\tmu.Unlock()\n\tfmt.Println(x)\n}\n",
        "c": "#include <stdio.h>\n#include <threads.h>\nint main(void) {\n    mtx_t mu; mtx_init(&mu, mtx_plain);\n    mtx_lock(&mu); int x = 99; mtx_unlock(&mu);\n    mtx_destroy(&mu);\n    printf(\"%d\\n\", x);\n}\n",
        "rust": "use std::sync::Mutex;\nfn main() {\n    let mu = Mutex::new(0);\n    *mu.lock().unwrap() = 99;\n    println!(\"{}\", *mu.lock().unwrap());\n}\n",
    },
    "conc_sleep_zero": {
        "python": "import time\ntime.sleep(0)\nprint(\"done\")\n",
        "js": "setTimeout(() => console.log(\"done\"), 0);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"time\"\n)\nfunc main() { time.Sleep(0); fmt.Println(\"done\") }\n",
        "c": "#include <stdio.h>\n#include <time.h>\nint main(void) { struct timespec ts = {0, 0}; thrd_sleep(&ts, NULL); puts(\"done\"); }\n",
        "rust": "use std::{thread, time::Duration};\nfn main() { thread::sleep(Duration::ZERO); println!(\"done\"); }\n",
    },
    "web_html_escape": {
        "python": "print(\"route.html\".removesuffix(\".html\"))\n",
        "js": "const s = \"route.html\", p = \".html\";\nconsole.log(s.endsWith(p) ? s.slice(0, -p.length) : s);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\nfunc main() { fmt.Println(strings.TrimSuffix(\"route.html\", \".html\")) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) {\n    char s[] = \"route.html\";\n    const char *suf = \".html\";\n    size_t sl = strlen(s), ul = strlen(suf);\n    if (sl >= ul && strcmp(s + sl - ul, suf) == 0) s[sl - ul] = '\\0';\n    puts(s);\n}\n",
        "rust": "fn main() {\n    let s = \"route.html\";\n    println!(\"{}\", s.strip_suffix(\".html\").unwrap_or(s));\n}\n",
    },
    "web_sse_format": {
        "python": "print(len(\"event: msg\\ndata: hello\\n\\n\"))\n",
        "js": "console.log(\"event: msg\\ndata: hello\\n\\n\".length);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { fmt.Println(len(\"event: msg\\ndata: hello\\n\\n\")) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) { printf(\"%zu\\n\", strlen(\"event: msg\\ndata: hello\\n\\n\")); }\n",
        "rust": "fn main() { println!(\"{}\", \"event: msg\\ndata: hello\\n\\n\".len()); }\n",
    },
    "web_metrics_counter": {
        "python": "print(len(\"req_total 7\\n\"))\n",
        "js": "console.log(\"req_total 7\\n\".length);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { fmt.Println(len(\"req_total 7\\n\")) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) { printf(\"%zu\\n\", strlen(\"req_total 7\\n\")); }\n",
        "rust": "fn main() { println!(\"{}\", \"req_total 7\\n\".len()); }\n",
    },
    "web_fs_cap_gate": {
        "python": "import os\nprint(1 if os.path.exists(\"__d1_missing_file__.txt\") else 0)\n",
        "js": "const fs = require(\"fs\");\nconsole.log(fs.existsSync(\"__d1_missing_file__.txt\") ? 1 : 0);\n",
        "go": "package main\nimport (\n\t\"fmt\"\n\t\"os\"\n)\nfunc main() {\n\t_, err := os.Stat(\"__d1_missing_file__.txt\")\n\tif err == nil { fmt.Println(1) } else { fmt.Println(0) }\n}\n",
        "c": "#include <stdio.h>\nint main(void) { FILE *f = fopen(\"__d1_missing_file__.txt\", \"r\"); if (f) fclose(f); printf(\"%d\\n\", f != NULL); }\n",
        "rust": "fn main() { println!(\"{}\", std::path::Path::new(\"__d1_missing_file__.txt\").exists() as i32); }\n",
    },
    "web_net_cap_gate": {
        "python": "print(len(\"http_ok\"))\n",
        "js": "console.log(\"http_ok\".length);\n",
        "go": "package main\nimport \"fmt\"\nfunc main() { fmt.Println(len(\"http_ok\")) }\n",
        "c": "#include <stdio.h>\n#include <string.h>\nint main(void) { printf(\"%zu\\n\", strlen(\"http_ok\")); }\n",
        "rust": "fn main() { println!(\"{}\", \"http_ok\".len()); }\n",
    },
}

# Realistic bonus snippet (not part of the 30-task corpus totals) matching scripts/benchmark_tokens.py
EXTRA_SNIPPETS = {
    "tcp_echo_server": {
        "llir": '(S)(B last "0.0.0.0" 8888)(L last)(Loop(A last c)(T(E c)))\n',
        "llh": '@S(); @B(last, "0.0.0.0", 8888); @L(last); loop { @A(last, c); @T(@E(c)); }\n',
        "python": "import socket, threading\ndef handle(c):\n    while True:\n        data = c.recv(1024)\n        if not data: break\n        c.sendall(data)\n    c.close()\nsrv = socket.socket()\nsrv.bind((\"0.0.0.0\", 8888))\nsrv.listen(1)\nwhile True:\n    c, _ = srv.accept()\n    threading.Thread(target=handle, args=(c,)).start()\n",
        "js": "const net = require(\"net\");\nnet.createServer((s) => s.pipe(s)).listen(8888, \"0.0.0.0\");\n",
        "go": "package main\nimport (\n\t\"io\"\n\t\"net\"\n)\nfunc main() {\n\tln, _ := net.Listen(\"tcp\", \"0.0.0.0:8888\")\n\tfor {\n\t\tc, _ := ln.Accept()\n\t\tgo func(conn net.Conn) { defer conn.Close(); _, _ = io.Copy(conn, conn) }(c)\n\t}\n}\n",
        "c": "#include <arpa/inet.h>\n#include <sys/socket.h>\n#include <unistd.h>\nint main(void) {\n    int s = socket(AF_INET, SOCK_STREAM, 0);\n    struct sockaddr_in a = {0};\n    a.sin_family = AF_INET; a.sin_port = htons(8888); a.sin_addr.s_addr = INADDR_ANY;\n    bind(s, (struct sockaddr*)&a, sizeof(a)); listen(s, 1);\n    for (;;) {\n        int c = accept(s, NULL, NULL); char buf[1024]; ssize_t n;\n        while ((n = recv(c, buf, sizeof(buf), 0)) > 0) send(c, buf, n, 0);\n        close(c);\n    }\n}\n",
        "rust": "use std::net::{TcpListener, TcpStream};\nuse std::thread;\nuse std::io::{Read, Write};\nfn handle(mut s: TcpStream) {\n    let mut buf = [0; 1024];\n    while let Ok(n) = s.read(&mut buf) {\n        if n == 0 { break; }\n        let _ = s.write_all(&buf[..n]);\n    }\n}\nfn main() {\n    let ln = TcpListener::bind(\"0.0.0.0:8888\").unwrap();\n    for s in ln.incoming().flatten() {\n        thread::spawn(move || handle(s));\n    }\n}\n",
    }
}


def tok_metrics(src: str) -> dict[str, int]:
    return {
        "o200k": len(ENC_O200K.encode(src)),
        "cl100k": len(ENC_CL100K.encode(src)),
        "bytes": len(src.encode("utf-8")),
    }


def wsl_run_script(script: str, timeout: int = 120) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["wsl", "-d", "Ubuntu-24.04", "-e", "bash", "-lc", script],
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )


def main() -> int:
    # 1. Verify LLIR & convert to LLH on Windows host
    llir_sources: dict[str, str] = {}
    llh_sources: dict[str, str] = {}
    with tempfile.TemporaryDirectory(prefix="llir_xl_") as tmp:
        td = Path(tmp)
        for task in TASKS:
            name = task["name"]
            llir_src = task["llir"]
            src_p = td / f"{name}.llir"
            llh_p = td / f"{name}.llh"
            exe_p = td / f"{name}.exe"
            src_p.write_text(llir_src, encoding="utf-8")
            rc = subprocess.run([str(LLIRC), "convert", str(src_p), "--to", "human", "-o", str(llh_p)], capture_output=True, text=True)
            if rc.returncode != 0:
                raise RuntimeError(f"LLH convert failed for {name}: {rc.stderr}")
            c_rc = subprocess.run([str(LLIRC), str(src_p), f"--cap={task['cap']}", "-o", str(exe_p)], capture_output=True, text=True)
            if c_rc.returncode != 0:
                raise RuntimeError(f"LLIR compile failed for {name}: {c_rc.stderr}")
            r = subprocess.run([str(exe_p)], capture_output=True, text=True, timeout=10)
            if r.returncode != 0 or r.stdout.strip() != task["expected_stdout"]:
                raise RuntimeError(f"LLIR output mismatch for {name}: {r.stdout!r} vs {task['expected_stdout']!r}")
            llir_sources[name] = llir_src
            llh_sources[name] = llh_p.read_text(encoding="utf-8")

    # 2. Verify Python, JS, Go, C, Rust in a single WSL batch directory
    payload = {}
    for task in TASKS:
        name = task["name"]
        payload[name] = {
            "expected": task["expected_stdout"],
            "sources": {
                lang: IMPL[name][lang]
                for lang in ("python", "js", "go", "c", "rust")
                if isinstance(IMPL[name][lang], str)
            },
        }
    wsl_checker = r'''
import json, pathlib, subprocess, sys, tempfile
data = json.loads(sys.stdin.read())
ok = {}
with tempfile.TemporaryDirectory(prefix="xl_wsl_") as tmp:
    td = pathlib.Path(tmp)
    for name, info in data.items():
        exp = info["expected"]
        for lang, code in info["sources"].items():
            ext = {"python": ".py", "js": ".js", "go": ".go", "c": ".c", "rust": ".rs"}[lang]
            fp = td / f"{name}{ext}"
            fp.write_text(code, encoding="utf-8")
            if lang == "python":
                cmd = ["python3", str(fp)]
            elif lang == "js":
                cmd = ["node", str(fp)]
            elif lang == "go":
                out = td / f"{name}_go"
                c = subprocess.run(["go", "build", "-o", str(out), str(fp)], capture_output=True, text=True, timeout=45)
                if c.returncode != 0:
                    raise SystemExit(f"GO BUILD FAIL {name}: {c.stderr}")
                cmd = [str(out)]
            elif lang == "c":
                out = td / f"{name}_c"
                c = subprocess.run(["gcc", "-O2", "-std=c11", "-pthread", str(fp), "-o", str(out)], capture_output=True, text=True, timeout=30)
                if c.returncode != 0:
                    raise SystemExit(f"C BUILD FAIL {name}: {c.stderr}")
                cmd = [str(out)]
            elif lang == "rust":
                out = td / f"{name}_rs"
                c = subprocess.run(["/home/drpat/.cargo/bin/rustc", "-O", str(fp), "-o", str(out)], capture_output=True, text=True, timeout=45)
                if c.returncode != 0:
                    raise SystemExit(f"RUST BUILD FAIL {name}: {c.stderr}")
                cmd = [str(out)]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
            got = r.stdout.strip()
            if r.returncode != 0 or got != exp:
                raise SystemExit(f"RUN FAIL {lang}/{name}: rc={r.returncode} got={got!r} exp={exp!r} err={r.stderr!r}")
            ok[f"{lang}:{name}"] = True
print(json.dumps({"verified_runs": len(ok)}))
'''
    t0 = time.perf_counter()
    res = subprocess.run(
        ["wsl", "-d", "Ubuntu-24.04", "-e", "python3", "-c", wsl_checker],
        input=json.dumps(payload),
        capture_output=True,
        text=True,
        timeout=300,
    )
    if res.returncode != 0:
        print(res.stdout, file=sys.stderr)
        print(res.stderr, file=sys.stderr)
        return 1
    wsl_runs = json.loads(res.stdout)["verified_runs"]
    elapsed = round(time.perf_counter() - t0, 2)

    # 3. Compute exact token metrics
    rows = []
    matched_names = []
    for task in TASKS:
        name = task["name"]
        row: dict = {"task": name, "category": task["category"], "expected": task["expected_stdout"], "langs": {}}
        row["langs"]["llir"] = {"supported": True, **tok_metrics(llir_sources[name])}
        row["langs"]["llh"] = {"supported": True, **tok_metrics(llh_sources[name])}
        for lang in ("python", "js", "go", "c", "rust"):
            item = IMPL[name][lang]
            if isinstance(item, tuple):
                row["langs"][lang] = {"supported": False, "reason": item[1]}
            else:
                row["langs"][lang] = {"supported": True, **tok_metrics(item)}
        if all(row["langs"][l]["supported"] for l in LANGS):
            matched_names.append(name)
        rows.append(row)

    summary = {}
    for lang in LANGS:
        sup = [r for r in rows if r["langs"][lang]["supported"]]
        unsup = [r for r in rows if not r["langs"][lang]["supported"]]
        mat = [r for r in rows if r["task"] in matched_names]
        summary[lang] = {
            "supported_count": len(sup),
            "unsupported_count": len(unsup),
            "unsupported_tasks": {r["task"]: r["langs"][lang]["reason"] for r in unsup},
            "all_supported_o200k": sum(r["langs"][lang]["o200k"] for r in sup),
            "all_supported_cl100k": sum(r["langs"][lang]["cl100k"] for r in sup),
            "all_supported_bytes": sum(r["langs"][lang]["bytes"] for r in sup),
            "matched_o200k": sum(r["langs"][lang]["o200k"] for r in mat),
            "matched_cl100k": sum(r["langs"][lang]["cl100k"] for r in mat),
            "matched_bytes": sum(r["langs"][lang]["bytes"] for r in mat),
        }

    # Verify ratios vs LLIR on matched subset
    llir_m_o200k = summary["llir"]["matched_o200k"]
    llir_m_cl100k = summary["llir"]["matched_cl100k"]
    for lang in LANGS:
        summary[lang]["ratio_vs_llir_o200k"] = round(summary[lang]["matched_o200k"] / llir_m_o200k, 3)
        summary[lang]["ratio_vs_llir_cl100k"] = round(summary[lang]["matched_cl100k"] / llir_m_cl100k, 3)

    extra_metrics = {
        name: {lang: tok_metrics(src) for lang, src in langs.items()}
        for name, langs in EXTRA_SNIPPETS.items()
    }

    report = {
        "schema_version": 1,
        "date": "2026-12-24",
        "corpus": "f9_task_corpus (30 tasks)",
        "matched_task_count": len(matched_names),
        "matched_tasks": matched_names,
        "wsl_verified_runs": wsl_runs,
        "llir_verified_runs": len(TASKS),
        "wsl_verify_seconds": elapsed,
        "tokenizers": ["o200k_base", "cl100k_base"],
        "summary": summary,
        "tasks": rows,
        "extra_unexecuted_reference": extra_metrics,
    }

    out_json = ROOT / "docs/performance/cross-language-tokens-2026-12-24.json"
    out_json.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    # Render Markdown summary
    md = [
        "# Cross-Language Token Comparison — 30-Task Corpus (2026-12-24)",
        "",
        f"Measured with `tiktoken` (`o200k_base` and `cl100k_base`) plus UTF-8 bytes on the exact 30 tasks from `scripts/f9_task_corpus.py`. All `{len(TASKS)}` LLIR programs compiled and passed on Windows, and all `{wsl_runs}` Python/JS/Go/C/Rust implementations compiled/executed and matched `expected_stdout` on WSL Ubuntu 24.04 (`gcc 13.3.0`, `go 1.22.2`, `rustc 1.100.1`, `node 18.19.1`, `python 3.12.3`).",
        "",
        "> **Scope note:** Token counts measure source text length only — not task accuracy, repair turns, prompt skill overhead, compile time, or runtime speed. Tasks requiring third-party libraries or lacking a stdlib primitive are marked unsupported instead of fabricated.",
        "",
        f"## Matched Zero-Dependency Subset ({len(matched_names)}/30 tasks supported in ALL 7 languages)",
        "",
        "| Language | `o200k_base` tokens | vs LLIR | `cl100k_base` tokens | vs LLIR | UTF-8 bytes |",
        "| :--- | ---: | ---: | ---: | ---: | ---: |",
    ]
    labels = {"llir": "LLIR (`.llir`)", "llh": "LLH (`.llh`)", "python": "Python 3", "js": "JavaScript (Node)", "go": "Go", "c": "C11 (`gcc`)", "rust": "Rust (`rustc`)"}
    for lang in sorted(LANGS, key=lambda l: summary[l]["matched_o200k"]):
        s = summary[lang]
        md.append(f"| {labels[lang]} | `{s['matched_o200k']}` | `{s['ratio_vs_llir_o200k']:.2f}×` | `{s['matched_cl100k']}` | `{s['ratio_vs_llir_cl100k']:.2f}×` | `{s['matched_bytes']}` |")

    md.extend([
        "",
        "## Full 30-Task Stdlib Coverage & Totals",
        "",
        "| Language | Supported | Unsupported | `o200k_base` (supported only) | `cl100k_base` | Bytes |",
        "| :--- | ---: | :--- | ---: | ---: | ---: |",
    ])
    for lang in LANGS:
        s = summary[lang]
        unsup_txt = ", ".join(f"`{k}` ({v})" for k, v in s["unsupported_tasks"].items()) or "None"
        md.append(f"| {labels[lang]} | `{s['supported_count']}/30` | {unsup_txt} | `{s['all_supported_o200k']}` | `{s['all_supported_cl100k']}` | `{s['all_supported_bytes']}` |")

    md.extend([
        "",
        "## Reference Snippet Only (Not Executed): TCP Echo Server (`scripts/benchmark_tokens.py`)",
        "",
        "| Language | `o200k_base` | `cl100k_base` | Bytes |",
        "| :--- | ---: | ---: | ---: |",
    ])
    for lang in LANGS:
        m = extra_metrics["tcp_echo_server"][lang]
        md.append(f"| {labels[lang]} | `{m['o200k']}` | `{m['cl100k']}` | `{m['bytes']}` |")

    md.extend([
        "",
        f"Data: [`cross-language-tokens-2026-12-24.json`](cross-language-tokens-2026-12-24.json) · Script: [`scripts/benchmark_cross_lang_tokens.py`](../../scripts/benchmark_cross_lang_tokens.py).",
        "",
    ])
    out_md = ROOT / "docs/performance/cross-language-tokens-2026-12-24.md"
    out_md.write_text("\n".join(md), encoding="utf-8")

    print(f"VERIFIED: {len(TASKS)} LLIR + {wsl_runs} WSL runs ({elapsed}s)")
    print(f"MATCHED SUBSET: {len(matched_names)}/30 tasks")
    for lang in sorted(LANGS, key=lambda l: summary[l]["matched_o200k"]):
        s = summary[lang]
        print(f"  {lang:6s}: o200k={s['matched_o200k']:4d} ({s['ratio_vs_llir_o200k']:.2f}x)  cl100k={s['matched_cl100k']:4d} ({s['ratio_vs_llir_cl100k']:.2f}x)  bytes={s['matched_bytes']:5d}  sup={s['supported_count']}/30")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
