use llir_syntax::parser::parse;
use llirc::codegen::{Capabilities, Compiler};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_m4_sdl3_capability_and_unused_result_checks() {
    let cases = [
        r#"(Fn s_open () -> Result (Set w (Try (SdlOpen "t" 320 240))) (Ret (Ok 0)))"#,
        r#"(Fn s_loop () -> Result (Set w (Try (SdlOpen "t" 320 240))) (SdlSetVsync w 0) (If (== (SdlPollQuit w) 0) (Do (SdlClear w 0 0 0) (SdlRect w 0 0 10 10 255 0 0) (SdlText w "hi" 10 10 255 255 255) (SdlPresent w))) (Set mx (SdlMouseX w)) (Set my (SdlMouseY w)) (Set md (SdlMouseDown w)) (Set kd (SdlKeyDown w 41)) (SdlClose w) (Ret (Ok 0)))"#,
    ];

    let none_cap = Capabilities::none();
    let ffi_cap = Capabilities::parse("ffi").expect("parse ffi");
    for src in cases {
        let prog = parse(src).expect("parse sdl3 case");
        let err = Compiler::emit_native_c_with_caps(&prog, None, none_cap.clone())
            .expect_err("SDL3 op must be rejected under --cap=none");
        assert!(
            format!("{}", err).contains("Capability 'ffi' is disabled by --cap"),
            "unexpected cap error: {err}"
        );
        Compiler::emit_native_c_with_caps(&prog, None, ffi_cap.clone())
            .expect("SDL3 op must compile under --cap=ffi");
    }

    let unused = parse(r#"(Fn u () -> Result (SdlOpen "t" 320 240) (Ret (Ok 0)))"#).unwrap();
    let err = Compiler::emit_native_c(&unused).expect_err("unused SdlOpen Result must fail");
    assert!(format!("{}", err).contains("Unused Result value"));
}

#[test]
fn test_m4_prototype_candidates_compile_and_probe_cleanly() {
    let dir = PathBuf::from(format!("target/test_m4_gate_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");

    let cand_a = repo_root.join("benchmarks/desktop_m4/candidate_a_native.llir");
    let cand_b = repo_root.join("benchmarks/desktop_m4/candidate_b_sdl3.llir");

    let exe_a = dir.join(if cfg!(windows) {
        "candidate_a.exe"
    } else {
        "candidate_a"
    });
    let exe_b = dir.join(if cfg!(windows) {
        "candidate_b.exe"
    } else {
        "candidate_b"
    });

    let build_a = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            cand_a.to_str().unwrap(),
            "--gui",
            "-o",
            exe_a.to_str().unwrap(),
        ])
        .output()
        .expect("compile candidate A");
    assert!(
        build_a.status.success(),
        "Candidate A build failed: {}",
        String::from_utf8_lossy(&build_a.stderr)
    );
    assert!(exe_a.exists(), "Candidate A binary missing");

    let build_b = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            cand_b.to_str().unwrap(),
            "--cap=ffi",
            "-o",
            exe_b.to_str().unwrap(),
        ])
        .output()
        .expect("compile candidate B");
    assert!(
        build_b.status.success(),
        "Candidate B build failed: {}",
        String::from_utf8_lossy(&build_b.stderr)
    );
    assert!(exe_b.exists(), "Candidate B binary missing");

    let run_b = Command::new(&exe_b)
        .env("LLIR_SDL3_PATH", "nonexistent_sdl3_probe_99999.dll")
        .output()
        .expect("run candidate B probe");
    let stdout_b = String::from_utf8_lossy(&run_b.stdout);
    assert!(
        run_b.status.success(),
        "Candidate B probe crashed: {stdout_b}"
    );
    assert!(
        stdout_b.contains("SDL3_UNAVAILABLE:"),
        "expected fail-closed SDL3_UNAVAILABLE, got: {stdout_b}"
    );

    let c_b = dir.join("candidate_b.c");
    let asan_b = dir.join(if cfg!(windows) {
        "candidate_b_asan.exe"
    } else {
        "candidate_b_asan"
    });
    let emit_b = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            cand_b.to_str().unwrap(),
            "--cap=ffi",
            "-c",
            "-o",
            c_b.to_str().unwrap(),
        ])
        .output()
        .expect("emit standalone C for candidate B");
    assert!(
        emit_b.status.success(),
        "llirc -c failed: {}",
        String::from_utf8_lossy(&emit_b.stderr)
    );

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        c_b.to_str().unwrap(),
        "-o",
        asan_b.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let cc = cmd.output().expect("compile candidate B with ASan+UBSan");
    assert!(
        cc.status.success(),
        "C compile failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_asan = Command::new(&asan_b)
        .env("LLIR_SDL3_PATH", "nonexistent_sdl3_probe_99999.dll")
        .output()
        .expect("run ASan candidate B");
    assert!(
        run_asan.status.success(),
        "ASan run failed: {}",
        String::from_utf8_lossy(&run_asan.stderr)
    );

    // Verify stale/invalid SDL handle operations fail closed without UAF,
    // safe Windows DLL search flags, and SDL_EVENT_WINDOW_CLOSE_REQUESTED (0x210).
    let rt_sdl3 = fs::read_to_string(repo_root.join("crates/llirc/src/rt/rt_ui_sdl3.c"))
        .expect("read rt_ui_sdl3.c");
    assert!(rt_sdl3.contains("LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32"));
    assert!(rt_sdl3.contains("0x210u"));
    assert!(rt_sdl3.contains("max_align_t align"));

    let stale_llir = dir.join("stale_sdl.llir");
    let stale_c = dir.join("stale_sdl.c");
    let stale_exe = dir.join(if cfg!(windows) {
        "stale_sdl.exe"
    } else {
        "stale_sdl"
    });
    fs::write(
        &stale_llir,
        r#"(Import "std/ui_sdl3.llir")
(Set fake (M "k" 1))
(If (!= (Call sdl_clear fake 0 0 0) 0) (Ret 1))
(If (!= (Call sdl_rect fake 0 0 10 10 1 2 3) 0) (Ret 2))
(If (!= (Call sdl_text fake "hi" 1 2 3 4 5) 0) (Ret 6))
(If (!= (Call sdl_set_vsync fake 1) 0) (Ret 7))
(If (!= (Call sdl_mouse_x fake) 0) (Ret 8))
(If (!= (Call sdl_mouse_y fake) 0) (Ret 9))
(If (!= (Call sdl_mouse_down fake) 0) (Ret 10))
(If (!= (Call sdl_key_down fake 41) 0) (Ret 11))
(If (!= (Call sdl_present fake) 0) (Ret 3))
(If (!= (Call sdl_poll_quit fake) 1) (Ret 4))
(If (!= (Call sdl_close fake) 0) (Ret 5))
(Ret 0)
"#,
    )
    .unwrap();
    let emit_stale = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            stale_llir.to_str().unwrap(),
            "--cap=ffi",
            "-c",
            "-o",
            stale_c.to_str().unwrap(),
        ])
        .output()
        .expect("emit stale_sdl.c");
    assert!(emit_stale.status.success());

    let mut stale_cmd = Command::new(compiler);
    stale_cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        stale_c.to_str().unwrap(),
        "-o",
        stale_exe.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        stale_cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        stale_cmd.args(["-lpthread", "-ldl"]);
    }
    let cc_stale = stale_cmd.output().expect("compile stale_sdl");
    assert!(
        cc_stale.status.success(),
        "stale_sdl C compile failed: {}",
        String::from_utf8_lossy(&cc_stale.stderr)
    );
    let run_stale = Command::new(&stale_exe).output().expect("run stale_sdl");
    assert!(
        run_stale.status.success(),
        "stale_sdl failed: {}",
        String::from_utf8_lossy(&run_stale.stderr)
    );

    // Verify std/ui.llir declarative widgets compile and pass hit-test + ASan/UBSan checks.
    let ui_llir = dir.join("m4_ui_widgets.llir");
    let ui_c = dir.join("m4_ui_widgets.c");
    let ui_exe = dir.join(if cfg!(windows) {
        "m4_ui_widgets.exe"
    } else {
        "m4_ui_widgets"
    });
    fs::write(
        &ui_llir,
        r#"(Import "std/ui.llir")

(Fn draw_frame ((win Dyn) (checked Int) (prev_down Int) (pct Int)) -> Int
    (Call ui_panel win 16 16 300 200 24 28 38)
    (Call ui_label win "LLIR M4.3 UI" 32 32 230 235 245)
    (Set clicked (Call ui_button win "Save" 32 64 120 36 prev_down))
    (Set next_chk (Call ui_checkbox win "Enable" 32 116 checked prev_down))
    (Call ui_progress win 32 152 240 16 pct)
    (If clicked (Ret (+ next_chk 10)))
    (Ret next_chk))

(If (!= (Call ui_hit 10 10 10 10 20 20) 1) (Ret 1))
(If (!= (Call ui_hit 29 29 10 10 20 20) 1) (Ret 2))
(If (!= (Call ui_hit 30 10 10 10 20 20) 0) (Ret 3))
(If (!= (Call ui_hit 9 10 10 10 20 20) 0) (Ret 4))
(If (!= (Call ui_row_x 20 2 100 12) 244) (Ret 5))
(If (!= (Call ui_col_y 10 3 30 8) 124) (Ret 6))
(Call ui_frame_pace 0)

(Set w_res (Call sdl_open "M4.3" 320 240))
(If (IsOk w_res)
    (Do
        (Set w (ResultValue w_res))
        (Call draw_frame w 0 0 50)
        (Call sdl_close w)))
(P "M4_UI_OK\n")
(Ret 0)
"#,
    )
    .unwrap();
    let emit_ui = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            ui_llir.to_str().unwrap(),
            "--cap=ffi",
            "-c",
            "-o",
            ui_c.to_str().unwrap(),
        ])
        .output()
        .expect("emit m4_ui_widgets.c");
    assert!(
        emit_ui.status.success(),
        "std/ui.llir emit failed: {}",
        String::from_utf8_lossy(&emit_ui.stderr)
    );
    let mut ui_cmd = Command::new(compiler);
    ui_cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        ui_c.to_str().unwrap(),
        "-o",
        ui_exe.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        ui_cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        ui_cmd.args(["-lpthread", "-ldl"]);
    }
    let cc_ui = ui_cmd.output().expect("compile m4_ui_widgets");
    assert!(
        cc_ui.status.success(),
        "m4_ui_widgets C compile failed: {}",
        String::from_utf8_lossy(&cc_ui.stderr)
    );
    let run_ui = Command::new(&ui_exe)
        .env("LLIR_SDL3_PATH", "nonexistent_sdl3_probe_99999.dll")
        .output()
        .expect("run m4_ui_widgets");
    assert!(
        run_ui.status.success(),
        "m4_ui_widgets failed: {}",
        String::from_utf8_lossy(&run_ui.stderr)
    );
    assert!(String::from_utf8_lossy(&run_ui.stdout).contains("M4_UI_OK"));

    let dash = repo_root.join("examples/sdl3_dashboard.llir");
    let dash_exe = dir.join(if cfg!(windows) {
        "sdl3_dashboard.exe"
    } else {
        "sdl3_dashboard"
    });
    let build_dash = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            dash.to_str().unwrap(),
            "--cap=ffi,env",
            "-o",
            dash_exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile sdl3_dashboard");
    assert!(
        build_dash.status.success(),
        "sdl3_dashboard build failed: {}",
        String::from_utf8_lossy(&build_dash.stderr)
    );
    let run_dash = Command::new(&dash_exe)
        .env("LLIR_SDL3_PATH", "nonexistent_sdl3_probe_99999.dll")
        .output()
        .expect("run sdl3_dashboard");
    assert!(run_dash.status.success());
    assert!(String::from_utf8_lossy(&run_dash.stdout).contains("SDL3_UNAVAILABLE:"));

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn test_m4_sdl_handle_close_order_and_stale_copies() {
    let sdl_path = std::env::var("LLIR_SDL3_PATH").ok().or_else(|| {
        [
            "C:/msys64/ucrt64/bin/SDL3.dll",
            "C:/msys64/mingw64/bin/SDL3.dll",
            "C:/Program Files (x86)/Steam/SDL3.dll",
        ]
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .map(|p| p.to_string())
    });
    let Some(sdl_path) = sdl_path else {
        eprintln!("skipping SDL handle lifecycle test: SDL3.dll unavailable");
        return;
    };

    let dir = PathBuf::from(format!(
        "target/test_m4_sdl_lifecycle_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("lifecycle.llir");
    let exe = dir.join("lifecycle.exe");
    fs::write(
        &src,
        r#"(Fn lifecycle () -> Result
    (Set first (Try (SdlOpen "first" 160 120)))
    (Set stale_copy first)
    (Set second (Try (SdlOpen "second" 160 120)))
    (SdlClose first)
    (Set stale_present (SdlPresent stale_copy))
    (Set stale_close (SdlClose stale_copy))
    (Set second_present (SdlPresent second))
    (SdlClose second)
    (P (Cat "SDL_LIFECYCLE_OK stale=" (Str stale_present) " close=" (Str stale_close) " live=" (Str second_present) "\n"))
    (Ret (Ok 0)))
(Set result (Call lifecycle))
(If (Not (IsOk result)) (Ret 1))
(Ret 0)
"#,
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            src.to_str().unwrap(),
            "--cap=ffi",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile lifecycle fixture");
    assert!(
        build.status.success(),
        "fixture compile failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe)
        .env("LLIR_SDL3_PATH", sdl_path)
        .env("LLIR_SDL3_HIDDEN", "1")
        .env("LLIR_SDL3_BENCH", "1")
        .output()
        .expect("run lifecycle fixture");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success(),
        "lifecycle fixture failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        stdout.contains("SDL_LIFECYCLE_OK stale=0 close=0 live=1"),
        "{stdout}"
    );
    assert!(
        stdout.contains("[SDL3_VIDEO_SHUTDOWN:performed]"),
        "final close did not release LLIR-owned video initialization: {stdout}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn test_m4_sdl_loader_ignores_working_directory_dll() {
    let dir = PathBuf::from(format!(
        "target/test_m4_sdl_dll_plant_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cwd = dir.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let fixture = repo_root.join("benchmarks/desktop_m4/candidate_b_sdl3.llir");
    let exe = dir.join("candidate.exe");
    let fake_c = cwd.join("fake.c");
    let fake_dll = cwd.join("SDL3.dll");
    fs::write(
        &fake_c,
        "__declspec(dllexport) int fake_sdl(void) { return 1; }\n",
    )
    .unwrap();
    let cc = Command::new("clang")
        .args([
            "-shared",
            fake_c.to_str().unwrap(),
            "-o",
            fake_dll.to_str().unwrap(),
        ])
        .output()
        .expect("compile CWD DLL planting fixture");
    assert!(
        cc.status.success(),
        "fake DLL compile failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            fixture.to_str().unwrap(),
            "--cap=ffi",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile candidate");
    assert!(
        build.status.success(),
        "candidate compile failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe)
        .current_dir(&cwd)
        .env_remove("LLIR_SDL3_PATH")
        .env("LLIR_SDL3_HIDDEN", "1")
        .output()
        .expect("run with CWD DLL present");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success(), "candidate crashed: {stdout}");
    assert!(
        stdout.contains("failed to load SDL3 shared library"),
        "CWD DLL was loaded: {stdout}"
    );
    let _ = fs::remove_dir_all(&dir);
}
