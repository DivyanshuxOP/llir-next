"""Exercise the distributed installer with disposable native binaries and no real PATH changes."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest


ROOT = Path(__file__).resolve().parents[1]
WINDOWS = os.name == "nt"
EXE = "llirc.exe" if WINDOWS else "llirc"
SCRIPT = "install.ps1" if WINDOWS else "install.sh"
STUB = r"""
#include <stdio.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#define pause_one() Sleep(100)
#else
#include <unistd.h>
#define pause_one() sleep(1)
#endif
int main(int argc, char **argv) {
    if (argc != 2 || strcmp(argv[1], "--version")) return 2;
    FILE *stop = fopen("hold", "r");
    if (stop) {
        fclose(stop);
        FILE *ready = fopen("ready", "w");
        if (!ready) return 3;
        fclose(ready);
        for (int i=0; i<15; i++) {
            stop = fopen("hold", "r");
            if (!stop) break;
            fclose(stop);
            pause_one();
        }
        FILE *done = fopen("done", "w");
        if (done) fclose(done);
        return 4;
    }
    printf("llirc %d\n", VERSION);
    return VERSION == 0;
}
"""


class InstallerLifecycle(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.dest = self.root / "tools café"
        self.dest.mkdir()
        self.target = self.dest / EXE
        self.data = self.dest / "notes.txt"
        self.data.write_text("preserve")
        self.stub = self.root / "stub.c"
        self.stub.write_text(STUB)
        self.other = self.root / "other tools"
        self.other.mkdir()
        (self.other / EXE).write_bytes(b"unrelated tool")
        self.env = dict(os.environ, LLIR_INSTALL_DIR=str(self.dest), HOME=str(self.root),
                        PATH=str(self.other) + os.pathsep + os.environ["PATH"])
        (self.root / ".profile").write_text("# preserve\n")
        if WINDOWS:
            self.user_path = self.read_user_path()
        for version in range(3):
            package = self.root / str(version)
            package.mkdir()
            shutil.copy(ROOT / SCRIPT, package)
            subprocess.run(["clang" if WINDOWS else "cc", str(self.stub), "-o", str(package / EXE),
                            f"-DVERSION={version}"], check=True, timeout=30)

    @staticmethod
    def read_user_path():
        import winreg
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
                return winreg.QueryValueEx(key, "Path")
        except FileNotFoundError:
            return None

    def start(self, version, uninstall=False):
        script = str(self.root / str(version) / SCRIPT)
        command = ([os.environ.get("LLIR_TEST_POWERSHELL", "powershell.exe"), "-NoProfile",
                    "-ExecutionPolicy", "Bypass", "-File", script] if WINDOWS else ["bash", script])
        if uninstall:
            command.append("-Uninstall" if WINDOWS else "--uninstall")
        return subprocess.Popen(command, cwd=self.root, env=self.env, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT)

    def run_installer(self, version, uninstall=False, ok=True):
        with self.start(version, uninstall) as proc:
            output = proc.communicate(timeout=30)[0]
            self.assertEqual(proc.returncode == 0, ok, output)
        self.assertEqual(self.data.read_text(), "preserve")
        self.assertEqual((self.other / EXE).read_bytes(), b"unrelated tool")
        self.assertEqual((self.root / ".profile").read_text(), "# preserve\n")
        if WINDOWS:
            self.assertEqual(self.read_user_path(), self.user_path)

    def interrupt(self, version):
        hold = self.root / "hold"
        hold.touch()
        with self.start(version) as proc:
            try:
                self.wait_for("ready")
                proc.kill()
                proc.wait(timeout=10)
            finally:
                hold.unlink()
        self.wait_for("done")
        for name in ("ready", "done"):
            (self.root / name).unlink()

    def wait_for(self, name):
        deadline = time.monotonic() + 12
        while not (self.root / name).exists():
            if time.monotonic() >= deadline:
                self.fail(f"missing {name} marker")
            time.sleep(0.03)

    def test_interruption_upgrade_rollback_uninstall(self):
        self.interrupt(1)
        self.assertFalse(self.target.exists())
        self.run_installer(1)
        original = self.target.read_bytes()
        self.interrupt(2)
        self.assertEqual(self.target.read_bytes(), original)
        self.run_installer(0, ok=False)
        self.assertEqual(self.target.read_bytes(), original)
        self.run_installer(2)
        self.assertEqual(self.target.read_bytes(), (self.root / "2" / EXE).read_bytes())
        self.run_installer(1, uninstall=True, ok=False)
        self.assertEqual(self.target.read_bytes(), (self.root / "2" / EXE).read_bytes())
        self.run_installer(1)
        self.assertEqual(self.target.read_bytes(), original)
        self.run_installer(1, uninstall=True)
        self.assertFalse(self.target.exists())
        self.run_installer(1, uninstall=True)


if __name__ == "__main__":
    unittest.main()
