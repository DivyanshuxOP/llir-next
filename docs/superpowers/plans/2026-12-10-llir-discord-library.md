# LLIR Discord Library Plan (`discord.py` Parity & Inspiration)

**Date:** 2026-12-10  
**References:** [`rapptz/discord.py`](https://github.com/rapptz/discord.py) (v2.x: `Client`, `Intents`, `Embed`, `app_commands`, `discord.ui`, `ext.commands`) & [`discordjs/discord.js`](https://github.com/discordjs/discord.js) (v14: `REST`/`Routes`, `@discordjs/builders`, `GatewayIntentBits`, `Events`, `ButtonStyle`, `MessageFlags`, type guards, collectors)  
**Current Baseline:** [`std/discord.llir`](../../../std/discord.llir), [`examples/discord_bot.llir`](../../../examples/discord_bot.llir), [`crates/llirc/tests/discord_tests.rs`](../../../crates/llirc/tests/discord_tests.rs)

## Goal

Evolve `std/discord.llir` from its current minimal REST + Gateway foundation into an idiomatic, `Result`-checked, low-overhead Discord bot and webhook library for LLIR—preserving LLIR's small native binary footprint, explicit `--cap=net` gating, and AI-friendly predictable APIs while adopting the strongest ergonomics from `discord.py`.

## Current Baseline (Already Implemented & Verified)

- **Client & REST v10:** `discord_client`, `discord_client_with_base`, `discord_request`, `discord_get_me`, `discord_get_channel`, `discord_send_message`, `discord_reply_message`, `discord_edit_message`, `discord_delete_message`, `discord_send_embed`, `discord_webhook_send`.
- **Gateway WebSocket:** `discord_gateway_connect`, `discord_gateway_identify`, `discord_gateway_heartbeat`, `discord_gateway_poll`, `discord_gateway_close`.
- **Event Parsing:** `discord_event_op`, `discord_event_type`, `discord_event_seq`, `discord_message_content`, `discord_message_channel_id`, `discord_message_id`, `discord_message_author_bot`.
- **Verification:** Local mock REST + RFC 6455 WebSocket Gateway E2E tests passing on Windows and Linux/WSL.

---

## Phased Roadmap

### Phase 1 — Intents, Gateway Events, `REST`/`Routes` & Rate-Limit Resilience
*Inspiration: `discord.Intents` (`discord.py`) + `GatewayIntentBits`, `Events`, `REST`/`Routes` (`discord.js` v14).*

1. **Intents & Canonical Event Constants**
   - `discord_intents_default()` (non-privileged guild/DM intents) and `discord_intents_all()`
   - `GatewayIntentBits`-style helpers: `discord_intent_guilds()`, `discord_intent_guild_messages()`, `discord_intent_message_content()`, `discord_intent_guild_members()`, `discord_intents_combine(vec_flags)`
   - Canonical event-name helpers (`discord_ev_ready()`, `discord_ev_message_create()`, `discord_ev_interaction_create()`) to avoid string typos
2. **`REST` & `Routes` Separation (`discord.js` v14 pattern)**
   - Dedicated `discord_route_*` helpers (`discord_route_app_commands`, `discord_route_guild_commands`, `discord_route_channel_messages`, `discord_route_interaction_callback`) so standalone CLI scripts (e.g., `deploy_commands.llir`) can deploy slash commands via REST without opening a Gateway socket.
3. **Managed Gateway Session State**
   - Store `session_id`, `resume_gateway_url`, `seq`, `heartbeat_interval_ms`, `last_heartbeat_ms`, and `ack_pending` in a `Map` (`discord_session_new`).
   - Handle `op=10` (`Hello`), timed `op=1` (`Heartbeat`), `op=11` (`Heartbeat ACK`), `op=7` (`Reconnect`), and `op=9` (`Invalid Session`).
   - Implement `discord_gateway_resume(ws, token, session_id, seq)` (`op=6`) with exponential backoff on disconnect.
3. **REST Rate-Limit Handling**
   - Respect HTTP `429 Too Many Requests` (`retry_after` JSON field) in `discord_request` with bounded retry/sleep (`Sleep`) and clear `Fail` on exhaustion.

**Exit Gate:** Mock Gateway test covering `Hello -> Identify -> Ready (session_id) -> Disconnect -> Resume (op=6)` and `429` retry-after handling on Windows + WSL.

---

### Phase 2 — Rich Embed Builder & Extended REST Endpoints
*Inspiration: `discord.Embed`, `TextChannel`, `Message`, `Member`, `Guild` methods.*

1. **Composable `Embed` Builder**
   - `discord_embed_new(title, description, color)` -> `Dyn` map
   - `discord_embed_add_field(embed, name, value, inline)`
   - `discord_embed_set_footer(embed, text, icon_url)`
   - `discord_embed_set_thumbnail(embed, url)` / `discord_embed_set_image(embed, url)`
   - `discord_embed_set_author(embed, name, url, icon_url)`
   - `discord_send_embed_obj(client, channel_id, embed)`
2. **Extended REST Operations**
   - Reactions: `discord_add_reaction`, `discord_remove_reaction`
   - Threads & Typing: `discord_trigger_typing`, `discord_create_thread`
   - Channel/Guild/Member lookups: `discord_get_guild`, `discord_get_member`, `discord_list_messages`
   - Message management: `discord_pin_message`, `discord_unpin_message`, `discord_bulk_delete_messages`

**Exit Gate:** Unit + mock REST tests verifying serialized embed JSON payloads, reaction URL encoding, and `Result` error propagation.

---

### Phase 3 — Application Commands (`app_commands` / `SlashCommandBuilder`)
*Inspiration: `discord.app_commands.CommandTree` (`discord.py`) + `SlashCommandBuilder`, `MessageFlags`, and interaction type guards (`discord.js` v14).*

1. **Command Builder & Sync**
   - `discord_cmd_new(name, description)` -> command `Dyn` map (`SlashCommandBuilder` pattern)
   - `discord_cmd_add_option(cmd, name, description, opt_type, required)` (`STRING=3`, `INTEGER=4`, `BOOLEAN=5`, `USER=6`, `CHANNEL=7`, `ROLE=8`)
   - `discord_sync_global_commands(client, app_id, cmds_vec)` (`PUT` via `discord_route_app_commands`)
   - `discord_sync_guild_commands(client, app_id, guild_id, cmds_vec)` (`PUT` via `discord_route_guild_commands`)
2. **Interaction Type Guards & Responses**
   - Type guards (`discord.js` pattern): `discord_is_chat_input(raw_json)`, `discord_is_button(raw_json)`, `discord_is_select_menu(raw_json)`, `discord_is_modal_submit(raw_json)`
   - `discord_interaction_id(raw_json)`, `discord_interaction_token(raw_json)`, `discord_interaction_type(raw_json)`
   - `discord_interaction_command_name(raw_json)`, `discord_interaction_option(raw_json, name)`
   - `discord_interaction_user_id(raw_json)`, `discord_interaction_channel_id(raw_json)`
   - `discord_interaction_reply(client, id, token, content, ephemeral)` (`POST /interactions/{id}/{token}/callback`, type `4`, `MessageFlags.Ephemeral = 64` when ephemeral)
   - `discord_interaction_defer(client, id, token, ephemeral)` (type `5`)
   - `discord_interaction_followup(client, app_id, token, content)` (`POST /webhooks/{app_id}/{token}`)

**Exit Gate:** Mock Gateway + REST test exercising `INTERACTION_CREATE` -> `discord_interaction_option` -> `discord_interaction_reply` (including ephemeral flag).

---

### Phase 4 — Interactive Components & Collectors (`discord.ui` & `ActionRowBuilder`/`ButtonBuilder`)
*Inspiration: `discord.ui.View` (`discord.py`) + `ActionRowBuilder`, `ButtonBuilder`, `StringSelectMenuBuilder`, `ButtonStyle`, and component collectors (`discord.js` v14).*

1. **Component Builders**
   - `discord_button(label, custom_id, style, disabled)` (`ButtonStyle` constants: `Primary=1`, `Secondary=2`, `Success=3`, `Danger=4`, `Link=5`)
   - `discord_select_option(label, value, description)` & `discord_string_select(custom_id, placeholder, options_vec)`
   - `discord_action_row(components_vec)`
   - `discord_send_components(client, channel_id, content, rows_vec)`
2. **Component & Modal Interaction Helpers + Bounded Collectors**
   - `discord_component_custom_id(raw_json)`
   - `discord_component_values(raw_json)` (for select menus)
   - `discord_interaction_update(client, id, token, content, rows_vec)` (callback type `7`)
   - `discord_interaction_send_modal(client, id, token, custom_id, title, inputs_vec)` (callback type `9`)
   - `discord_await_component(ws, custom_id, timeout_ms)` (scoped collector pattern with timeout, avoiding long-lived closure state)

**Exit Gate:** Mock test verifying component payload serialization and button/select `INTERACTION_CREATE` handling.

---

### Phase 5 — Prefix Command Helpers (`ext.commands` Parity)
*Inspiration: `discord.ext.commands.Bot`.*

1. **Command Parsing**
   - `discord_parse_command(content, prefix)` -> map `{"matched": 1|0, "name": "...", "args": [...]}`
   - `discord_has_prefix(content, prefix)`
   - Simple cooldown map helper (`discord_cooldown_check(map, key, cooldown_ms)`) using LLIR monotonic time.

**Exit Gate:** Unit tests covering prefix matching, argument splitting, quoted/empty inputs, and cooldown enforcement.

---

## Explicit Non-Goals (Deferred)

- **Voice / Audio (`VoiceClient`, RTP/UDP, Opus, Dave/libsodium):** Deferred until a dedicated audio/UDP media milestone.
- **Auto-Sharding (`AutoShardedClient`):** Single-shard Gateway covers small/medium bots cleanly; multi-shard orchestration can layer on top of `std/task.llir` later.
- **Full In-Memory Entity Cache:** Keep LLIR bots low-memory by default (`< 5 MiB` RSS) using on-demand REST fetches or opt-in user `Map` caches rather than caching every guild/member/message automatically.

---

## Memory Efficiency & Runtime Budget Architecture

To keep long-running LLIR Discord bots orders of magnitude leaner than Node.js (`discord.js`) or Python (`discord.py`) bots:

1. **Lazy JSON Field Extraction (`JGet` over `JDec`)**:
   - Event helpers (`discord_event_op`, `discord_event_type`, `discord_message_content`, `discord_interaction_option`, etc.) extract fields directly from raw JSON strings via `JGet` without allocating full `LlirDynMap`/`LlirDynVec` object trees per Gateway frame.
2. **Loop-Arena-Friendly Bot Loops**:
   - Keep per-event variables scoped inside the `While` loop and pass primitive/string values (`session_id`, `seq`, `ws`) rather than mutating escaping `Dyn` maps inside the hot loop, allowing LLIR's M6.2 `llir_req_arena_reset()` to reclaim per-event scratch/JSON allocations every iteration.
3. **Zero Unbounded Caching**:
   - No automatic guild/member/message/emoji caches. When an app needs caching (e.g., cooldowns or prefix state), provide bounded helpers (evicting stale entries or capping entry count).
4. **Bounded Retry & Backoff**:
   - `discord_request` caps `429 Too Many Requests` retries (e.g., max 2 retries, clamped `retry_after` sleep) so a rate-limit storm cannot hang or blow up memory.
5. **Target Runtime Footprint**:
   - Target `< 5 MiB` peak RSS for idle/steady-state Gateway + REST bots, verified via `benchmark_m6`-style RSS checks and ASan leak tests.
