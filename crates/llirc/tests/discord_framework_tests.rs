use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn llirc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_llirc"))
}

fn temp_dir(prefix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), stamp));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_bot02_03_04_05_offline_discord_framework() {
    let dir = temp_dir("llir_bot_fw");
    let src = r#"(Import "std/discord/framework.llir")

;; BOT02: Registry validation + diff preview
(Set reg (Call bot_cmd_registry_new))
(Set c1 (IsOk (Call bot_cmd_register reg "ping" "Health check" "none" "public")))
(Set c2 (IsOk (Call bot_cmd_register reg "ban" "Ban user" "string" "admin")))
(Set dup_rej (== (IsOk (Call bot_cmd_register reg "ping" "Dup" "none" "public")) 0))
(Set bad_opt (== (IsOk (Call bot_cmd_register reg "x" "Bad" "object" "public")) 0))
(Set remote (V))
(Push remote "ping")
(Push remote "legacy")
(Set cmd_diff (Call bot_cmd_diff remote reg))
(Set diff_ok (And (And (== (VLen (MGet cmd_diff "add")) 1) (== (VLen (MGet cmd_diff "remove")) 1)) (== (VLen (MGet cmd_diff "keep")) 1)))

;; BOT03: Least-intents routing & authorization
(Set pol (Call bot_policy_new 513 "g-1" 0))
(Set ev_ok (Call bot_policy_allows_event pol "MESSAGE_CREATE" "g-1" 0))
(Set ev_bot (== (Call bot_policy_allows_event pol "MESSAGE_CREATE" "g-1" 1) 0))
(Set ev_guild (== (Call bot_policy_allows_event pol "MESSAGE_CREATE" "g-2" 0) 0))
(Set cmd_deny (== (Call bot_policy_allows_cmd "admin" 0) 0))
(Set cmd_ok (Call bot_policy_allows_cmd "admin" 1))

;; BOT04: Bounded REST scheduler + duplicate write protection + 429 retry
(Set sched (Call bot_rest_sched_new 2))
(Set e1 (IsOk (Call bot_rest_enqueue sched "k1" "POST")))
(Set e_dup (== (IsOk (Call bot_rest_enqueue sched "k1" "POST")) 0))
(Set e2 (IsOk (Call bot_rest_enqueue sched "k2" "POST")))
(Set e_full (== (IsOk (Call bot_rest_enqueue sched "k3" "POST")) 0))
(Set dl (Call bot_rest_record_429 sched 1000 500))
(Set blocked (== (Call bot_rest_can_send sched 1200) 0))
(Set ready (Call bot_rest_can_send sched 1500))

;; BOT05: Minimal durable SQLite cursor + idempotency
(Set db "bot_state.db")
(Set init_r (Call bot_state_init db))
(Set save_r (Call bot_state_save_cursor db 0 42))
(Set cur (Call bot_state_load_cursor db 0))
(Set m1 (Int (ResultValue (Call bot_state_mark_event_once db "evt-1"))))
(Set m2 (Int (ResultValue (Call bot_state_mark_event_once db "evt-1"))))

(P (Cat
    (Str c1) ":" (Str c2) ":" (Str dup_rej) ":" (Str bad_opt) ":" (Str diff_ok) "|"
    (Str ev_ok) ":" (Str ev_bot) ":" (Str ev_guild) ":" (Str cmd_deny) ":" (Str cmd_ok) "|"
    (Str e1) ":" (Str e_dup) ":" (Str e2) ":" (Str e_full) ":" (Str blocked) ":" (Str ready) "|"
    (Str cur) ":" (Str m1) ":" (Str m2)))
"#;
    let path = dir.join("bot_fw.llir");
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=sqlite")
        .arg(&path)
        .env("LLIR_FS_ROOT", &dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    assert!(
        out.status.success(),
        "bot_fw failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert_eq!(stdout, "1:1:1:1:1|1:1:1:1:1|1:1:1:1:1:1|42:1:0");
    let _ = fs::remove_dir_all(&dir);
}
