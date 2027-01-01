"""Create and verify a signed release manifest with OpenSSL.

Keys are supplied by the operator. Keep private keys outside the repository.
The public key used for verification must come from a separate trusted channel.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from verify_release_pair import ARCHIVES, verify_pair


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inventory(metadata):
    packages = json.loads(metadata.read_text(encoding="utf-8"))["packages"]
    if not packages:
        raise ValueError("empty dependency inventory")
    return sorted(
        ({"name": p["name"], "version": p["version"], "license": p.get("license"),
          "source": p.get("source")} for p in packages),
        key=lambda p: (p["name"], p["version"], p["source"] or ""),
    )


def manifest(stage, metadata, revision):
    verify_pair(stage)
    if len(revision) != 40 or any(c not in "0123456789abcdef" for c in revision):
        raise ValueError("expected full lowercase Git commit SHA")
    return {
        "schema_version": 1,
        "source_commit": revision,
        "archives": {name: digest(stage / name) for name in ARCHIVES},
        "cargo_metadata_sha256": digest(metadata),
        "cargo_packages": inventory(metadata),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["sign", "verify"])
    parser.add_argument("--stage", required=True, type=Path)
    parser.add_argument("--metadata", required=True, type=Path)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--signature", required=True, type=Path)
    parser.add_argument("--key", required=True, type=Path)
    args = parser.parse_args()
    expected = (json.dumps(manifest(args.stage, args.metadata, args.commit),
                           sort_keys=True, indent=2) + "\n").encode()
    if args.mode == "sign":
        args.manifest.write_bytes(expected)
        subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(args.key),
                        "-out", str(args.signature), str(args.manifest)], check=True)
    else:
        subprocess.run(["openssl", "dgst", "-sha256", "-verify", str(args.key),
                        "-signature", str(args.signature), str(args.manifest)], check=True)
        if args.manifest.read_bytes() != expected:
            raise ValueError("signed manifest differs from candidate inputs")


if __name__ == "__main__":
    main()
