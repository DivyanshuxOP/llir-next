"""Local release rehearsal. Never contacts GitHub or runs downloaded artifacts."""

import hashlib
import shutil
import sys
import subprocess
import tempfile
import unittest
from pathlib import Path

from verify_release_pair import ARCHIVES, verify_pair

ROOT = Path(__file__).resolve().parents[1]


class ReleasePairTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.staged = self.root / "staged"
        self.staged.mkdir()
        for name in ARCHIVES:
            data = name.encode()
            (self.staged / name).write_bytes(data)
            ending = "" if name.endswith(".zip") else "\n"
            (self.staged / (name + ".sha256")).write_text(
                f"{hashlib.sha256(data).hexdigest()}  {name}{ending}", encoding="ascii"
            )

    def test_complete_pair(self):
        verify_pair(self.staged)

    def test_missing_file(self):
        for path in list(self.staged.iterdir()):
            data = path.read_bytes()
            path.unlink()
            with self.subTest(path=path), self.assertRaises(ValueError):
                verify_pair(self.staged)
            path.write_bytes(data)

    def test_modified_archive(self):
        (self.staged / ARCHIVES[0]).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            verify_pair(self.staged)

    def test_extra_asset(self):
        (self.staged / "unexpected.txt").touch()
        with self.assertRaises(ValueError):
            verify_pair(self.staged)

    def test_misdirected_checksum(self):
        checksum = self.staged / (ARCHIVES[1] + ".sha256")
        checksum.write_text(checksum.read_text().replace(ARCHIVES[1], ARCHIVES[0]))
        with self.assertRaises(ValueError):
            verify_pair(self.staged)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux release job")
    def test_promotion_rehearsal(self):
        import textwrap

        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        job = workflow.split("\n  release:\n", 1)[1]
        self.assertIn("needs: package", job)
        self.assertIn("needs.package.result == 'success'", job)
        run = textwrap.dedent(job.split("        run: |\n", 1)[1])
        (self.root / "scripts").mkdir()
        shutil.copy(ROOT / "scripts/verify_release_pair.py", self.root / "scripts")
        shutil.copy(ROOT / "scripts/generate_sbom.py", self.root / "scripts")
        for filename in ("Cargo.lock", "LICENSE"):
            shutil.copy(ROOT / filename, self.root)
        # Limit PATH to a private directory so even a broken mock cannot publish.
        (self.root / "python3").symlink_to(sys.executable)
        mock = 'gh() { echo "$@" >> calls; return "$MOCK_STATUS"; }\n'
        calls = self.root / "calls"

        def rehearse(status, tag="v1.0.0"):
            return subprocess.run(
                ["/bin/bash", "-c", mock + run], cwd=self.root, capture_output=True,
                env={"PATH": str(self.root), "MOCK_STATUS": str(status), "GITHUB_REF_NAME": tag},
            )

        failed = rehearse(1)
        self.assertNotEqual(failed.returncode, 0)
        self.assertNotIn("release edit", calls.read_text())
        calls.unlink()
        success = rehearse(0)
        self.assertEqual(success.returncode, 0, success.stderr)
        create, edit = calls.read_text().splitlines()
        self.assertIn("--draft", create)
        self.assertIn("--draft=false", edit)
        calls.unlink()
        self.assertNotIn("--prerelease", create + edit)
        rc = rehearse(0, "v1.0.1-rc.1")
        self.assertEqual(rc.returncode, 0, rc.stderr)
        create, edit = calls.read_text().splitlines()
        self.assertIn("SBOM.json", create)
        self.assertTrue((self.root / "SBOM.json").is_file())
        for line in (create, edit):
            self.assertIn("--prerelease", line)
            self.assertIn("--latest=false", line)
        calls.unlink()
        (self.staged / ARCHIVES[1]).unlink()
        self.assertNotEqual(rehearse(0).returncode, 0)
        self.assertFalse(calls.exists())


if __name__ == "__main__":
    unittest.main()
