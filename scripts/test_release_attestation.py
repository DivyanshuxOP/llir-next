import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from verify_release_pair import ARCHIVES


@unittest.skipUnless(shutil.which("openssl"), "OpenSSL required")
class AttestationTests(unittest.TestCase):
    def test_signed_pair_and_tampering(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage = root / "stage"
            stage.mkdir()
            for name in ARCHIVES:
                data = name.encode()
                (stage / name).write_bytes(data)
                (stage / (name + ".sha256")).write_text(
                    hashlib.sha256(data).hexdigest() + "  " + name + "\n"
                )
            metadata = root / "metadata.json"
            metadata.write_text(json.dumps({"packages": [
                {"name": "example", "version": "1.0", "license": "MIT"}
            ]}))
            private, public = root / "private.pem", root / "public.pem"
            subprocess.run(["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt",
                            "rsa_keygen_bits:2048", "-out", str(private)],
                           check=True, capture_output=True)
            subprocess.run(["openssl", "pkey", "-in", str(private), "-pubout",
                            "-out", str(public)], check=True, capture_output=True)
            manifest, signature = root / "manifest.json", root / "manifest.sig"

            def run(mode, key, check=True):
                return subprocess.run([
                    sys.executable, str(Path(__file__).with_name("release_attestation.py")),
                    mode, "--stage", str(stage), "--metadata", str(metadata),
                    "--commit", "a" * 40, "--manifest", str(manifest),
                    "--signature", str(signature), "--key", str(key),
                ], check=check, capture_output=True)

            run("sign", private)
            run("verify", public)
            metadata.write_text(json.dumps({"packages": [{"name": "changed", "version": "1"}]}))
            self.assertNotEqual(run("verify", public, False).returncode, 0)
            manifest.write_bytes(manifest.read_bytes() + b" ")
            self.assertNotEqual(run("verify", public, False).returncode, 0)


if __name__ == "__main__":
    unittest.main()
