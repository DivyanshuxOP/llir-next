#!/usr/bin/env python3
"""FFI06: Validate a constrained C header subset against handwritten LLIR FFI metadata."""

from __future__ import annotations

import re
import sys

SUPPORTED_TYPES = {"int", "int32_t", "int64_t", "double", "void", "const char*", "char*"}
FN_RE = re.compile(r"^\s*([A-Za-z0-9_ *]+?)\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(([^)]*)\)\s*;\s*$")


def norm_type(t: str) -> str:
    return " ".join(t.replace(" *", "* ").split()).replace("* ", "*")


def parse_header_subset(text: str) -> tuple[list[dict], list[str]]:
    fns: list[dict] = []
    unsupported: list[str] = []
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("//") or line.startswith("/*") or line.startswith("*"):
            continue
        if "struct " in line or "union " in line or "(*" in line or "..." in line:
            unsupported.append(f"unsupported layout/varargs (requires explicit adapter): {line}")
            continue
        m = FN_RE.match(line)
        if not m:
            unsupported.append(f"unrecognized declaration: {line}")
            continue
        ret_t = norm_type(m.group(1))
        name = m.group(2)
        raw_params = m.group(3).strip()
        if ret_t not in SUPPORTED_TYPES:
            unsupported.append(f"unsupported return type '{ret_t}' in {name}")
            continue
        params: list[str] = []
        if raw_params and raw_params != "void":
            bad = False
            for p in raw_params.split(","):
                toks = p.strip().split()
                if not toks:
                    continue
                pt = norm_type(" ".join(toks[:-1]) if len(toks) >= 2 else toks[0])
                if pt not in SUPPORTED_TYPES:
                    unsupported.append(f"unsupported param type '{pt}' in {name}")
                    bad = True
                    break
                params.append(pt)
            if bad:
                continue
        fns.append({"name": name, "ret": ret_t, "params": params})
    return fns, unsupported


def main() -> int:
    sample_header = """
    // Supported subset
    int64_t adapter_add(int64_t a, int64_t b);
    double adapter_scale(double x, double factor);
    const char* adapter_version(void);
    // Unsupported layout -> must require explicit adapter
    struct opaque_ctx { int fd; };
    int adapter_cb(void (*cb)(int));
    """
    fns, unsupported = parse_header_subset(sample_header)
    expected = [
        {"name": "adapter_add", "ret": "int64_t", "params": ["int64_t", "int64_t"]},
        {"name": "adapter_scale", "ret": "double", "params": ["double", "double"]},
        {"name": "adapter_version", "ret": "const char*", "params": []},
    ]
    if fns != expected:
        print(f"FAIL: parsed mismatch: {fns}", file=sys.stderr)
        return 1
    if len(unsupported) != 2:
        print(f"FAIL: expected 2 unsupported diagnostics, got {unsupported}", file=sys.stderr)
        return 1
    print(f"FFI06 PASSED: validated {len(fns)} bindings, flagged {len(unsupported)} unsupported layouts:")
    for u in unsupported:
        print(f"  - {u}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
