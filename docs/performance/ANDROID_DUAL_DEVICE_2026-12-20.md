# Android Dual-Device Physical Verification (`AND08`, `2026-12-20`)

## 1. Verified Physical Devices

| Serial | Manufacturer / Model | Android / API | ABI | Security Patch | Status |
|---|---|---|---|---|---|
| `00196657G002996` | **Nothing `A001`** (`GalagaIND`) | Android 16 (**API 36**) | `arm64-v8a` | `2026-11-01` | **PASS** |
| `6DPVZLYPVS7PU4QW` | **realme `RMX5110`** (`RMX5110IN`) | Android 16 (**API 36**) | `arm64-v8a` | `2026-08-01` | **PASS** |

## 2. Native `arm64-v8a` Smoke Binary
- Toolchain: Android NDK `29.0.13846066` (`aarch64-linux-android24-clang.cmd -O2 -std=c11 -fPIE -pie`)
- Binary size: **`151,208` B (`147.7 KiB`)** (`--cap=fs`)
- Modules exercised on-device: `Split`/`Words`/`Join` (`PERF06`), `JDec`, `std/ui/layout.llir`, `std/ui/state.llir`, `std/web/middleware.llir`, and `FSumInts` overflow guard (`E53`).
- Results:
  - Nothing `A001`: `rc=0`, `4:alpha|beta|gamma|delta:3:42|4:1:1:v0|1:0|1:60:0`
  - realme `RMX5110`: `rc=0`, `4:alpha|beta|gamma|delta:3:42|4:1:1:v0|1:0|1:60:0`
- Cleaned up `/data/local/tmp/llir_*` on both devices after execution.

## 3. NDK ABI Symbol Audits (`scripts/verify_android_a9.py`)
- **`arm64-v8a`**: OK (`9 llir_abi_* symbols`)
- **`x86_64`**: OK (`9 llir_abi_* symbols`)
- Known script issue found: host bench in `scripts/verify_android_a9.py` references undeclared `llir_android_audio_push_frame` / `pop_frame` and triggers `-Wunused-function` on `llir_audio_playback_render`.

## 4. Two-Device Offline Wireless LAN Discovery (`AND04` — **PASS**)
- Topology: Nothing `A001` Mobile Hotspot (`ap0` = `10.228.221.180/24`), realme `RMX5110` client (`wlan0` = `10.228.221.91/24`), broadcast `10.228.221.255:19847`, no router / no internet.
- **Round 1 (Broadcast Discovery + Select + Ping)**: `CLI1 rc=0`, `peer_ip=10.228.221.180`, `discover_ms=215.20 ms`, `rtt_ms=13.93 ms`, `reply=PONG:A001:HELLO_LLIR`.
- **Round 2 (Peer Offline — no stale peer)**: `CLI2 rc=3`, `CLI_NO_PEER errno=11` (`EAGAIN`).
- **Round 3 (Peer Rejoin — re-discover + ping)**: `CLI3 rc=0`, `peer_ip=10.228.221.180`, `discover_ms=16.49 ms`, `rtt_ms=2.78 ms`, `reply=PONG:A001:HELLO_LLIR`.
- **Real-world finding**: Active VPN (`tun1` on Nothing `A001`) caused `OFFER` replies to be dropped/rerouted until disabled; production Android apps should exclude LAN/use `Network.bindSocket()` and document VPN caveats.
- Cleaned up `/data/local/tmp/and04_udp_arm64` on both devices.

## 5. Supported Subset Decision (`AND08`)
- **Verified**:
  - Native `arm64-v8a` CLI/runtime execution on **Android 16 (API 36)** across two manufacturers (Nothing + realme).
  - Real two-device offline UDP broadcast discovery, disconnect timeout, and rejoin over phone hotspot (`AND04`).
- **Still `experimental` / unverified**:
  - **API 37+** permission & storage checks (`AND03`) — neither device runs API 37+.
  - **Two-way push-to-talk audio** (`AND05`), lifecycle rotation/kill stress (`AND02`), reusable screen state (`AND06`), and full APK field demo (`AND07`).
