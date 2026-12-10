use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn compile_release(src: &PathBuf, out_bin: &PathBuf) {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let status = Command::new(llirc)
        .arg(src)
        .arg("--cap=all")
        .arg("-o")
        .arg(out_bin)
        .status()
        .expect("run llirc");
    assert!(status.success(), "llirc failed compiling {}", src.display());
}

#[test]
fn test_m6_json_and_matrix_benchmarks_compile_and_verify() {
    let root = repo_root();
    let out_dir = PathBuf::from(format!("target/test_m6_bench_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create temp test dir");
    let abs_out = fs::canonicalize(&out_dir).expect("canonicalize out_dir");

    let ext = if cfg!(windows) { ".exe" } else { "" };

    let json_src = root.join("benchmarks/m6/json_parse.llir");
    let json_bin = abs_out.join(format!("json_parse{ext}"));
    compile_release(&json_src, &json_bin);

    let json_out = Command::new(&json_bin)
        .env("M6_JSON_ITERS", "50")
        .output()
        .expect("run json_parse");
    let json_stdout = String::from_utf8_lossy(&json_out.stdout);
    assert!(
        json_out.status.success(),
        "json_parse failed: stdout={json_stdout}, stderr={}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    assert!(
        json_stdout.contains("JSON_OK iters=50 checksum="),
        "unexpected json_parse stdout: {json_stdout}"
    );

    let mat_src = root.join("benchmarks/m6/matrix_mul.llir");
    let mat_bin = abs_out.join(format!("matrix_mul{ext}"));
    compile_release(&mat_src, &mat_bin);

    let mat_out = Command::new(&mat_bin)
        .env("M6_MAT_N", "16")
        .output()
        .expect("run matrix_mul");
    let mat_stdout = String::from_utf8_lossy(&mat_out.stdout);
    assert!(
        mat_out.status.success(),
        "matrix_mul failed: stdout={mat_stdout}, stderr={}",
        String::from_utf8_lossy(&mat_out.stderr)
    );
    assert!(
        mat_stdout.contains("MATRIX_OK n=16 sum="),
        "unexpected matrix_mul stdout: {mat_stdout}"
    );

    let mat_simd_src = root.join("benchmarks/m6/matrix_mul_simd.llir");
    let mat_simd_bin = abs_out.join(format!("matrix_mul_simd{ext}"));
    compile_release(&mat_simd_src, &mat_simd_bin);

    let mat_simd_out = Command::new(&mat_simd_bin)
        .env("M6_MAT_N", "16")
        .output()
        .expect("run matrix_mul_simd");
    let mat_simd_stdout = String::from_utf8_lossy(&mat_simd_out.stdout);
    assert!(
        mat_simd_out.status.success(),
        "matrix_mul_simd failed: stdout={mat_simd_stdout}, stderr={}",
        String::from_utf8_lossy(&mat_simd_out.stderr)
    );
    assert!(
        mat_simd_stdout.contains("MATRIX_SIMD_OK n=16 sum="),
        "unexpected matrix_mul_simd stdout: {mat_simd_stdout}"
    );

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_m6_ui_shadow_panel_and_gradient_compile() {
    let out_dir = PathBuf::from(format!("target/test_m6_ui_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create temp ui test dir");
    let abs_out = fs::canonicalize(&out_dir).expect("canonicalize ui out_dir");

    let src_path = abs_out.join("ui_m6.llir");
    let bin_path = abs_out.join(if cfg!(windows) { "ui_m6.exe" } else { "ui_m6" });
    fs::write(
        &src_path,
        r#"(Import "std/ui.llir")
(Fn draw ((win Dyn)) -> Int
    (Call ui_shadow_panel win 10 10 200 120 30 40 55)
    (Call ui_gradient_v win 12 12 196 32 40 80 140 20 40 80 8)
    (Ret 0))
(P "UI_M6_COMPILED\n")
(Ret 0)
"#,
    )
    .expect("write ui_m6.llir");

    compile_release(&src_path, &bin_path);
    let out = Command::new(&bin_path).output().expect("run ui_m6");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("UI_M6_COMPILED"));
    let _ = fs::remove_dir_all(&out_dir);
}
