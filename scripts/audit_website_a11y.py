#!/usr/bin/env python3
"""DOC04: Static accessibility & semantic HTML audit for website/*.html."""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WEBSITE = ROOT / "website"


def main() -> int:
    html_files = sorted(WEBSITE.glob("*.html"))
    if not html_files:
        print("No HTML files found in website/", file=sys.stderr)
        return 1
    css_text = ""
    css_file = WEBSITE / "styles.css"
    if css_file.exists():
        css_text = css_file.read_text(encoding="utf-8", errors="replace")
    has_focus = bool(re.search(r":focus-visible|:focus\b", css_text, re.I))
    has_reduced_motion = bool(re.search(r"prefers-reduced-motion", css_text, re.I))
    print(f"styles.css: focus_css={has_focus} reduced_motion={has_reduced_motion}")
    issues = 0 if (has_focus and has_reduced_motion) else 1
    for p in html_files:
        t = p.read_text(encoding="utf-8", errors="replace")
        has_lang = bool(re.search(r"<html[^>]*\blang=", t, re.I))
        has_title = bool(re.search(r"<title>.*?</title>", t, re.I | re.S))
        has_vp = bool(re.search(r'name=["\']viewport["\']', t, re.I))
        has_main = bool(re.search(r"<main\b", t, re.I))
        has_skip = bool(re.search(r"skip[- ]?(to[- ]?)?(main|content)", t, re.I))
        imgs = re.findall(r"<img\b[^>]*>", t, re.I)
        imgs_no_alt = [i for i in imgs if not re.search(r"\balt=", i, re.I)]
        h1s = re.findall(r"<h1\b", t, re.I)
        print(
            f"{p.name}: lang={has_lang} title={has_title} vp={has_vp} "
            f"main={has_main} skip={has_skip} h1={len(h1s)} "
            f"imgs={len(imgs)} no_alt={len(imgs_no_alt)}"
        )
        if not (has_lang and has_title and has_vp and has_main and has_skip and len(h1s) == 1 and len(imgs_no_alt) == 0):
            issues += 1
    return 0 if issues == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
