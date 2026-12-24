# Standard library API signatures

Generated from all `std/**/*.llir` modules by `python scripts/generate_llir_api_reference.py`.
Import the listed module before calling its functions. Call functions with `(Call name args...)` in `.llir` or `name(args...)` in `.llh`.
Coverage: **459** functions across **40** modules.


## `std/android/audio.llir`

```text
(Fn android_audio_handle_tag () -> Int
(Fn android_audio_ok () -> Int
(Fn android_audio_err_invalid_arg () -> Int
(Fn android_audio_err_permission () -> Int
(Fn android_audio_err_foreground () -> Int
(Fn android_audio_err_state () -> Int
(Fn android_audio_err_overflow () -> Int
(Fn android_audio_err_underrun () -> Int
(Fn android_audio_state_closed () -> Int
(Fn android_audio_state_open () -> Int
(Fn android_audio_state_running () -> Int
(Fn android_audio_state_stopped () -> Int
(Fn android_audio_is_valid_rate ((sample_rate Int)) -> Int
(Fn android_audio_is_valid_channels ((channels Int)) -> Int
(Fn android_audio_is_valid_frame_ms ((frame_ms Int)) -> Int
(Fn android_audio_frame_bytes ((sample_rate Int) (channels Int) (frame_ms Int)) -> Int
(Fn android_audio_can_start_capture ((has_perm Int) (in_foreground Int) (cur_state Int)) -> Int
```

## `std/android.llir`

```text
(Fn android_ev_create () -> Int
(Fn android_ev_start () -> Int
(Fn android_ev_resume () -> Int
(Fn android_ev_pause () -> Int
(Fn android_ev_stop () -> Int
(Fn android_ev_destroy () -> Int
(Fn android_ev_recreate () -> Int
(Fn android_ev_permission () -> Int
(Fn android_state_uninitialized () -> Int
(Fn android_state_created () -> Int
(Fn android_state_started () -> Int
(Fn android_state_resumed () -> Int
(Fn android_state_paused () -> Int
(Fn android_state_stopped () -> Int
(Fn android_state_destroyed () -> Int
(Fn android_perm_granted () -> Int
(Fn android_perm_denied () -> Int
(Fn android_perm_permanently_denied () -> Int
(Fn android_is_valid_event ((ev_kind Int)) -> Int
(Fn android_is_valid_perm_result ((perm_res Int)) -> Int
(Fn android_lifecycle_next_state ((cur_state Int) (ev_kind Int)) -> Int
(Fn android_encode_event ((ev_kind Int) (seq Int) (arg0 Int) (label Str)) -> Str
(Fn android_event_kind ((encoded Str)) -> Int
(Fn android_event_seq ((encoded Str)) -> Int
(Fn android_event_arg0 ((encoded Str)) -> Int
(Fn android_event_label ((encoded Str)) -> Str
(Fn android_net_max_datagram () -> Int
(Fn android_net_err_permission_denied () -> Int
(Fn android_net_err_invalid_arg () -> Int
(Fn android_net_err_timeout () -> Int
(Fn android_net_err_interface_lost () -> Int
(Fn android_net_err_cancelled () -> Int
(Fn android_net_err_replay () -> Int
(Fn android_net_is_valid_token ((tok Str)) -> Int
(Fn android_net_is_valid_peer_id ((peer_id Str)) -> Int
(Fn android_net_is_valid_room ((room Str)) -> Int
(Fn android_net_encode_frame ((room Str) (peer_id Str) (seq Int) (payload Str)) -> Str
(Fn android_net_frame_room ((framed Str)) -> Str
(Fn android_net_frame_peer ((framed Str)) -> Str
(Fn android_net_frame_seq ((framed Str)) -> Int
(Fn android_net_frame_payload ((framed Str)) -> Str
(Fn android_net_should_accept_frame ((expected_room Str) (last_seq Int) (framed Str)) -> Int
(Fn android_audio_fmt_i16 () -> Int
(Fn android_audio_sample_bytes () -> Int
(Fn android_audio_frame_duration_ms () -> Int
(Fn android_audio_queue_capacity () -> Int
(Fn android_audio_max_frame_bytes () -> Int
(Fn android_audio_err_perm () -> Int
(Fn android_audio_err_background () -> Int
(Fn android_audio_err_state () -> Int
(Fn android_audio_err_invalid () -> Int
(Fn android_audio_err_overflow () -> Int
(Fn android_audio_err_underrun () -> Int
(Fn android_audio_is_valid_config ((rate Int) (channels Int) (frame_ms Int)) -> Int
(Fn android_audio_frame_bytes ((rate Int) (channels Int) (frame_ms Int)) -> Int
(Fn android_ui_text () -> Int
(Fn android_ui_button () -> Int
(Fn android_ui_input () -> Int
(Fn android_ui_list_item () -> Int
(Fn android_ui_error () -> Int
(Fn android_ui_loading () -> Int
(Fn android_ui_encode_node ((node_id Int) (kind Int) (label Str) (enabled Int)) -> Str
(Fn android_saf_is_valid_uri ((uri Str)) -> Int
(Fn android_keystore_is_valid_key ((key Str)) -> Int
```

## `std/channel.llir`

```text
(Fn chan_new ((cap Int)) -> Result
(Fn chan_send ((ch Dyn) (val Dyn)) -> Result
(Fn chan_recv ((ch Dyn)) -> Result
(Fn chan_close ((ch Dyn)) -> Int
(Fn chan_drop ((ch Dyn)) -> Int
```

## `std/cli/args.llir`

```text
(Fn cli_has_flag_typed ((flag Str)) -> Int
(Fn cli_opt_or ((flag Str) (fallback Str)) -> Str
```

## `std/cli.llir`

```text
(Fn cli_has_flag (flag)
(Fn cli_arg_or (idx fallback)
(Fn cli_req_arg ((idx Int) (name Str)) -> Result
(Fn cli_flag_val ((flag Str)) -> Result
```

## `std/crypto.llir`

```text
(Fn crypto_sha256 ((data Str)) -> Str
(Fn crypto_hmac_sha256 ((key Str) (data Str)) -> Result
(Fn crypto_b64_enc ((data Str)) -> Result
(Fn crypto_b64_dec ((encoded Str)) -> Result
(Fn crypto_uuid_v4 () -> Result
(Fn crypto_ct_eq ((a Str) (b Str)) -> Int
```

## `std/db/migrate.llir`

```text
(Fn db_mig_init ((db_path Str)) -> Result
(Fn db_mig_apply ((db_path Str) (version Int) (name Str) (up_sql Str)) -> Result
(Fn db_mig_rollback ((db_path Str) (version Int) (target_version Int) (down_sql Str)) -> Result
(Fn db_page_bounds ((page Int) (page_size Int) (max_size Int)) -> Dyn
```

## `std/discord/framework.llir`

```text
(Fn bot_cmd_registry_new () -> Dyn
(Fn bot_cmd_valid_name ((name Str)) -> Int
(Fn bot_cmd_valid_opt_type ((opt_type Str)) -> Int
(Fn bot_cmd_register ((reg Dyn) (name Str) (desc Str) (opt_type Str) (perm Str)) -> Result
(Fn bot_cmd_diff ((remote_names Dyn) (local_reg Dyn)) -> Dyn
(Fn bot_policy_new ((intents Int) (allowed_guild Str) (default_mentions Int)) -> Dyn
(Fn bot_policy_allows_event ((policy Dyn) (event_name Str) (guild_id Str) (author_is_bot Int)) -> Int
(Fn bot_policy_allows_cmd ((required_perm Str) (is_admin Int)) -> Int
(Fn bot_rest_sched_new ((max_queue Int)) -> Dyn
(Fn bot_rest_enqueue ((sched Dyn) (idem_key Str) (method Str)) -> Result
(Fn bot_rest_record_429 ((sched Dyn) (now_ms Int) (retry_after_ms Int)) -> Int
(Fn bot_rest_can_send ((sched Dyn) (now_ms Int)) -> Int
(Fn bot_state_init ((db_path Str)) -> Result
(Fn bot_state_save_cursor ((db_path Str) (shard_id Int) (seq Int)) -> Result
(Fn bot_state_load_cursor ((db_path Str) (shard_id Int)) -> Int
(Fn bot_state_mark_event_once ((db_path Str) (event_id Str)) -> Result
```

## `std/discord.llir`

```text
(Fn discord_intent_guilds () -> Int
(Fn discord_intent_guild_members () -> Int
(Fn discord_intent_guild_messages () -> Int
(Fn discord_intent_direct_messages () -> Int
(Fn discord_intent_message_content () -> Int
(Fn discord_intents_default () -> Int
(Fn discord_intents_safe () -> Int
(Fn discord_intents_with_content () -> Int
(Fn discord_intents_all () -> Int
(Fn discord_ev_ready () -> Str
(Fn discord_ev_resumed () -> Str
(Fn discord_ev_message_create () -> Str
(Fn discord_ev_interaction_create () -> Str
(Fn discord_route_channel_messages ((channel_id Str)) -> Str
(Fn discord_route_message ((channel_id Str) (message_id Str)) -> Str
(Fn discord_route_app_commands ((app_id Str)) -> Str
(Fn discord_route_guild_commands ((app_id Str) (guild_id Str)) -> Str
(Fn discord_route_interaction_callback ((interaction_id Str) (token Str)) -> Str
(Fn discord_is_valid_snowflake ((id Str)) -> Int
(Fn discord_is_trusted_url ((url Str)) -> Int
(Fn discord_no_mentions () -> Dyn
(Fn discord_make_headers ((token Str)) -> Dyn
(Fn discord_client_with_base ((token Str) (base_url Str)) -> Dyn
(Fn discord_client_with_untrusted_base_for_tests ((token Str) (base_url Str)) -> Dyn
(Fn discord_client ((token Str)) -> Dyn
(Fn discord_headers ((client Dyn)) -> Dyn
(Fn discord_parse_retry_ms ((resp Str)) -> Int
(Fn discord_request ((client Dyn) (method Str) (path Str) (body_json Str)) -> Result
(Fn discord_get_me ((client Dyn)) -> Result
(Fn discord_get_channel ((client Dyn) (channel_id Str)) -> Result
(Fn discord_send_message ((client Dyn) (channel_id Str) (content Str)) -> Result
(Fn discord_send_message_with_mentions ((client Dyn) (channel_id Str) (content Str) (allowed_mentions Dyn)) -> Result
(Fn discord_reply_message ((client Dyn) (channel_id Str) (message_id Str) (content Str)) -> Result
(Fn discord_edit_message ((client Dyn) (channel_id Str) (message_id Str) (content Str)) -> Result
(Fn discord_delete_message ((client Dyn) (channel_id Str) (message_id Str)) -> Result
(Fn discord_send_embed ((client Dyn) (channel_id Str) (title Str) (description Str) (color Int)) -> Result
(Fn discord_embed_new ((title Str) (description Str) (color Int)) -> Dyn
(Fn discord_embed_add_field ((embed Dyn) (name Str) (value Str) (is_inline Int)) -> Dyn
(Fn discord_embed_set_footer ((embed Dyn) (text Str) (icon_url Str)) -> Dyn
(Fn discord_embed_set_thumbnail ((embed Dyn) (url Str)) -> Dyn
(Fn discord_embed_set_image ((embed Dyn) (url Str)) -> Dyn
(Fn discord_embed_set_author ((embed Dyn) (name Str) (url Str) (icon_url Str)) -> Dyn
(Fn discord_send_embed_obj ((client Dyn) (channel_id Str) (embed Dyn)) -> Result
(Fn discord_trigger_typing ((client Dyn) (channel_id Str)) -> Result
(Fn discord_add_reaction ((client Dyn) (channel_id Str) (message_id Str) (emoji Str)) -> Result
(Fn discord_remove_reaction ((client Dyn) (channel_id Str) (message_id Str) (emoji Str)) -> Result
(Fn discord_pin_message ((client Dyn) (channel_id Str) (message_id Str)) -> Result
(Fn discord_unpin_message ((client Dyn) (channel_id Str) (message_id Str)) -> Result
(Fn discord_list_messages ((client Dyn) (channel_id Str) (limit Int)) -> Result
(Fn discord_get_guild ((client Dyn) (guild_id Str)) -> Result
(Fn discord_get_member ((client Dyn) (guild_id Str) (user_id Str)) -> Result
(Fn discord_create_thread ((client Dyn) (channel_id Str) (message_id Str) (name Str) (auto_archive_min Int)) -> Result
(Fn discord_opt_string () -> Int
(Fn discord_opt_integer () -> Int
(Fn discord_opt_boolean () -> Int
(Fn discord_opt_user () -> Int
(Fn discord_opt_channel () -> Int
(Fn discord_opt_role () -> Int
(Fn discord_cmd_new ((cmd_name Str) (desc Str)) -> Dyn
(Fn discord_cmd_add_option ((cmd Dyn) (opt_name Str) (desc Str) (opt_kind Int) (req_flag Int)) -> Dyn
(Fn discord_sync_global_commands ((client Dyn) (app_id Str) (cmds Dyn)) -> Result
(Fn discord_sync_guild_commands ((client Dyn) (app_id Str) (guild_id Str) (cmds Dyn)) -> Result
(Fn discord_interaction_id ((raw_json Str)) -> Str
(Fn discord_interaction_token ((raw_json Str)) -> Str
(Fn discord_interaction_type ((raw_json Str)) -> Int
(Fn discord_is_chat_input ((raw_json Str)) -> Int
(Fn discord_is_button ((raw_json Str)) -> Int
(Fn discord_is_select_menu ((raw_json Str)) -> Int
(Fn discord_is_modal_submit ((raw_json Str)) -> Int
(Fn discord_interaction_command_name ((raw_json Str)) -> Str
(Fn discord_interaction_channel_id ((raw_json Str)) -> Str
(Fn discord_interaction_user_id ((raw_json Str)) -> Str
(Fn discord_interaction_option ((raw_json Str) (opt_name Str)) -> Str
(Fn discord_interaction_reply ((client Dyn) (inter_id Str) (token Str) (content Str) (ephemeral Int)) -> Result
(Fn discord_interaction_defer ((client Dyn) (inter_id Str) (token Str) (ephemeral Int)) -> Result
(Fn discord_interaction_followup ((client Dyn) (app_id Str) (token Str) (content Str) (ephemeral Int)) -> Result
(Fn discord_btn_primary () -> Int
(Fn discord_btn_secondary () -> Int
(Fn discord_btn_success () -> Int
(Fn discord_btn_danger () -> Int
(Fn discord_btn_link () -> Int
(Fn discord_button ((label Str) (cid_or_url Str) (btn_style Int) (disabled_flag Int)) -> Dyn
(Fn discord_select_option ((label Str) (opt_val Str) (desc Str)) -> Dyn
(Fn discord_string_select ((cid Str) (placeholder Str) (options_vec Dyn)) -> Dyn
(Fn discord_text_input ((cid Str) (label Str) (input_style Int) (placeholder Str) (req_flag Int)) -> Dyn
(Fn discord_action_row ((comps_vec Dyn)) -> Dyn
(Fn discord_send_components ((client Dyn) (channel_id Str) (content Str) (rows_vec Dyn)) -> Result
(Fn discord_component_custom_id ((raw_json Str)) -> Str
(Fn discord_component_value ((raw_json Str) (v_idx Int)) -> Str
(Fn discord_interaction_update ((client Dyn) (inter_id Str) (token Str) (content Str) (rows_vec Dyn)) -> Result
(Fn discord_interaction_send_modal ((client Dyn) (inter_id Str) (token Str) (cid Str) (title Str) (rows_vec Dyn)) -> Result
(Fn discord_await_component ((ws Int) (target_cid Str) (timeout_ms Int)) -> Result
(Fn discord_has_prefix ((content Str) (prefix Str)) -> Int
(Fn discord_parse_command_name ((content Str) (prefix Str)) -> Str
(Fn discord_parse_command_args ((content Str) (prefix Str)) -> Str
(Fn discord_cooldown_check ((cd_map Dyn) (cd_key Str) (cooldown_ms Int)) -> Int
(Fn discord_webhook_send ((webhook_url Str) (content Str) (username Str)) -> Result
(Fn discord_webhook_send_verified ((webhook_url Str) (content Str) (username Str)) -> Result
(Fn discord_gateway_connect ((url Str)) -> Result
(Fn discord_gateway_identify ((ws Int) (token Str) (intents Int)) -> Result
(Fn discord_gateway_resume ((ws Int) (token Str) (session_id Str) (seq Int)) -> Result
(Fn discord_gateway_heartbeat ((ws Int) (seq Int)) -> Result
(Fn discord_gateway_poll ((ws Int) (timeout_ms Int)) -> Result
(Fn discord_gateway_close ((ws Int)) -> Int
(Fn discord_event_op ((raw_json Str)) -> Int
(Fn discord_event_type ((raw_json Str)) -> Str
(Fn discord_event_seq ((raw_json Str)) -> Int
(Fn discord_hello_heartbeat_ms ((raw_json Str)) -> Int
(Fn discord_ready_session_id ((raw_json Str)) -> Str
(Fn discord_ready_resume_url ((raw_json Str)) -> Str
(Fn discord_message_content ((raw_json Str)) -> Str
(Fn discord_message_channel_id ((raw_json Str)) -> Str
(Fn discord_message_id ((raw_json Str)) -> Str
(Fn discord_message_author_bot ((raw_json Str)) -> Int
(Fn discord_get_gateway_bot ((client Dyn)) -> Result
(Fn discord_gateway_should_resume ((close_code Int)) -> Int
(Fn discord_gateway_close_is_terminal ((close_code Int)) -> Int
(Fn discord_gateway_backoff_ms ((attempt Int)) -> Int
(Fn discord_gateway_state_new ((token Str) (intents Int) (gateway_url Str)) -> Dyn
(Fn discord_gateway_last_event ((st Dyn)) -> Str
(Fn discord_gateway_serialize_session ((st Dyn)) -> Str
(Fn discord_gateway_restore_session ((st Dyn) (raw_json Str)) -> Result
(Fn discord_gateway_step_action ((st Dyn) (now_ms Int) (raw_frame Str)) -> Str
(Fn discord_gateway_step ((st Dyn) (now_ms Int) (raw_frame Str)) -> Dyn
(Fn discord_interaction_within_budget ((received_ms Int) (now_ms Int) (budget_ms Int)) -> Int
(Fn discord_interaction_permissions ((raw_json Str)) -> Int
(Fn discord_interaction_has_permission ((raw_json Str) (perm_bit Int)) -> Int
(Fn discord_component_is_authorized ((raw_json Str) (expected_user_id Str) (expected_custom_id Str)) -> Int
(Fn discord_cooldown_check_bounded ((cd_map Dyn) (cd_key Str) (cooldown_ms Int)) -> Int
```

## `std/env.llir`

```text
(Fn env_or (key fallback)
(Fn env_int_or (key fallback)
(Fn env_is_set (key)
```

## `std/ffi.llir`

```text
(Fn ffi_open ((path Str)) -> Result
(Fn ffi_sym ((lib Dyn) (name Str)) -> Result
(Fn ffi_call0 ((fn_handle Dyn)) -> Result
(Fn ffi_call1 ((fn_handle Dyn) (a1 Dyn)) -> Result
(Fn ffi_call2 ((fn_handle Dyn) (a1 Dyn) (a2 Dyn)) -> Result
(Fn ffi_close ((lib Dyn)) -> Int
```

## `std/fs.llir`

```text
(Fn fs_exists (path)
(Fn fs_read_or (path fallback)
(Fn fs_write_ok (path content)
(Fn fs_append_ok (path content)
(Fn fs_ensure_dir (path)
(Fn fs_read_res ((path Str)) -> Result
(Fn fs_write_res ((path Str) (content Str)) -> Result
```

## `std/http/sse.llir`

```text
(Fn sse_event ((event Str) (data Str)) -> Str
(Fn sse_data ((data Str)) -> Str
(Fn sse_retry ((ms Int)) -> Str
```

## `std/http.llir`

```text
(Fn http_method () -> Str
(Fn http_path () -> Str
(Fn http_body () -> Str
(Fn http_query ((name Str)) -> Str
(Fn http_header ((name Str)) -> Str
(Fn http_req_id () -> Str
(Fn http_resp_header ((name Str) (value Str)) -> Int
(Fn http_resp ((status Int) (ctype Str) (body Str)) -> Int
(Fn http_json_ok (body_json)
(Fn http_json_val ((status Int) (val Dyn)) -> Int
(Fn http_json_err (status msg)
(Fn http_text_ok (text)
(Fn http_bad_request ((msg Str)) -> Int
(Fn http_unauthorized ((msg Str)) -> Int
(Fn http_not_found (msg)
(Fn http_internal_err ((msg Str)) -> Int
(Fn http_body_json () -> Result
```

## `std/http_client.llir`

```text
(Fn http_get_body (url)
(Fn http_post_json (url body_json)
(Fn http_last_ok ()
```

## `std/json.llir`

```text
(Fn json_ok (data_json)
(Fn json_err (msg)
(Fn json_get_or (obj key fallback)
(Fn json_parse_res ((raw Str)) -> Result
(Fn json_get_res ((obj Str) (key Str)) -> Result
```

## `std/log.llir`

```text
(Fn log_json ((level Str) (event Str) (fields Dyn)) -> Int
(Fn log_info ((event Str) (msg Str)) -> Int
(Fn log_warn ((event Str) (msg Str)) -> Int
(Fn log_error ((event Str) (msg Str)) -> Int
```

## `std/metrics.llir`

```text
(Fn prom_help ((name Str) (kind Str) (help Str)) -> Str
(Fn prom_sample ((name Str) (value Int)) -> Str
(Fn prom_sample_label ((name Str) (label_k Str) (label_v Str) (value Int)) -> Str
```

## `std/net.llir`

```text
(Fn net_tcp_bind_listen ((sock Int) (port Int)) -> Result
(Fn net_tcp_accept ((server_fd Int)) -> Result
(Fn net_tcp_send ((fd Int) (data Str)) -> Result
(Fn net_close ((fd Int)) -> Int
```

## `std/path.llir`

```text
(Fn path_join ((a Str) (b Str)) -> Str
(Fn path_basename ((p Str)) -> Str
(Fn path_ext ((p Str)) -> Str
```

## `std/result.llir`

```text
(Fn res_ok_or ((res Result) fallback)
(Fn res_err_or ((res Result) fallback)
```

## `std/sqlite.llir`

```text
(Fn db_exec_ok (db_path sql_stmt)
(Fn db_query_rows (db_path sql_stmt)
(Fn db_exec_res ((db_path Str) (sql_stmt Str)) -> Result
(Fn db_query_res ((db_path Str) (sql_stmt Str)) -> Result
(Fn db_configure_pragmas ((db_path Str) (busy_ms Int) (enable_wal Int)) -> Result
(Fn db_health_check ((db_path Str)) -> Result
(Fn db_schema_version ((db_path Str)) -> Int
(Fn db_set_schema_version ((db_path Str) (version Int)) -> Result
(Fn db_valid_ident ((name Str)) -> Int
(Fn db_tx_begin ((db_path Str)) -> Result
(Fn db_tx_exec ((tx Int) (sql_stmt Str)) -> Result
(Fn db_tx_query ((tx Int) (sql_stmt Str)) -> Result
(Fn db_tx_commit ((tx Int)) -> Result
(Fn db_tx_rollback ((tx Int)) -> Result
(Fn db_savepoint ((tx Int) (name Str)) -> Result
(Fn db_release_savepoint ((tx Int) (name Str)) -> Result
(Fn db_rollback_to ((tx Int) (name Str)) -> Result
```

## `std/strings.llir`

```text
(Fn str_trim_prefix ((s Str) (prefix Str)) -> Str
(Fn str_trim_suffix ((s Str) (suffix Str)) -> Str
(Fn str_non_empty ((s Str) (name Str)) -> Result
```

## `std/sync.llir`

```text
(Fn sync_mutex_new () -> Dyn
(Fn sync_lock ((mu Dyn)) -> Int
(Fn sync_unlock ((mu Dyn)) -> Int
(Fn sync_mutex_drop ((mu Dyn)) -> Int
```

## `std/task.llir`

```text
(Fn task_wait_all () -> Int
```

## `std/test.llir`

```text
(Fn assert_true (cond msg)
(Fn assert_eq (actual expected msg)
(Fn assert_eq_str (actual expected msg)
```

## `std/ui/layout.llir`

```text
(Fn ui_rect ((x Int) (y Int) (w Int) (h Int)) -> Dyn
(Fn ui_clamp_size ((val Int) (min_v Int) (max_v Int)) -> Int
(Fn ui_pad ((rect Dyn) (top Int) (right Int) (bottom Int) (left Int)) -> Dyn
(Fn ui_flex_axis ((x Int) (y Int) (w Int) (h Int) (sizes Dyn) (gap Int) (is_row Int)) -> Dyn
(Fn ui_flex_row ((rect Dyn) (sizes Dyn) (gap Int)) -> Dyn
(Fn ui_flex_col ((rect Dyn) (sizes Dyn) (gap Int)) -> Dyn
(Fn ui_grid ((rect Dyn) (cols Int) (rows Int) (gap_x Int) (gap_y Int)) -> Dyn
(Fn ui_adaptive_cols ((avail_w Int) (min_card_w Int) (max_cols Int)) -> Int
(Fn ui_scroll_viewport ((rect Dyn) (content_h Int) (scroll_y Int)) -> Dyn
```

## `std/ui/state.llir`

```text
(Fn ui_store_new ((initial_val Str) (max_history Int)) -> Dyn
(Fn ui_store_get ((store Dyn)) -> Str
(Fn ui_store_set ((store Dyn) (next_val Str)) -> Int
(Fn ui_store_undo ((store Dyn)) -> Int
(Fn ui_store_redo ((store Dyn)) -> Int
(Fn ui_store_consume_dirty ((store Dyn)) -> Int
```

## `std/ui.llir`

```text
(Fn ui_hit ((mx Int) (my Int) (x Int) (y Int) (w Int) (h Int)) -> Int
(Fn ui_panel ((win Dyn) (x Int) (y Int) (w Int) (h Int) (r Int) (g Int) (b Int)) -> Int
(Fn ui_label ((win Dyn) (text Str) (x Int) (y Int) (r Int) (g Int) (b Int)) -> Int
(Fn ui_button ((win Dyn) (label Str) (x Int) (y Int) (w Int) (h Int) (prev_down Int)) -> Int
(Fn ui_checkbox ((win Dyn) (label Str) (x Int) (y Int) (checked Int) (prev_down Int)) -> Int
(Fn ui_progress ((win Dyn) (x Int) (y Int) (w Int) (h Int) (pct Int)) -> Int
(Fn ui_row_x ((base_x Int) (idx Int) (w Int) (gap Int)) -> Int
(Fn ui_col_y ((base_y Int) (idx Int) (h Int) (gap Int)) -> Int
(Fn ui_frame_pace ((ms Int)) -> Int
(Fn ui_atlas_text ((win Dyn) (text Str) (alphabet Str) (atlas Str) (x Int) (y Int) (scale Int) (r Int) (g Int) (b Int)) -> Int
(Fn ui_text_input ((win Dyn) (value Str) (focused Int) (x Int) (y Int) (w Int)) -> Str
(Fn ui_scroll_offset ((first Int) (steps Int) (count Int) (visible Int)) -> Int
(Fn ui_scroll_list ((win Dyn) (items Dyn) (first Int) (visible Int) (x Int) (y Int) (w Int)) -> Int
(Fn ui_shadow_panel ((win Dyn) (x Int) (y Int) (w Int) (h Int) (r Int) (g Int) (b Int)) -> Int
(Fn ui_gradient_v ((win Dyn) (x Int) (y Int) (w Int) (h Int) (r1 Int) (g1 Int) (b1 Int) (r2 Int) (g2 Int) (b2 Int) (steps Int)) -> Int
(Fn ui_theme_dark () -> Dyn
(Fn ui_theme_light () -> Dyn
(Fn ui_themed_clear ((win Dyn) (theme Dyn)) -> Int
(Fn ui_themed_card ((win Dyn) (theme Dyn) (x Int) (y Int) (w Int) (h Int)) -> Int
(Fn ui_themed_label ((win Dyn) (theme Dyn) (text Str) (x Int) (y Int)) -> Int
(Fn ui_themed_muted ((win Dyn) (theme Dyn) (text Str) (x Int) (y Int)) -> Int
(Fn ui_themed_button ((win Dyn) (theme Dyn) (label Str) (x Int) (y Int) (w Int) (h Int) (prev_down Int)) -> Int
(Fn ui_themed_progress ((win Dyn) (theme Dyn) (x Int) (y Int) (w Int) (h Int) (pct Int)) -> Int
(Fn ui_split_left_w ((total_w Int) (pct Int) (gap Int)) -> Int
(Fn ui_split_right_x ((x Int) (total_w Int) (pct Int) (gap Int)) -> Int
(Fn ui_split_right_w ((total_w Int) (pct Int) (gap Int)) -> Int
(Fn ui_center_x ((cx Int) (cw Int) (child_w Int)) -> Int
(Fn ui_lerp_i ((cur Int) (target Int) (num Int) (den Int)) -> Int
(Fn ui_badge ((win Dyn) (text Str) (x Int) (y Int) (r Int) (g Int) (b Int)) -> Int
(Fn ui_tabs ((win Dyn) (theme Dyn) (labels Dyn) (active Int) (x Int) (y Int) (tab_w Int) (h Int) (prev_down Int)) -> Int
(Fn ui_slider ((win Dyn) (theme Dyn) (value Int) (min_v Int) (max_v Int) (x Int) (y Int) (w Int)) -> Int
(Fn ui_virtual_window ((total_rows Int) (scroll_px Int) (row_h Int) (viewport_h Int) (overscan Int)) -> Dyn
(Fn ui_scale_dp ((px Int) (dpi_pct Int)) -> Int
(Fn ui_motion_step ((cur Int) (target Int) (reduced_motion Int) (num Int) (den Int)) -> Int
(Fn ui_chart_bar_h ((val Int) (max_val Int) (chart_h Int)) -> Int
```

## `std/ui_sdl3.llir`

```text
(Fn sdl_open ((title Str) (width Int) (height Int)) -> Result
(Fn sdl_poll_quit ((win Dyn)) -> Int
(Fn sdl_clear ((win Dyn) (r Int) (g Int) (b Int)) -> Int
(Fn sdl_rect ((win Dyn) (x Int) (y Int) (w Int) (h Int) (r Int) (g Int) (b Int)) -> Int
(Fn sdl_text ((win Dyn) (text Str) (x Int) (y Int) (r Int) (g Int) (b Int)) -> Int
(Fn sdl_set_vsync ((win Dyn) (mode Int)) -> Int
(Fn sdl_present ((win Dyn)) -> Int
(Fn sdl_mouse_x ((win Dyn)) -> Int
(Fn sdl_mouse_y ((win Dyn)) -> Int
(Fn sdl_mouse_down ((win Dyn)) -> Int
(Fn sdl_key_down ((win Dyn) (scancode Int)) -> Int
(Fn sdl_close ((win Dyn)) -> Int
(Fn sdl_edit ((win Dyn) (value Str) (limit Int)) -> Str
(Fn sdl_wheel ((win Dyn)) -> Int
```

## `std/web/cookie.llir`

```text
(Fn web_cookie_name_safe ((s Str)) -> Int
(Fn web_cookie_val_safe ((s Str)) -> Int
(Fn web_cookie_path_safe ((s Str)) -> Int
(Fn web_cookie_token_safe ((s Str) (allow_empty Int)) -> Int
(Fn web_cookie_get ((cookie_hdr Str) (target Str)) -> Str
(Fn web_cookie_build ((name Str) (val Str) (path Str) (max_age_sec Int) (http_only Int) (secure Int) (same_site Str)) -> Result
(Fn web_set_cookie ((name Str) (val Str) (path Str) (max_age_sec Int) (http_only Int) (secure Int) (same_site Str)) -> Result
```

## `std/web/form.llir`

```text
(Fn web_hex_val ((ch Str)) -> Int
(Fn web_url_decode ((raw Str)) -> Result
(Fn web_form_parse ((body Str) (ctype Str)) -> Result
(Fn web_form_required ((form Dyn) (field Str)) -> Result
(Fn web_form_str_len ((val Str) (field Str) (min_len Int) (max_len Int)) -> Result
(Fn web_form_int_range ((val Str) (field Str) (min_v Int) (max_v Int)) -> Result
(Fn web_form_choice ((val Str) (field Str) (allowed Dyn)) -> Result
```

## `std/web/html.llir`

```text
(Fn web_html_escape ((s Str)) -> Str
(Fn web_is_safe_token ((s Str)) -> Int
(Fn web_is_safe_attr_name ((name Str)) -> Int
(Fn web_attr ((name Str) (val Str)) -> Str
(Fn web_safe_url ((url Str)) -> Str
(Fn web_raw_html_trusted ((raw Str)) -> Str
(Fn web_text ((s Str)) -> Str
(Fn web_tag ((tag_name Str) (attrs_html Str) (inner_html Str)) -> Str
(Fn web_link ((href Str) (label Str)) -> Str
(Fn web_page ((title Str) (head_extra Str) (body_html Str)) -> Str
(Fn web_attrs ((attrs Dyn)) -> Str
(Fn web_el ((tag_name Str) (attrs Dyn) (text_body Str)) -> Str
(Fn web_el_children ((tag_name Str) (attrs Dyn) (children_html Str)) -> Str
(Fn web_is_htmx_request ((hx_header Str)) -> Int
(Fn web_htmx_fragment ((fragment_html Str)) -> Str
(Fn web_render_view ((is_htmx Int) (title Str) (head_extra Str) (body_html Str)) -> Str
```

## `std/web/http.llir`

```text
(Fn web_html_status ((status Int) (html Str)) -> Int
(Fn web_html_ok ((html Str)) -> Int
(Fn web_redirect ((location Str) (status Int)) -> Int
```

## `std/web/jobs.llir`

```text
(Fn web_jobs_init ((db_path Str)) -> Result
(Fn web_job_enqueue ((db_path Str) (idem_key Str) (kind Str) (payload Str) (max_attempts Int)) -> Result
(Fn web_job_claim ((db_path Str)) -> Result
(Fn web_job_complete_once ((db_path Str) (job_id Int) (effect_key Str) (result_note Str)) -> Result
(Fn web_job_fail ((db_path Str) (job_id Int) (err_msg Str)) -> Result
(Fn web_job_requeue_stale ((db_path Str) (stale_before_epoch Int)) -> Result
```

## `std/web/middleware.llir`

```text
(Fn web_rl_new ((max_req Int) (window_sec Int) (max_keys Int)) -> Dyn
(Fn web_rl_allow ((rl Dyn) (client_key Str) (now_sec Int)) -> Int
(Fn web_audit_json ((actor Str) (action Str) (resource Str) (status Int) (req_id Str)) -> Str
(Fn web_rbac_allow ((role Str) (perm Str)) -> Int
```

## `std/web/openapi.llir`

```text
(Fn web_api_validate_str ((field Str) (value Str) (min_len Int) (max_len Int) (required Int)) -> Result
(Fn web_api_validate_int_range ((field Str) (value Int) (min_v Int) (max_v Int)) -> Result
(Fn web_api_error_json ((code Int) (message Str)) -> Str
(Fn web_api_openapi_doc ((title Str) (version Str) (paths_json Str)) -> Str
```

## `std/web/security.llir`

```text
(Fn web_csrf_issue ((secret Str) (session_id Str)) -> Result
(Fn web_csrf_verify ((secret Str) (session_id Str) (token Str) (max_age_sec Int)) -> Result
(Fn web_csrf_verify_once ((secret Str) (session_id Str) (token Str) (max_age_sec Int) (spent_map Dyn)) -> Result
(Fn web_stage_security_headers () -> Int
```

## `std/web/session.llir`

```text
(Fn web_sess_init ((db_path Str)) -> Result
(Fn web_sess_login ((db_path Str) (user_id Str) (role Str) (ttl_sec Int)) -> Result
(Fn web_sess_get ((db_path Str) (sid Str)) -> Result
(Fn web_sess_rotate ((db_path Str) (old_sid Str) (ttl_sec Int)) -> Result
(Fn web_sess_logout ((db_path Str) (sid Str)) -> Result
(Fn web_sess_require_role ((db_path Str) (sid Str) (required_role Str)) -> Result
```

## `std/web/static.llir`

```text
(Fn web_static_mime ((rel_path Str)) -> Str
(Fn web_static_clean_path ((url_path Str) (prefix Str)) -> Result
(Fn web_static_resolve ((url_path Str) (prefix Str) (public_dir Str)) -> Result
```
