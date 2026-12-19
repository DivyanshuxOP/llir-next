#!/usr/bin/env python3
"""Build the offline LLIR docs bundle from its maintained source documents."""

from pathlib import Path
import argparse


ROOT = Path(__file__).resolve().parents[1]
SOURCES = (
    ROOT / ".agents/skills/llir/SKILL.md",
    ROOT / "docs/SOURCE_CONVERSION_PROTOCOL.md",
    ROOT / "docs/RUNTIME_EFFICIENCY_PLAN.md",
    ROOT / "docs/ANDROID_RUNTIME_PROFILE.md",
    ROOT / "docs/ANDROID_LOCAL_NET_CONTRACT.md",
    ROOT / "docs/ANDROID_AUDIO_CONTRACT.md",
    ROOT / "docs/LLIR_CODEBASE_SCORECARD_2026-12-18.md",
    ROOT / "docs/LLIR_5_OF_5_PROGRAM.md",
    ROOT / "docs/superpowers/plans/2026-12-18-llir-5-of-5-handoff.md",
)
OUTPUT = ROOT / "website/llir-docs-bundle.md"
SKILL_SOURCE = ROOT / ".agents/skills/llir/SKILL.md"
SKILL_OUTPUT = ROOT / "website/llir-skill.md"


def expected_bundle() -> str:
    sections = ["# LLIR v1.0.0 Offline Reference Bundle"]
    sections.extend(path.read_text(encoding="utf-8").strip() for path in SOURCES)
    return "\n\n---\n\n".join(sections) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if generated website copies are stale")
    args = parser.parse_args()
    expected = expected_bundle()
    skill = SKILL_SOURCE.read_text(encoding="utf-8")
    if args.check:
        stale = [path.relative_to(ROOT) for path, content in ((OUTPUT, expected), (SKILL_OUTPUT, skill))
                 if not path.exists() or path.read_text(encoding="utf-8") != content]
        if stale:
            raise SystemExit("Stale generated website documents: " + ", ".join(map(str, stale)) + ". Run python scripts/build_llir_docs_bundle.py")
        print("Website offline docs and agent skill are current")
        return
    OUTPUT.write_text(expected, encoding="utf-8", newline="\n")
    SKILL_OUTPUT.write_text(skill, encoding="utf-8", newline="\n")
    print(f"Generated {OUTPUT.relative_to(ROOT)} and {SKILL_OUTPUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
