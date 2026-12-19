#!/usr/bin/env python3
"""Check current LLIR capability claims and local website links for drift."""

from __future__ import annotations

from html.parser import HTMLParser
import json
from pathlib import Path
import re
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parents[1]
WEBSITE = ROOT / "website"
SOURCE_SKILL = ROOT / ".agents/skills/llir/SKILL.md"
WEBSITE_SKILL = WEBSITE / "llir-skill.md"


class LinkCollector(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.links: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        for name, value in attrs:
            if name in {"href", "src"} and value:
                self.links.append(value)


def require_text(path: Path, text: str, errors: list[str]) -> None:
    if text not in path.read_text(encoding="utf-8"):
        errors.append(f"{path.relative_to(ROOT)} must mention {text!r}")


def reject_text(path: Path, text: str, errors: list[str]) -> None:
    if text.casefold() in path.read_text(encoding="utf-8").casefold():
        errors.append(f"{path.relative_to(ROOT)} contains stale status text {text!r}")


def check_local_links(errors: list[str]) -> None:
    for page in sorted(WEBSITE.glob("*.html")):
        collector = LinkCollector()
        collector.feed(page.read_text(encoding="utf-8"))
        for value in collector.links:
            parsed = urlsplit(value)
            if parsed.scheme or parsed.netloc or not parsed.path:
                continue
            target = (page.parent / parsed.path).resolve()
            try:
                target.relative_to(ROOT.resolve())
            except ValueError:
                errors.append(f"{page.relative_to(ROOT)} link escapes website directory: {value}")
                continue
            if not target.exists():
                errors.append(f"{page.relative_to(ROOT)} links to missing local target: {value}")


def main() -> int:
    errors: list[str] = []
    inventory = ROOT / "docs/LLIR_CAPABILITY_INVENTORY.md"
    scorecard = ROOT / "docs/LLIR_CODEBASE_SCORECARD_2026-12-18.md"
    roadmap = ROOT / "docs/LLIR_5_OF_5_PROGRAM.md"
    site_home = WEBSITE / "index.html"
    site_docs = WEBSITE / "docs.html"
    skill = SOURCE_SKILL

    # The same deliberately scoped status must appear in the maintained sources and site.
    require_text(inventory, "W1–W5 implementation with starter apps", errors)
    require_text(inventory, "Experimental ABI v2", errors)
    require_text(site_home, "W1–W5", errors)
    require_text(site_home, "ABI v2", errors)
    require_text(site_docs, "Android Framework (Experimental)", errors)
    require_text(site_docs, "Two-device discovery/audio", errors)
    require_text(skill, "ABI v2", errors)
    require_text(skill, "Keep Android experimental", errors)
    require_text(scorecard, "LLIR 5/5 Maturity Program", errors)
    require_text(roadmap, "Definition of 5/5", errors)

    for path in (site_home, site_docs, WEBSITE / "changelog.html", skill):
        reject_text(path, "remain active roadmap items", errors)
        reject_text(path, "Activity lifecycle callbacks are not connected", errors)
        reject_text(path, "the current adapter does not open AAudio streams", errors)

    if SOURCE_SKILL.read_text(encoding="utf-8") != WEBSITE_SKILL.read_text(encoding="utf-8"):
        errors.append("website/llir-skill.md is stale. Run python scripts/build_llir_docs_bundle.py")

    check_local_links(errors)

    manifest_path = ROOT / "docs/CAPABILITY_MANIFEST.json"
    if not manifest_path.exists():
        errors.append("docs/CAPABILITY_MANIFEST.json is missing")
    else:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        for cap in manifest.get("capabilities", []):
            if cap.get("status") not in {"supported", "experimental", "planned"}:
                errors.append(f"invalid status in CAPABILITY_MANIFEST.json: {cap!r}")
            for rel_path, marker in cap.get("required_markers", {}).items():
                require_text(ROOT / rel_path, marker, errors)
        for prov in manifest.get("benchmark_provenance", []):
            for key in ("report", "script"):
                rel = prov.get(key)
                if not rel or not (ROOT / rel).exists():
                    errors.append(f"missing benchmark provenance {key}: {rel!r}")

    # B1: Verify every LLIR-1.* section heading in the normative reference is mapped in LANGUAGE_COMPATIBILITY_MATRIX.md
    lang_ref = ROOT / "docs/LLIR_V1_LANGUAGE_REFERENCE.md"
    compat_matrix = ROOT / "docs/LANGUAGE_COMPATIBILITY_MATRIX.md"
    if lang_ref.exists() and compat_matrix.exists():
        ref_ids = sorted(set(re.findall(r"^##\s+(LLIR-1\.\d+)\b", lang_ref.read_text(encoding="utf-8"), re.MULTILINE)))
        matrix_text = compat_matrix.read_text(encoding="utf-8")
        for spec_id in ref_ids:
            if f"`{spec_id}`" not in matrix_text:
                errors.append(f"unmapped normative spec ID in LANGUAGE_COMPATIBILITY_MATRIX.md: {spec_id}")

    if errors:
        for error in errors:
            print(f"ERROR: {error}")
        return 1
    print("Capability status, agent skill copy, and website local links are consistent")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
