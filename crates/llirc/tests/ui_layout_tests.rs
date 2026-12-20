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
fn test_ui_layout_flex_grid_constraints_and_scroll() {
    let dir = temp_dir("llir_ui_layout");
    let src = r#"(Import "std/ui/layout.llir")

(Set root (Call ui_rect 0 0 800 600))
(Set inner (Call ui_pad root 10 20 10 20))
(Set clamped (Call ui_clamp_size 50 100 300))
(Set clamped_hi (Call ui_clamp_size 500 100 300))

;; Flex row: 200px fixed sidebar + -1 flex main + -2 flex detail, gap 10
(Set row_sizes (V))
(Push row_sizes 200)
(Push row_sizes -1)
(Push row_sizes -2)
(Set cols_r (Call ui_flex_row inner row_sizes 10))
(Set c0_w (Int (MGet (VGet cols_r 0) "w")))
(Set c1_w (Int (MGet (VGet cols_r 1) "w")))
(Set c2_w (Int (MGet (VGet cols_r 2) "w")))

;; Flex col: 60px header + -1 flex body, gap 8
(Set col_sizes (V))
(Push col_sizes 60)
(Push col_sizes -1)
(Set rows_r (Call ui_flex_col inner col_sizes 8))
(Set r1_y (Int (MGet (VGet rows_r 1) "y")))
(Set r1_h (Int (MGet (VGet rows_r 1) "h")))

;; Grid 2x2 inside 410x210 with gap 10 -> 200x100 cells
(Set gbox (Call ui_rect 0 0 410 210))
(Set cells (Call ui_grid gbox 2 2 10 10))
(Set g_cnt (VLen cells))
(Set g_last_x (Int (MGet (VGet cells 3) "x")))
(Set g_last_y (Int (MGet (VGet cells 3) "y")))

;; Adaptive cols & scroll viewport
(Set acols (Call ui_adaptive_cols 1000 260 6))
(Set vp (Call ui_scroll_viewport (Call ui_rect 0 0 400 200) 1000 9999))

(P (Cat
    (Str (MGet inner "w")) ":" (Str (MGet inner "h")) ":" (Str clamped) ":" (Str clamped_hi) "|"
    (Str c0_w) ":" (Str c1_w) ":" (Str c2_w) "|"
    (Str r1_y) ":" (Str r1_h) "|"
    (Str g_cnt) ":" (Str g_last_x) ":" (Str g_last_y) "|"
    (Str acols) ":" (Str (MGet vp "scroll_y")) ":" (Str (MGet vp "max_scroll")) ":" (Str (MGet vp "visible_ratio_pct"))))
"#;
    let path = dir.join("layout.llir");
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=none")
        .arg(&path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    assert!(
        out.status.success(),
        "layout test failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    // inner=(20,10,760,580) -> avail row=760-20-200=540 -> -1=180, -2=360
    // col: r0=60 at y=10, gap=8 -> r1 y=78, h=512
    assert_eq!(
        stdout,
        "760:580:100:300|200:180:360|78:512|4:210:110|3:800:800:20"
    );
    let _ = fs::remove_dir_all(&dir);
}
