import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

SCRIPT = Path(__file__).with_name("package_app.py").resolve()
OPENSSL = shutil.which("openssl") or "C:/Program Files/Git/usr/bin/openssl.exe"


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = self.root / ("demo.exe" if os.name == "nt" else "demo")
        self.app.write_bytes(b'#!/bin/sh\nprintf "%s" "$LLIR_SDL3_PATH"\n')
        self.archive = self.root / "app.zip"
        self.dest = self.root / "new app"
        self.build = ["build", "--binary", self.app, "--output", self.archive, "--kind"]
        self.install = ["install", self.archive, "--prefix", self.dest]
        self.remove = ["uninstall", "--prefix", self.dest]

    def cli(self, *args, fail=False):
        result = subprocess.run([sys.executable, SCRIPT, *args], capture_output=True, text=True)
        self.assertEqual(result.returncode, 2 if fail else 0, result.stderr)

    def test_web_preserves_data_and_changed_files(self):
        self.cli(*self.build, "web")
        self.cli(*self.install)
        self.cli(*self.install, fail=True)
        binary = self.dest / self.app.name
        binary.write_bytes(b"changed")
        self.cli(*self.remove, fail=True)
        self.assertEqual(binary.read_bytes(), b"changed")
        binary.write_bytes(self.app.read_bytes())
        db = self.dest / "notes.db"
        db.write_bytes(b"notes")
        self.cli(*self.remove)
        self.assertEqual(list(self.dest.iterdir()), [db])

    def test_desktop(self):
        self.cli(*self.build, "desktop", fail=True)
        sdl = self.root / "runtime"
        sdl.write_bytes(b"sdl")
        self.cli(*self.build, "desktop", "--sdl", sdl)
        self.cli(*self.install)
        runtime = self.dest / ("SDL3.dll" if os.name == "nt" else "libSDL3.so.0")
        self.assertEqual(runtime.read_bytes(), b"sdl")
        if os.name != "nt":
            self.assertEqual(subprocess.check_output([self.dest / "run.sh"], text=True), str(runtime.resolve()))
        self.cli(*self.remove)
        self.assertFalse(self.dest.exists())

    def test_rejects_corruption_and_extra_entries(self):
        self.cli(*self.build, "web")
        with zipfile.ZipFile(self.archive) as archive:
            manifest = archive.read(".llir-app.json")
        for extra in (False, True):
            with zipfile.ZipFile(self.archive, "w") as archive:
                archive.writestr(".llir-app.json", manifest)
                archive.writestr(self.app.name, self.app.read_bytes() if extra else b"changed")
                if extra:
                    archive.writestr("../escape", b"unexpected")
            self.cli(*self.install, fail=True)
            self.assertFalse(self.dest.exists())

    @unittest.skipUnless(Path(OPENSSL).exists(), "OpenSSL unavailable")
    def test_signature(self):
        key, pub = self.root / "key.pem", self.root / "pub.pem"
        subprocess.run([OPENSSL, "genrsa", "-out", key, "2048"], check=True)
        subprocess.run([OPENSSL, "rsa", "-in", key, "-pubout", "-out", pub], check=True)
        self.cli(*self.build, "web", "--sign-key", key)
        self.cli("verify", self.archive, fail=True)
        self.cli(*self.install, "--public-key", pub)
        with zipfile.ZipFile(self.archive) as archive:
            contents = {name: archive.read(name) for name in archive.namelist()}
        contents[".llir-app.json"] += b" "
        with zipfile.ZipFile(self.archive, "w") as archive:
            for name, data in contents.items():
                archive.writestr(name, data)
        self.cli("verify", self.archive, "--public-key", pub, fail=True)


if __name__ == "__main__":
    unittest.main()
