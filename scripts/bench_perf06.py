#!/usr/bin/env python3
"""PERF06: Benchmark Split / Words / Join / JSON decode allocations & wall time."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent

LLIR_SRC = r"""
(Set csv "a,b,c,d,e,f,g,h,i,j,k,l,m,n,o,p,q,r,s,t,u,v,w,x,y,z,0,1,2,3,4,5,6,7,8,9,aa,bb,cc,dd,ee,ff,gg,hh,ii,jj,kk,ll,mm,nn")
(Set total_parts 0)
(Set total_words 0)
(Set total_len 0)
(Set i 0)
(While (< i 5000)
    (Set parts (Split csv ","))
    (Set total_parts (+ total_parts (VLen parts)))
    (Set joined (Join parts "|"))
    (Set total_len (+ total_len (Len joined)))
    (Set ws (Words "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu"))
    (Set total_words (+ total_words (VLen ws)))
    (Set i (+ i 1)))
(Set bad_j (JDec "{bad json"))
(Set ok_j (JDec "{\"k\":\"v\",\"n\":42}"))
(P (Cat (Str total_parts) ":" (Str total_words) ":" (Str total_len) ":" (Str (MGet ok_j "n")) ":" (Str (MHas bad_j "k"))))
"""


def find_llirc() -> pathlib.Path:
    for p in (
        ROOT / "target" / "release" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
        ROOT / "target" / "debug" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
    ):
        if p.exists():
            return p
    raise SystemExit("llirc binary not found")


def main() -> int:
    llirc = find_llirc()
    cc = "clang" if sys.platform == "win32" else "cc"
    link_flags = ["-lws2_32", "-lgdi32", "-luser32"] if sys.platform == "win32" else ["-pthread", "-ldl", "-lm"]

    with tempfile.TemporaryDirectory(prefix="llir_perf06_") as tmp:
        td = pathlib.Path(tmp)
        src = td / "perf06.llir"
        c_file = td / "perf06.c"
        exe = td / ("perf06.exe" if sys.platform == "win32" else "perf06")
        src.write_text(LLIR_SRC, encoding="utf-8")

        r1 = subprocess.run([str(llirc), "-c", "--cap=none", str(src), "-o", str(c_file)], capture_output=True, text=True)
        if r1.returncode != 0:
            raise SystemExit(f"emit failed: {r1.stderr}")

        # Wrap scratch_alloc to count exact scratch allocations & bytes.
        c_text = c_file.read_text(encoding="utf-8")
        hook = (
            "static unsigned long long g_p06_cnt = 0, g_p06_bytes = 0;\n"
            "static void* p06_scratch_alloc(size_t n);\n"
        )
        # Count llir_scratch_alloc calls inside rt_json.c region using macro injection on the benchmark copy only.
        marker = "/* __P06__ */"
        c_text = c_text.replace(
            "LLIR_FN LlirDynVec* llir_str_split(",
            "static void p06_report(void){ fprintf(stderr, \"SCRATCH_CALLS=%llu SCRATCH_BYTES=%llu\\n\", g_p06_calls, g_p06_bytes); }\n"
            "static inline void* p06_wrap(void* p, size_t n){ if(!g_p06_calls) atexit(p06_report); g_p06_calls++; g_p06_bytes += n; return p; }\n"
            "#define llir_scratch_alloc(n) p06_wrap(llir_scratch_alloc(n), (n))\n"
            "#define llir_scratch_strndup(s,n) ((char*)p06_wrap(llir_scratch_strndup((s),(n)), (n)+1))\n"
            "#define llir_scratch_strdup(s) ((char*)p06_wrap(llir_scratch_strdup(s), strlen(s)+1))\n"
            "LLIR_FN LlirDynVec* llir_str_split(",
            1,
        )
        c_text = (
            "static unsigned long long g_p06_calls = 0, g_p06_bytes = 0;\n" + c_text
        )
        c_text = c_text.replace(
            "LLIR_FN LlirDynVec* llir_dynvec_of(",
            "#undef llir_scratch_alloc\n#undef llir_scratch_strndup\n#undef llir_scratch_strdup\n"
            "LLIR_FN LlirDynVec* llir_dynvec_of(",
            1,
        )
        c_file.write_text(c_text, encoding="utf-8")

        r2 = subprocess.run([cc, "-O2", "-std=c11", str(c_file), "-o", str(exe), *link_flags], capture_output=True, text=True)
        if r2.returncode != 0:
            raise SystemExit(f"compile failed: {r2.stderr[:1200]}")

        t0 = time.perf_counter()
        r3 = subprocess.run([str(exe)], capture_output=True, text=True)
        ms = (time.perf_counter() - t0) * 1000.0
        if r3.returncode != 0:
            raise SystemExit(f"run failed: {r3.stderr}")
        print(f"OUT={r3.stdout.strip()} MS={ms:.2f} {r3.stderr.strip()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
