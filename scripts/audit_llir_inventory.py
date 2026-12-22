"""Map tracked LLIR components and evidence gaps without reading private work directories."""
import argparse
import csv
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).splitlines()


def inventory(base):
    base_sha = git("rev-parse", "--verify", base + "^{commit}")[0]
    tracked = git("ls-files", "--", "std", "examples", "crates", "templates", "editors",
                  "website", "scripts", "benchmarks", "fuzz", ".github")
    changed = set(git("diff", "--name-only", base_sha, "--"))
    tests = {p: (ROOT / p).read_text(encoding="utf-8", errors="replace")
             for p in tracked if ("/tests/" in p and p.endswith(".rs"))
             or (p.startswith("scripts/test_") and p.endswith(".py"))}
    for path in tracked:
        if path in tests:
            continue
        refs = [p for p, content in tests.items() if path in content]
        direct = path.startswith(("std/", "examples/")) and path.endswith(".llir")
        if direct and not refs:
            next_step = "trace indirect coverage or add fixture"
        elif direct:
            next_step = "review assertions"
        else:
            next_step = "not rated by path matching"
        yield dict(path=path, changed_since_base=path in changed,
                   literal_test_references=len(refs), followup=next_step,
                   tests=" ".join(refs), base=base_sha)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/master")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    rows = list(inventory(args.base))
    with args.out.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(f"{len(rows)} tracked non-test paths, {sum(r['changed_since_base'] for r in rows)} changed")
