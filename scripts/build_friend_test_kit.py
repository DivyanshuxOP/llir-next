#!/usr/bin/env python3
"""Build the downloadable 7-day LLIR-Production-Test-Kit for independent testers."""
from __future__ import annotations

import argparse
import hashlib
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

EXERCISES_LLIR: dict[str, tuple[str, str]] = {
    "hello_world": (
        "none",
        '(P "Hello from LLIR")\n',
    ),
    "calculator": (
        "none",
        '(Fn clamp ((x Int) (lo Int) (hi Int)) -> Int\n'
        '    (If (< x lo) (Ret lo))\n'
        '    (If (> x hi) (Ret hi))\n'
        '    (Ret x))\n'
        '(Set total (+ (Call clamp -5 0 10) (Call clamp 42 0 10)))\n'
        '(P (Cat "calc_ok=" (Str total)))\n',
    ),
    "file_processing": (
        "fs",
        '(FW "sample.txt" "llir-pilot-ok")\n'
        '(Set body (FR "sample.txt"))\n'
        '(P (Cat "file_ok=" body))\n',
    ),
    "sqlite_app": (
        "fs,sqlite",
        '(Import "std/sqlite.llir")\n'
        '(ErrClr)\n'
        '(SQLExec "pilot.db" "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL)")\n'
        '(SQLExec "pilot.db" "DELETE FROM notes")\n'
        '(SQLExec "pilot.db" "INSERT INTO notes (body) VALUES (\'hello-sqlite\')")\n'
        '(Set rows (Call db_query_rows "pilot.db" "SELECT body FROM notes"))\n'
        '(P (Cat "sqlite_ok=" (Str (MGet (VGet rows 0) "body"))))\n',
    ),
    "http_server": (
        "net",
        '(Serve "127.0.0.1" 18080\n'
        '    (Route "GET" "/healthz"\n'
        '        (Resp 200 "text/plain" "ok")))\n',
    ),
    "native_module": (
        "none",
        '(Set sb (SBNew))\n'
        '(SBPush sb "llir-native")\n'
        '(Set text (SBStr sb))\n'
        '(SBFree sb)\n'
        '(P (Cat "native_ok=" text))\n',
    ),
}

START_HERE_MD = """# LLIR Production Test Kit (v1.0.0-rc.1-local, Unsigned)

Thank you for testing LLIR! No prior LLIR experience is needed.
The automated runners require a C compiler (clang or gcc, or cc on Ubuntu) on PATH.
Plan on **15–20 minutes per day** across seven days (you do **not** need to leave your PC on).

> **Note:** This is an **unsigned internal evaluation build**. Verify SHA-256 checksums before extracting/installing. Do **not** commit or share personal files, usernames, or credentials — the automated test scripts write only sanitized results to `results/`.

## What's inside

- `installer/` — Verified Windows & Linux RC archives, `.sha256` sidecars, `install.ps1`, `install.sh`, `LICENSE`, `SBOM.json`
- `exercises/` — 6 readable `.llh` programs (`hello_world`, `calculator`, `file_processing`, `sqlite_app`, `http_server`, `native_module`)
- `test-windows.bat` — Automated Windows x86-64 test runner
- `test-linux.sh` — Automated Linux (Ubuntu x86-64) test runner
- `upgrade-test/` — Upgrade checklist
- `rollback-test/` — Rollback checklist
- `results/` — Generated sanitized report file to send back

## Quick Start

### Windows 10/11 x86-64
1. Open PowerShell in this folder and verify checksums:
   `Get-FileHash installer\\llirc-windows-x86_64.zip -Algorithm SHA256`
2. Double-click or run: `.\\test-windows.bat`
3. Send back the newly generated `results\\report-windows-*.txt`.

### Ubuntu Linux x86-64
1. In a terminal inside this folder:
   `(cd installer && sha256sum -c llirc-linux-x86_64.tar.gz.sha256)`
2. Run: `chmod +x test-linux.sh && ./test-linux.sh`
3. Send back the newly generated `results/report-linux-*.txt`.

## 7-Day Schedule

| Day | Activity | Est. time |
|---|---|---|
| 1 | Verify checksum, install LLIR, compile & run `hello_world.llh` | 15 min |
| 2 | Edit & run `calculator.llh` (functions, branches, loops) | 15 min |
| 3 | Run `file_processing.llh` and `sqlite_app.llh` | 15 min |
| 4 | Check and optionally start `http_server.llh`, visit `http://127.0.0.1:18080/healthz` | 20 min |
| 5 | Trigger a typo error, run `llirc explain E_SYNTAX` & `llirc inspect --ownership` | 15 min |
| 6 | Follow `upgrade-test/README.md` and `rollback-test/README.md` | 15 min |
| 7 | Run `native_module.llh`, uninstall cleanly, note anything confusing | 20 min |
"""

TEST_WINDOWS_BAT = r"""@echo off
setlocal EnableExtensions EnableDelayedExpansion
set "PSModulePath="
cd /d "%~dp0" || exit /b 1
if not exist results mkdir results
:new_report
set "REPORT=results\report-windows-%RANDOM%-%RANDOM%.txt"
if exist "%REPORT%" goto new_report
echo LLIR Independent Test Report (Windows) > "%REPORT%"
if errorlevel 1 exit /b 1
:new_work
set "WORK=%CD%\work-windows-%RANDOM%-%RANDOM%"
mkdir "%WORK%" 2>nul
if errorlevel 1 exit /b 1
set "FAILED=0"
powershell -NoProfile -Command "$ErrorActionPreference = 'Stop'; $exp = (Get-Content 'installer\llirc-windows-x86_64.zip.sha256').Split(' ')[0].ToLower(); $act = (Get-FileHash 'installer\llirc-windows-x86_64.zip' -Algorithm SHA256).Hash.ToLower(); if ($exp -ne $act) { exit 1 }"
if errorlevel 1 (
  echo Archive checksum: FAIL >> "%REPORT%"
  exit /b 1
)
echo Archive checksum: OK >> "%REPORT%"
powershell -NoProfile -Command "Expand-Archive 'installer\llirc-windows-x86_64.zip' (Join-Path $env:WORK 'pkg')"
if errorlevel 1 (
  echo Extract: FAIL >> "%REPORT%"
  exit /b 1
)
set "LLIRC=%WORK%\pkg\llirc.exe"
if not exist "%LLIRC%" (
  echo Compiler missing >> "%REPORT%"
  exit /b 1
)
"%LLIRC%" --version >nul 2>&1
if errorlevel 1 (
  echo Compiler startup: FAIL >> "%REPORT%"
  exit /b 1
)
where clang >nul 2>&1
if errorlevel 1 (
  where gcc >nul 2>&1
  if errorlevel 1 (
    echo C compiler: MISSING >> "%REPORT%"
    exit /b 1
  )
)
set "LLIR_FS_ROOT=%WORK%"
call :run_ex hello_world none "Hello from LLIR"
call :run_ex calculator none "calc_ok=10"
call :run_ex file_processing fs "file_ok=llir-pilot-ok"
call :run_ex sqlite_app "fs,sqlite" "sqlite_ok=hello-sqlite"
call :run_ex native_module none "native_ok=llir-native"
"%LLIRC%" check --cap=net "exercises\http_server.llh" >nul 2>&1
if errorlevel 1 (
  echo EX http_server: CHECK_FAIL >> "%REPORT%"
  set "FAILED=1"
) else (
  echo EX http_server: CHECK_OK >> "%REPORT%"
)
"%LLIRC%" inspect --ownership "exercises\native_module.llh" >nul 2>&1
if errorlevel 1 (
  echo Ownership inspection: FAIL >> "%REPORT%"
  set "FAILED=1"
) else (
  echo Ownership inspection: OK >> "%REPORT%"
)
"%LLIRC%" check --cap=fs "exercises\file_processing.llh" >nul 2>&1
if errorlevel 1 (
  echo NEG cap_denied: BASELINE_FAIL >> "%REPORT%"
  set "FAILED=1"
  goto finish
)
"%LLIRC%" check --cap=none "exercises\file_processing.llh" >nul 2>&1
if errorlevel 1 (
  echo NEG cap_denied: OK >> "%REPORT%"
) else (
  echo NEG cap_denied: UNEXPECTED_PASS >> "%REPORT%"
  set "FAILED=1"
)
:finish
echo Work directory retained for inspection >> "%REPORT%"
type "%REPORT%"
exit /b %FAILED%

:run_ex
set "EX=%~1"
set "CAPS=%~2"
set "EXPECT=%~3"
"%LLIRC%" "exercises\%EX%.llh" "--cap=%CAPS%" -o "%WORK%\%EX%.exe" >nul 2>&1
if errorlevel 1 (
  echo EX %EX%: COMPILE_FAIL >> "%REPORT%"
  set "FAILED=1"
  exit /b 1
)
pushd "%WORK%" || (set "FAILED=1" & exit /b 1)
".\%EX%.exe" > "%EX%.out" 2>nul
set "RC=!ERRORLEVEL!"
set "GOT="
set /p GOT=<"%EX%.out"
popd
if "!RC!"=="0" if "!GOT!"=="!EXPECT!" (
  echo EX %EX%: PASS >> "%REPORT%"
  exit /b 0
)
echo EX %EX%: FAIL >> "%REPORT%"
set "FAILED=1"
exit /b 1
"""

TEST_LINUX_SH = r"""#!/usr/bin/env bash
set -uo pipefail
cd -- "$(dirname -- "$0")" || exit 1
mkdir -p results || exit 1
REPORT=$(mktemp results/report-linux-XXXXXX.txt) || exit 1
echo "LLIR Independent Test Report (Linux)" > "$REPORT"
echo "Generated-UTC: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$REPORT"
fail() { echo "ERROR: $1" >> "$REPORT"; cat "$REPORT"; exit 1; }
(cd installer && sha256sum -c llirc-linux-x86_64.tar.gz.sha256) >> "$REPORT" 2>&1 || fail "archive checksum"
WORK=$(mktemp -d "$PWD/work-linux-XXXXXX") || fail "work directory"
mkdir "$WORK/pkg" || fail "package directory"
tar -xzf installer/llirc-linux-x86_64.tar.gz -C "$WORK/pkg" >> "$REPORT" 2>&1 || fail "archive extraction"
LLIRC=$(find "$WORK/pkg" -maxdepth 3 -name llirc -type f -print -quit)
[[ -n "$LLIRC" ]] || fail "compiler missing"
chmod +x "$LLIRC" || fail "compiler permissions"
"$LLIRC" --version >> "$REPORT" 2>&1 || fail "compiler startup"
if command -v clang >/dev/null || command -v gcc >/dev/null || command -v cc >/dev/null; then
  echo "C compiler: found" >> "$REPORT"
else
  fail "C compiler missing"
fi
export LLIR_FS_ROOT="$WORK"
FAILED=0
run_ex() {
  local ex="$1" caps="$2" expect="$3" got
  if ! "$LLIRC" "exercises/$ex.llh" "--cap=$caps" -o "$WORK/$ex" >/dev/null 2>&1; then
    echo "EX $ex: COMPILE_FAIL" >> "$REPORT"
    FAILED=1
    return
  fi
  if got=$(cd "$WORK" && "./$ex" 2>/dev/null) && [[ "$got" == "$expect" ]]; then
    echo "EX $ex: PASS" >> "$REPORT"
  else
    echo "EX $ex: FAIL" >> "$REPORT"
    FAILED=1
  fi
}
run_ex hello_world none "Hello from LLIR"
run_ex calculator none "calc_ok=10"
run_ex file_processing fs "file_ok=llir-pilot-ok"
run_ex sqlite_app fs,sqlite "sqlite_ok=hello-sqlite"
run_ex native_module none "native_ok=llir-native"
if "$LLIRC" check --cap=net exercises/http_server.llh >/dev/null 2>&1; then
  echo "EX http_server: CHECK_OK" >> "$REPORT"
else
  echo "EX http_server: CHECK_FAIL" >> "$REPORT"
  FAILED=1
fi
if "$LLIRC" inspect --ownership exercises/native_module.llh >/dev/null 2>&1; then
  echo "Ownership inspection: OK" >> "$REPORT"
else
  echo "Ownership inspection: FAIL" >> "$REPORT"
  FAILED=1
fi
if ! "$LLIRC" check --cap=fs exercises/file_processing.llh >/dev/null 2>&1; then
  echo "NEG cap_denied: BASELINE_FAIL" >> "$REPORT"
  FAILED=1
elif "$LLIRC" check --cap=none exercises/file_processing.llh >/dev/null 2>&1; then
  echo "NEG cap_denied: UNEXPECTED_PASS" >> "$REPORT"
  FAILED=1
else
  echo "NEG cap_denied: OK" >> "$REPORT"
fi
echo "Work directory retained for inspection" >> "$REPORT"
cat "$REPORT"
exit "$FAILED"
"""

UPGRADE_MD = """# Day 6A — Upgrade Test

1. Install LLIR from `installer/` into a temporary directory (do not touch system folders).
2. Confirm `llirc --version` and record the archive SHA-256 from `installer/*.sha256`.
3. Compile `exercises/calculator.llh` and verify `calc_ok=10`.
4. Re-run the installer over the same prefix (simulating an upgrade) and confirm:
   - Your own `.llh` files and data are untouched.
   - `llirc --version` still works and `calculator.llh` still prints `calc_ok=10`.
"""

ROLLBACK_MD = """# Day 6B — Rollback & Uninstall Test

1. Verify the previous archive checksum (when a second version is supplied) before installing.
2. Restore the previous binary into the same temporary install prefix.
3. Confirm `llirc --version` reflects the restored build and `exercises/calculator.llh` prints `calc_ok=10`.
4. Delete the temporary install prefix (or run the uninstaller) and verify `llirc` is no longer on PATH while your project files remain intact.
"""


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--llirc", type=Path, default=ROOT / "target" / "release" / "llirc.exe")
    ap.add_argument("--rc-dir", type=Path, default=ROOT / "dist" / "rc-local")
    ap.add_argument("--out-dir", type=Path, default=ROOT / "dist" / "LLIR-Production-Test-Kit")
    ap.add_argument("--zip-out", type=Path, default=ROOT / "dist" / "LLIR-Production-Test-Kit-v1.0.0-rc.zip")
    args = ap.parse_args()

    if not args.llirc.is_file():
        raise SystemExit(f"llirc not found: {args.llirc}")

    kit = args.out_dir
    for sub in ("installer", "exercises", "upgrade-test", "rollback-test", "results"):
        (kit / sub).mkdir(parents=True, exist_ok=True)

    # Docs and scripts
    (kit / "START_HERE.md").write_text(START_HERE_MD, encoding="utf-8")
    (kit / "test-windows.bat").write_text(TEST_WINDOWS_BAT, encoding="ascii", newline="\r\n")
    sh_path = kit / "test-linux.sh"
    sh_path.write_text(TEST_LINUX_SH.replace("\r\n", "\n"), encoding="utf-8", newline="\n")
    (kit / "upgrade-test" / "README.md").write_text(UPGRADE_MD, encoding="utf-8")
    (kit / "rollback-test" / "README.md").write_text(ROLLBACK_MD, encoding="utf-8")
    (kit / "results" / ".keep").write_text("", encoding="utf-8")

    # Convert every exercise from compact .llir -> idiomatic readable .llh
    with tempfile.TemporaryDirectory(prefix="llir-kit-ex-") as td:
        tmp = Path(td)
        for name, (_caps, src) in EXERCISES_LLIR.items():
            llir_p = tmp / f"{name}.llir"
            llir_p.write_text(src, encoding="utf-8")
            llh_p = kit / "exercises" / f"{name}.llh"
            subprocess.run(
                [str(args.llirc), "convert", str(llir_p), "--to", "human", "-o", str(llh_p), "--force"],
                check=True,
            )

    # Copy verified RC archives, sidecars, SBOM, license, and installers
    for rel in (
        "pair/llirc-windows-x86_64.zip",
        "pair/llirc-windows-x86_64.zip.sha256",
        "pair/llirc-linux-x86_64.tar.gz",
        "pair/llirc-linux-x86_64.tar.gz.sha256",
        "SBOM.json",
    ):
        src = args.rc_dir / rel
        if not src.is_file():
            raise SystemExit(f"missing RC input: {src}")
        shutil.copy2(src, kit / "installer" / src.name)
    for rel in ("LICENSE", "install.ps1", "install.sh"):
        src = ROOT / rel
        if src.is_file():
            shutil.copy2(src, kit / "installer" / src.name)

    # Zip cleanly with normalized forward-slash paths
    args.zip_out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(args.zip_out, "w", zipfile.ZIP_DEFLATED) as zf:
        generated = [
            kit / "START_HERE.md", kit / "test-windows.bat", sh_path,
            kit / "upgrade-test" / "README.md", kit / "rollback-test" / "README.md",
            kit / "results" / ".keep",
            *(kit / "exercises" / f"{name}.llh" for name in EXERCISES_LLIR),
            *(kit / "installer" / Path(rel).name for rel in (
                "pair/llirc-windows-x86_64.zip", "pair/llirc-windows-x86_64.zip.sha256",
                "pair/llirc-linux-x86_64.tar.gz", "pair/llirc-linux-x86_64.tar.gz.sha256",
                "SBOM.json", "LICENSE", "install.ps1", "install.sh"
            )),
        ]
        for f in sorted(generated):
            if f.is_file():
                arcname = "LLIR-Production-Test-Kit/" + f.relative_to(kit).as_posix()
                zf.write(f, arcname)

    digest = sha256_file(args.zip_out)
    sidecar = args.zip_out.with_name(args.zip_out.name + ".sha256")
    sidecar.write_text(f"{digest}  {args.zip_out.name}\n", encoding="ascii")
    print(f"KIT_DIR={kit}")
    print(f"KIT_ZIP={args.zip_out} ({args.zip_out.stat().st_size} bytes)")
    print(f"KIT_SHA256={digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
