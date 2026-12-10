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
        .env("M6_MAT_N", "192")
        .env("LLIR_GPU_MATMUL", "cpu")
        .env("LLIR_GPU_BENCH", "1")
        .output()
        .expect("run matrix_mul_simd");
    let mat_simd_stdout = String::from_utf8_lossy(&mat_simd_out.stdout);
    assert!(
        mat_simd_out.status.success(),
        "matrix_mul_simd failed: stdout={mat_simd_stdout}, stderr={}",
        String::from_utf8_lossy(&mat_simd_out.stderr)
    );
    assert!(
        mat_simd_stdout.contains("MATRIX_SIMD_OK n=192 sum="),
        "unexpected matrix_mul_simd stdout: {mat_simd_stdout}"
    );
    assert!(
        mat_simd_stdout.contains("[LLIR_MATMUL_BACKEND:cpu-tiled"),
        "matrix benchmark must report the backend used by the operation: {mat_simd_stdout}"
    );
    assert!(
        mat_simd_stdout.contains("cpu-tiled"),
        "forced CPU run must report its actual backend: {mat_simd_stdout}"
    );

    let auto_out = Command::new(&mat_simd_bin)
        .env("M6_MAT_N", "1024")
        .env("LLIR_GPU_MATMUL_MIN_OPS", "1073741824")
        .env("LLIR_GPU_BENCH", "1")
        .output()
        .expect("run automatic matrix backend");
    let auto_stdout = String::from_utf8_lossy(&auto_out.stdout);
    assert!(
        auto_out.status.success(),
        "automatic matrix run failed: {auto_stdout}"
    );
    assert!(
        auto_stdout.contains("[LLIR_MATMUL_BACKEND:"),
        "missing backend output: {auto_stdout}"
    );
    assert!(
        !auto_stdout.contains("reason=opencl-failed"),
        "available OpenCL GPU path failed: {auto_stdout}"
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

#[test]
fn test_pc_showcase_desktop_app_compiles_and_runs_headless() {
    let root = repo_root();
    let out_dir = PathBuf::from(format!("target/test_pc_showcase_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create showcase test dir");
    let abs_out = fs::canonicalize(&out_dir).expect("canonicalize showcase out_dir");

    let src_path = root.join("examples/pc_showcase.llir");
    let bin_path = abs_out.join(if cfg!(windows) {
        "pc_showcase.exe"
    } else {
        "pc_showcase"
    });
    compile_release(&src_path, &bin_path);

    let sdl_path = if cfg!(windows) {
        [
            "C:/msys64/ucrt64/bin/SDL3.dll",
            "C:/msys64/mingw64/bin/SDL3.dll",
            "C:/Program Files (x86)/Steam/SDL3.dll",
        ]
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .copied()
    } else {
        [
            "/usr/lib/x86_64-linux-gnu/libSDL3.so.0",
            "/usr/local/lib/libSDL3.so.0",
        ]
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .copied()
    };

    if let Some(sdl) = sdl_path {
        let run = Command::new(&bin_path)
            .env("LLIR_SDL3_PATH", sdl)
            .env("LLIR_SDL3_HIDDEN", "1")
            .env("LLIR_SDL3_MAX_FRAMES", "5")
            .output()
            .expect("run pc_showcase");
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            run.status.success(),
            "pc_showcase failed: stdout={stdout}, stderr={}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(
            stdout.contains("PC_SHOWCASE_OK frames=5"),
            "unexpected pc_showcase stdout: {stdout}"
        );
    }

    let _ = fs::remove_dir_all(&out_dir);
}
