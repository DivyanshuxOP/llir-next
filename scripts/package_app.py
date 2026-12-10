"""Build, authenticate and install native LLIR application ZIPs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

MANIFEST = ".llir-app.json"
SIGNATURE = ".llir-app.sig"
LIMIT = 128 * 1024 * 1024


def layout(kind, binary):
    if (not isinstance(binary, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,119}", binary)
            or binary.endswith(".") or binary.lower() in ("run.sh", "sdl3.dll", "libsdl3.so.0")
            or re.fullmatch(r"(?i:con|prn|aux|nul|com[0-9]|lpt[0-9])", binary.split(".")[0])):
        raise ValueError("unsafe or reserved executable name")
    if sys.platform == "win32" and not binary.lower().endswith(".exe"):
        raise ValueError("expected a Windows .exe")
    files = {binary: 0o755}
    if kind == "desktop":
        if sys.platform == "win32":
            files["SDL3.dll"] = 0o644
        else:
            files.update({"libSDL3.so.0": 0o644, "run.sh": 0o755})
    elif kind != "web":
        raise ValueError("unknown application kind")
    return files


def signature(data, key, sig=None):
    openssl = shutil.which("openssl")
    if not openssl and sys.platform == "win32":
        openssl = Path(os.environ["ProgramFiles"]) / "Git/usr/bin/openssl.exe"
    if not openssl:
        raise ValueError("install OpenSSL to sign or verify")
    cmd = [openssl, "dgst", "-sha256"]
    if sig is None:
        return subprocess.check_output(cmd + ["-sign", key.resolve()], input=data)
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "manifest.sig"
        path.write_bytes(sig)
        subprocess.check_output(cmd + ["-verify", key.resolve(), "-signature", path], input=data)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def build(args):
    name = args.binary.name
    modes = layout(args.kind, name)
    if bool(args.sdl) != (args.kind == "desktop"):
        raise ValueError("--sdl is required for desktop and forbidden for web")
    files = {name: args.binary.read_bytes()}
    if args.sdl:
        if sys.platform == "win32":
            files["SDL3.dll"] = args.sdl.read_bytes()
        else:
            files["libSDL3.so.0"] = args.sdl.read_bytes()
            files["run.sh"] = (
                '#!/bin/sh\nset -eu\n'
                'base=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)\n'
                'export LLIR_SDL3_PATH="$base/libSDL3.so.0"\n'
                f'exec "$base/{name}" "$@"\n'
            ).encode()
    if any(not data or len(data) > LIMIT for data in files.values()):
        raise ValueError("payload files must be nonempty and at most 128 MiB each")
    manifest = dict(format="llir-app-v1", platform=sys.platform, kind=args.kind, binary=name,
                    sha256={k: digest(v) for k, v in files.items()})
    files[MANIFEST] = json.dumps(manifest, sort_keys=True).encode()
    if args.sign_key:
        files[SIGNATURE] = signature(files[MANIFEST], args.sign_key)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(args.output, "x") as archive:
        for filename, data in files.items():
            info = zipfile.ZipInfo(filename)
            info.create_system = 3
            info.external_attr = (0o100000 | modes.get(filename, 0o644)) << 16
            archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def parse(data):
    doc = json.loads(data)
    if (not isinstance(doc, dict) or doc.get("format") != "llir-app-v1"
            or doc.get("platform") != sys.platform or not isinstance(doc.get("sha256"), dict)):
        raise ValueError("invalid manifest or wrong platform")
    modes = layout(doc.get("kind"), doc.get("binary"))
    if modes.keys() != doc["sha256"].keys():
        raise ValueError("unexpected payload layout")
    return doc["sha256"], modes


def verify(args):
    with zipfile.ZipFile(args.archive) as archive:
        names = archive.namelist()
        if (len(names) != len(set(names)) or MANIFEST not in names or len(names) > 5
                or any(i.file_size > LIMIT for i in archive.infolist())
                or archive.getinfo(MANIFEST).file_size > 4096):
            raise ValueError("invalid archive layout")
        data = archive.read(MANIFEST)
        if (SIGNATURE in names) != bool(args.public_key):
            raise ValueError("signed packages require --public-key and vice versa")
        if args.public_key:
            signature(data, args.public_key, archive.read(SIGNATURE))
        hashes, modes = parse(data)
        if set(names) - {MANIFEST, SIGNATURE} != modes.keys():
            raise ValueError("unexpected archive entries")
        files = {MANIFEST: data}
        for name, expected in hashes.items():
            files[name] = archive.read(name)
            if digest(files[name]) != expected:
                raise ValueError(f"checksum mismatch for {name}")
        return files, modes


def install(args):
    files, modes = verify(args)
    dest = args.prefix
    if dest.exists() or dest.is_symlink():
        raise ValueError("install prefix already exists")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        stage = Path(tmp) / "app"
        stage.mkdir()
        for name, data in files.items():
            path = stage / name
            path.write_bytes(data)
            path.chmod(modes.get(name, 0o644))
        stage.rename(dest)


def uninstall(dest):
    marker = dest / MANIFEST
    if dest.is_symlink() or marker.is_symlink() or not marker.is_file():
        raise ValueError("expected an LLIR installation directory")
    hashes, _ = parse(marker.read_bytes())
    for name, expected in hashes.items():
        path = dest / name
        if path.is_symlink() or digest(path.read_bytes()) != expected:
            raise ValueError(f"refusing to remove changed file {name}")
    for name in hashes:
        (dest / name).unlink()
    marker.unlink()
    if not any(dest.iterdir()):
        dest.rmdir()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("build")
    p.add_argument("--kind", choices=["desktop", "web"], required=True)
    for flag in ("binary", "sdl", "output", "sign-key"):
        p.add_argument("--" + flag, type=Path, required=flag in ("binary", "output"))
    for command in ("verify", "install", "uninstall"):
        p = commands.add_parser(command)
        if command != "uninstall":
            p.add_argument("archive", type=Path)
            p.add_argument("--public-key", type=Path)
        if command != "verify":
            p.add_argument("--prefix", type=Path, required=True)
    args = parser.parse_args()
    try:
        if sys.platform not in ("win32", "linux"):
            raise ValueError("only Windows and Linux are supported")
        if args.command == "uninstall":
            uninstall(args.prefix)
        else:
            {"build": build, "verify": verify, "install": install}[args.command](args)
    except (ValueError, OSError, zipfile.BadZipFile, subprocess.CalledProcessError, RuntimeError) as exc:
        parser.error(str(exc))
    print(f"{args.command} succeeded")


if __name__ == "__main__":
    main()
