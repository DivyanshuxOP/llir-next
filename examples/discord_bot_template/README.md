# LLIR Discord Bot Template (`BOT07`)

Fail-closed starter template using `std/discord.llir` and `std/discord/framework.llir`.

## Safety Defaults
- **Safe least-privilege intents**: uses `discord_intents_safe()` (excludes privileged `MESSAGE_CONTENT`).
- **Fail-closed configuration**: exits with code `2` if `DISCORD_TOKEN` or `DISCORD_GUILD_ID` is missing or invalid.
- **No implicit mentions**: `default_mentions = 0`.
- **Single-shard default**: optional plugins/sharding/voice remain deferred (`BOT08`).

## Run (config check / template smoke)
```sh
DISCORD_TOKEN=redacted DISCORD_GUILD_ID=123456789012345678 \
  llirc run --cap=sqlite,env,net examples/discord_bot_template/main.llir
```

## Rollback
Pin or revert the template by committing/restoring the previous revision in `llir.toml` / `llir.lock` (or `git checkout <prev-rev> -- examples/discord_bot_template/`).
