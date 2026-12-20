"""Validate both staged platform artifacts before any GitHub release operation."""

import hashlib
import sys
from pathlib import Path

ARCHIVES = ("llirc-linux-x86_64.tar.gz", "llirc-windows-x86_64.zip")


def verify_pair(directory: Path) -> None:
    expected = {name + suffix for name in ARCHIVES for suffix in ("", ".sha256")}
    actual = {path.name for path in directory.iterdir()}
    if actual != expected:
        raise ValueError(f"unexpected or missing release files: {sorted(actual ^ expected)}")
    for filename in expected:
        path = directory / filename
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"invalid release file: {filename}")
    for name in ARCHIVES:
        digest = hashlib.sha256((directory / name).read_bytes()).hexdigest()
        checksum = (directory / (name + ".sha256")).read_text(encoding="ascii")
        if checksum.splitlines() != [f"{digest}  {name}"]:
            raise ValueError(f"checksum or filename mismatch: {name}")


if __name__ == "__main__":
    verify_pair(Path(sys.argv[1]))
