"""Extract every public LLIR function signature (typed and untyped) from std/**/*.llir."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
output = ROOT / ".agents/skills/llir/stdlib-reference.md"
lines = [
    "# Standard library API signatures",
    "",
    "Generated from all `std/**/*.llir` modules by `python scripts/generate_llir_api_reference.py`.",
    "Import the listed module before calling its functions. Call functions with `(Call name args...)` in `.llir` or `name(args...)` in `.llh`.",
    "",
]

total_modules = 0
total_fns = 0
for path in sorted((ROOT / "std").rglob("*.llir")):
    source = path.read_text(encoding="utf-8-sig")
    signatures = []
    for match in re.finditer(r"\(Fn\s+([\w-]+)\s+\(", source):
        depth = 1
        pos = match.end()
        while pos < len(source) and depth:
            depth += (source[pos] == "(") - (source[pos] == ")")
            pos += 1
        if depth != 0:
            continue
        header = " ".join(source[match.start():pos].split())
        result = re.match(r"\s*->\s*([\w<>]+)", source[pos:])
        if result:
            signatures.append(f"{header} -> {result[1]}")
        else:
            signatures.append(header)
    if signatures:
        total_modules += 1
        total_fns += len(signatures)
        lines.extend([f"## `{path.relative_to(ROOT).as_posix()}`", "", "```text", *signatures, "```", ""])

lines.insert(4, f"Coverage: **{total_fns}** functions across **{total_modules}** modules.")
lines.insert(5, "")
output.write_text("\n".join(lines), encoding="utf-8", newline="\n")
print(f"Generated {output.relative_to(ROOT)}: {total_fns} functions across {total_modules} modules")
