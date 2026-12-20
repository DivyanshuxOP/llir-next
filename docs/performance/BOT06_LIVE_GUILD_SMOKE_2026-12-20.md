# `BOT06` — Live Discord Private Smoke (Redacted, `2026-12-20`)

All credentials were passed via ephemeral environment variables and cleared immediately after execution. **No token bytes are stored in this file or repository.**

## Results (Windows 11 x64, `target/release/llirc.exe`, `--cap=net,env`)

| Check | Result | Notes |
|---|---|---|
| `examples/discord_bot_template/main.llir` | **PASS (`rc=0`)** | `BOT_TEMPLATE_READY:intents=4609:cmd=1:event=1` |
| `GET /users/@me` (`discord_get_me`) | **PASS (`rc=0`)** | Authenticated bot `Wonder of u` (`bot_id=1538054220752625694`) |
| `GET /users/@me/guilds` | **PASS (`rc=0`)** | `guilds_count=1` |
| `GET /guilds/<provided-id>` | **HTTP 404 (`code: 10004`)** | Returned `Unknown Guild` **with real rate-limit bucket header parsed** (`[bucket=a5389603c2ef2e3cffe2d047ad0cd651]`) |
| `WSConnect("wss://gateway.discord.gg/?v=10&encoding=json")` | **FAIL (`ws_ok=0`)** | Honest finding: Windows `WSConnect` could not establish `wss://` Gateway TLS session on this host (likely missing OpenSSL DLL on Windows PATH) |

## Action Required (Security Hygiene)
- Rotate/reset the temporary Discord test bot token in the Discord Developer Portal.

## Follow-Up
- Re-test `wss://gateway.discord.gg/?v=10&encoding=json` on Linux (with `libssl.so.3`) or with OpenSSL installed on Windows, plus a message send/delete cycle using a guild ID the bot is joined to.
