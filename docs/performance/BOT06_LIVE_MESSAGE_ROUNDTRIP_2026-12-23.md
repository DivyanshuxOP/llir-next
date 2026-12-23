# BOT06 Live Discord Gateway + REST Message Round-Trip (2026-12-23)

Redacted verification record for bot ID `1585172971369144373` in guild `1490581732682891264` (`DZai's server`), channel `1490581733115035701`. No credentials, tokens, or message bodies are stored in this repository.

## Results

| Check | Artifact | Result |
|---|---|---|
| Bot identity & single-guild membership | `target/gateway-hello/membership.json` | `status: "ok"`, `matching_id: true`, `guild_count: 1` |
| Gateway login, heartbeat acks, reconnect & resume | `target/gateway-hello/live-test.json` | **`probe_ok: true`** |
| REST send → verify → delete | `target/gateway-hello/message-test.json` | **`status: "ok"`**, `channel_verified: true`, `sent: true`, `verified: true`, `deleted: true`, `http_status: 0` |

## Root cause of prior HTTP 403

- Without an explicit `DiscordBot (...)` `User-Agent` header, Windows PowerShell 5.1 `Invoke-RestMethod` received `HTTP 403` on `/guilds/{id}/channels` and `/channels/{id}` even though `/users/@me` and `/users/@me/guilds` succeeded.
- Adding `User-Agent: DiscordBot (https://github.com/DivyanshuxOP/llir-next, 1.0)` in `target/gateway-hello/message-test-51.ps1` resolved the `403` immediately and passed send, verification, and deletion on the first attempt.
- **Note:** `target/gateway-hello/live-test.ps1` also required PowerShell 7 (`#requires -Version 7.0`), which is not installed on this host; `message-test-51.ps1` runs natively under Windows PowerShell 5.1.

## Follow-up

- Rotate/reset the bot token in the Discord Developer Portal if it has not been rotated since chat exposure.
- Ensure LLIR's Discord REST helper always sends a compliant `DiscordBot (...)` `User-Agent` header.
