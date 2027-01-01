#!/usr/bin/env python3
"""Generate a deterministic SBOM (schema v1) and verify RC archive SHA-256 digests."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

OPTIONAL_NATIVE_DEPS = [
    {
        "component": "SQLite",
        "license": "Public Domain (system library)",
        "windows": ["winsqlite3.dll", "sqlite3.dll"],
        "linux": ["libsqlite3.so.0", "libsqlite3.so"],
        "required_for": "Programs using --cap=sqlite",
        "bundled": False,
    },
    {
        "component": "OpenSSL / WinHTTP / BCrypt / libcurl",
        "license": "Apache-2.0 / OS System / curl License",
        "windows": ["winhttp.dll", "bcrypt.dll"],
        "linux": ["libssl.so.3", "libssl.so.1.1", "libssl.so", "libcurl.so.4", "libcurl-gnutls.so.4", "libcurl.so"],
        "required_for": "Programs using HTTPS/TLS/WSS/CSPRNG (--cap=net)",
        "bundled": False,
    },
    {
        "component": "SDL3",
        "license": "zlib (user-supplied runtime)",
        "windows": ["SDL3.dll"],
        "linux": ["libSDL3.so.0", "libSDL3.so"],
        "required_for": "Desktop UI programs using std/ui_sdl3.llir",
        "bundled": False,
    },
    {
        "component": "OpenCL / Vulkan",
        "license": "OS GPU Driver ICD",
        "windows": ["OpenCL.dll", "vulkan-1.dll"],
        "linux": ["libOpenCL.so.1", "libOpenCL.so", "libvulkan.so.1"],
        "required_for": "Optional GPU compute (--cap=gpu); CPU fallback built in",
        "bundled": False,
    },
    {
        "component": "ncurses",
        "license": "MIT/X11 (system library)",
        "windows": [],
        "linux": ["libncursesw.so.6", "libncurses.so.6", "libncurses.so.5"],
        "required_for": "Optional Linux terminal UI helpers",
        "bundled": False,
    },
    {
        "component": "C11 Toolchain (clang / gcc / cc)",
        "license": "Apache-2.0-WITH-LLVM-exception / GPL-3.0-with-GCC-exception",
        "windows": ["clang.exe / gcc.exe"],
        "linux": ["cc / clang / gcc"],
        "required_for": "Compiling generated C11 into native executables",
        "bundled": False,
    },
    {
        "component": "Android NDK (optional)",
        "license": "Apache-2.0 / NDK Terms",
        "windows": ["Android NDK clang (arm64-v8a / x86_64)"],
        "linux": ["Android NDK clang (arm64-v8a / x86_64)"],
        "required_for": "Experimental Android native builds only",
        "bundled": False,
    },
]


def parse_cargo_lock(path: Path) -> list[dict]:
    text = path.read_text(encoding="utf-8")
    packages = []
    cur: dict[str, str] | None = None
    for line in text.splitlines():
        s = line.strip()
        if s == "[[package]]":
            if cur is not None:
                packages.append(cur)
            cur = {}
        elif cur is None:
            continue
        elif s.startswith("name = "):
            cur["name"] = s.split("=", 1)[1].strip().strip('"')
        elif s.startswith("version = "):
            cur["version"] = s.split("=", 1)[1].strip().strip('"')
        elif s.startswith("source = "):
            cur["source"] = s.split("=", 1)[1].strip().strip('"')
    if cur is not None:
        packages.append(cur)
    return sorted(packages, key=lambda p: (p.get("name", ""), p.get("version", "")))


def scan_dynamic_loads(rt_dir: Path) -> list[str]:
    pat = re.compile(r'(?:LoadLibraryExA|dlopen)\(\s*"([^"]+)"')
    found = set()
    for cfile in sorted(rt_dir.glob("*.c")):
        for m in pat.finditer(cfile.read_text(encoding="utf-8", errors="replace")):
            found.add(m.group(1))
    return sorted(found)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def verify_sha256_sidecar(archive: Path) -> dict:
    sidecar = archive.with_name(archive.name + ".sha256")
    actual = sha256_file(archive)
    if not sidecar.is_file():
        return {"file": archive.name, "sha256": actual, "sidecar_ok": False, "error": "missing sidecar"}
    expected = sidecar.read_text(encoding="utf-8").strip().split()[0].lower()
    ok = actual == expected
    return {"file": archive.name, "sha256": actual, "expected_sha256": expected, "sidecar_ok": ok}


def build_sbom(root: Path, rc_dir: Path | None) -> dict:
    lock_pkgs = parse_cargo_lock(root / "Cargo.lock")
    external_crates = [p for p in lock_pkgs if "source" in p]
    dyn_libs = scan_dynamic_loads(root / "crates" / "llirc" / "src" / "rt")
    artifacts = []
    if rc_dir and rc_dir.is_dir():
        pair = rc_dir / "pair" if (rc_dir / "pair").is_dir() else rc_dir
        for rel in ("llirc-windows-x86_64.zip", "llirc-linux-x86_64.tar.gz"):
            p = pair / rel
            if p.is_file():
                artifacts.append(verify_sha256_sidecar(p))
        src_zip = rc_dir / "llir-source.zip"
        if src_zip.is_file():
            artifacts.append({
                "file": src_zip.name,
                "sha256": sha256_file(src_zip),
                "size_bytes": src_zip.stat().st_size,
            })
    return {
        "schema_version": 1,
        "format": "LLIR-SBOM",
        "project": "LLIR",
        "version": next(p["version"] for p in lock_pkgs if p["name"] == "llirc"),
        "license": "MIT",
        "signing_status": "unsigned",
        "cargo_lock_sha256": sha256_file(root / "Cargo.lock"),
        "license_sha256": sha256_file(root / "LICENSE"),
        "rust_packages": lock_pkgs,
        "external_rust_crate_count": len(external_crates),
        "runtime_dynamic_load_targets": dyn_libs,
        "optional_native_dependencies": OPTIONAL_NATIVE_DEPS,
        "embedded_runtime_note": "Compiled LLIR programs embed only the minimal C11 runtime helpers selected by --cap; unused optional runtimes are not required for minimal CLI binaries.",
        "release_artifacts": artifacts,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--rc-dir", type=Path, default=ROOT / "dist" / "rc-local")
    ap.add_argument("--out", type=Path, default=ROOT / "dist" / "rc-local" / "SBOM.json")
    ap.add_argument("--verify", action="store_true", help="Exit non-zero if any archive sidecar mismatches")
    args = ap.parse_args()

    sbom = build_sbom(ROOT, args.rc_dir)
    if args.verify:
        bad = [a for a in sbom["release_artifacts"] if "sidecar_ok" in a and not a["sidecar_ok"]]
        if sum("sidecar_ok" in a for a in sbom["release_artifacts"]) != 2:
            print("ERROR: expected both platform archives", file=sys.stderr)
            return 1
        if bad:
            print(f"ERROR: artifact checksum verification failed: {bad}", file=sys.stderr)
            return 1

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(sbom, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({
        "out": str(args.out),
        "rust_packages": len(sbom["rust_packages"]),
        "external_rust_crates": sbom["external_rust_crate_count"],
        "dynamic_targets": len(sbom["runtime_dynamic_load_targets"]),
        "artifacts_verified": sum(1 for a in sbom["release_artifacts"] if a.get("sidecar_ok")),
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
