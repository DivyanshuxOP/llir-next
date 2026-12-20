use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn llirc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_llirc"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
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

fn run_llir(dir: &std::path::Path, name: &str, src: &str, caps: &str) -> (bool, String, String) {
    let path = dir.join(name);
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .current_dir(repo_root())
        .arg("run")
        .arg(format!("--cap={}", caps))
        .arg(&path)
        .env("LLIR_FS_ROOT", dir)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().to_string(),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    )
}

#[test]
fn test_web03_components_and_htmx_parity() {
    let dir = temp_dir("llir_web03");
    let src = r#"(Import "std/web/html.llir")
(Set attrs (M))
(MSet attrs "class" "card\" x=\"1")
(MSet attrs "onclick" "alert(1)")
(Set frag (Call web_el "div" attrs "<script>xss</script>"))
(Set trusted (Call web_raw_html_trusted "<b>trusted</b>"))
(Set htmx_out (Call web_render_view 1 "Title" "" frag))
(Set full_out (Call web_render_view 0 "Title" "" frag))
(Set has_full_frag (== (>= (Idx full_out htmx_out) 0) 1))
(Set escaped_ok (== (Idx frag "<script>") -1))
(Set onclick_stripped (== (Idx frag "onclick") -1))
(Set trusted_ok (== (EqS trusted "<b>trusted</b>") 1))
(Set hx_true (Call web_is_htmx_request " true "))
(Set hx_false (Call web_is_htmx_request "false"))
(P (Cat (Str has_full_frag) ":" (Str escaped_ok) ":" (Str onclick_stripped) ":" (Str trusted_ok) ":" (Str hx_true) ":" (Str hx_false)))
"#;
    let (ok, stdout, stderr) = run_llir(&dir, "web03.llir", src, "none");
    assert!(ok, "web03 failed.\nstdout: {}\nstderr: {}", stdout, stderr);
    assert_eq!(stdout, "1:1:1:1:1:0");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_web04_session_lifecycle_and_authz() {
    let dir = temp_dir("llir_web04");
    let src = r#"(Import "std/web/session.llir")
(Import "std/web/security.llir")
(Set db "sess.db")
(Set init_r (Call web_sess_init db))
(Set login_r (Call web_sess_login db "u-1" "member" 3600))
(Set sid (Str (ResultValue login_r)))
(Set get_ok (IsOk (Call web_sess_get db sid)))
(Set admin_denied (== (IsOk (Call web_sess_require_role db sid "admin")) 0))
(Set member_ok (IsOk (Call web_sess_require_role db sid "member")))
(Set rot_r (Call web_sess_rotate db sid 3600))
(Set new_sid (Str (ResultValue rot_r)))
(Set old_gone (== (IsOk (Call web_sess_get db sid)) 0))
(Set new_ok (IsOk (Call web_sess_get db new_sid)))
(Set tok_r (Call web_csrf_issue "secret-key" new_sid))
(Set tok (Str (ResultValue tok_r)))
(Set csrf_ok (IsOk (Call web_csrf_verify "secret-key" new_sid tok 60)))
(Set csrf_bad_sid (== (IsOk (Call web_csrf_verify "secret-key" "other" tok 60)) 0))
(Set out_r (Call web_sess_logout db new_sid))
(Set after_logout_gone (== (IsOk (Call web_sess_get db new_sid)) 0))
(P (Cat (Str get_ok) ":" (Str admin_denied) ":" (Str member_ok) ":" (Str old_gone) ":" (Str new_ok) ":" (Str csrf_ok) ":" (Str csrf_bad_sid) ":" (Str after_logout_gone)))
"#;
    let (ok, stdout, stderr) = run_llir(&dir, "web04.llir", src, "sqlite,net");
    assert!(ok, "web04 failed.\nstdout: {}\nstderr: {}", stdout, stderr);
    assert_eq!(stdout, "1:1:1:1:1:1:1:1");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_web05_openapi_and_validation() {
    let dir = temp_dir("llir_web05");
    let src = r#"(Import "std/web/openapi.llir")
(Set v_req (== (IsOk (Call web_api_validate_str "title" "" 1 50 1)) 0))
(Set v_short (== (IsOk (Call web_api_validate_str "title" "a" 3 50 1)) 0))
(Set v_ok (IsOk (Call web_api_validate_str "title" "hello" 3 50 1)))
(Set v_rng_bad (== (IsOk (Call web_api_validate_int_range "limit" 500 1 100)) 0))
(Set v_rng_ok (IsOk (Call web_api_validate_int_range "limit" 25 1 100)))
(Set err_j (Call web_api_error_json 400 "title is required"))
(Set api_doc (Call web_api_openapi_doc "LLIR API" "1.0.0" "{}"))
(Set parsed (JDec api_doc))
(Set ver (Str (MGet parsed "openapi")))
(Set has_schema (== (>= (Idx api_doc "ValidationError") 0) 1))
(Set has_err_code (== (Int (MGet (JDec err_j) "status")) 400))
(P (Cat (Str v_req) ":" (Str v_short) ":" (Str v_ok) ":" (Str v_rng_bad) ":" (Str v_rng_ok) ":" ver ":" (Str has_schema) ":" (Str has_err_code)))
"#;
    let (ok, stdout, stderr) = run_llir(&dir, "web05.llir", src, "none");
    assert!(ok, "web05 failed.\nstdout: {}\nstderr: {}", stdout, stderr);
    assert_eq!(stdout, "1:1:1:1:1:3.1.0:1:1");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_web06_durable_idempotent_jobs() {
    let dir = temp_dir("llir_web06");
    let src = r#"(Import "std/web/jobs.llir")
(Set db "jobs.db")
(Set init_r (Call web_jobs_init db))
(Set j1 (Int (ResultValue (Call web_job_enqueue db "idem-abc" "send_email" "{}" 2))))
(Set j2 (Int (ResultValue (Call web_job_enqueue db "idem-abc" "send_email" "{}" 2))))
(Set same_id (== j1 j2))
(Set claim1 (Call web_job_claim db))
(Set c1_ok (IsOk claim1))
(Set f1 (Str (ResultValue (Call web_job_fail db j1 "transient"))))
(Set claim2 (Call web_job_claim db))
(Set c2_ok (IsOk claim2))
(Set eff1 (Int (ResultValue (Call web_job_complete_once db j1 "eff-abc" "sent"))))
(Set eff2 (Int (ResultValue (Call web_job_complete_once db j1 "eff-abc" "duplicate-replay"))))
(Set j3 (Int (ResultValue (Call web_job_enqueue db "idem-dead" "fail_job" "{}" 1))))
(Set c3 (Call web_job_claim db))
(Set f3 (Str (ResultValue (Call web_job_fail db j3 "fatal"))))
(Set j4 (Int (ResultValue (Call web_job_enqueue db "idem-crash" "crash_job" "{}" 2))))
(Set c4 (Call web_job_claim db))
(Set rq (Int (ResultValue (Call web_job_requeue_stale db (+ (Epoch) 1)))))
(Set c4_after (IsOk (Call web_job_claim db)))
(P (Cat (Str same_id) ":" (Str c1_ok) ":" f1 ":" (Str c2_ok) ":" (Str eff1) ":" (Str eff2) ":" f3 ":" (Str rq) ":" (Str c4_after)))
"#;
    let (ok, stdout, stderr) = run_llir(&dir, "web06.llir", src, "sqlite");
    assert!(ok, "web06 failed.\nstdout: {}\nstderr: {}", stdout, stderr);
    assert_eq!(stdout, "1:1:pending:1:1:0:dead:1:1");
    let _ = fs::remove_dir_all(&dir);
}
