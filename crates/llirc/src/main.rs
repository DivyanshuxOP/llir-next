use std::env;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{exit, Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use llir_syntax::formatter::format_source;
use llir_syntax::parser::{
    parse_file_with_spans, parse_file_with_spans_timed, ParseMeasurements, SpanNode,
};
use llirc::codegen::{Capabilities, Compiler, OptLevel, TargetProfile};
use llirc::json_escape;
use llirc::lsp::run_lsp_stdio;
use llirc::manifest::{load_manifest, sync_or_verify_lockfile};

const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
static RUN_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempRunGuard {
    path: PathBuf,
}

struct CliTimings<'a> {
    mode: &'a str,
    measurements: ParseMeasurements,
    codegen_ns: u128,
    analysis_ns: u128,
    codegen_setup_ns: u128,
    type_inference_ns: u128,
    symbol_analysis_ns: u128,
    lower_emit_ns: u128,
    runtime_cache_ns: u128,
    runtime_cache_hit: Option<bool>,
    native_compile_link_ns: u128,
    native_compiler: Option<&'static str>,
    native_linker: Option<&'static str>,
    generated_c_bytes: usize,
    total_ns: u128,
}

impl Drop for TempRunGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn create_unique_run_path() -> Result<(PathBuf, TempRunGuard), std::io::Error> {
    let dir = env::temp_dir();
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = RUN_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let fname = if cfg!(windows) {
            format!("llir_run_{}_{}_{}.exe", pid, nanos, seq)
        } else {
            format!("llir_run_{}_{}_{}", pid, nanos, seq)
        };
        let path = dir.join(fname);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                let guard = TempRunGuard { path: path.clone() };
                return Ok((path, guard));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Failed to allocate unique temporary executable path",
    ))
}

mod cli_tools;

fn main() {
    let total_started = Instant::now();
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        print_usage();
        exit(1);
    }

    if args.iter().any(|a| a == "--version" || a == "-v") {
        println!("llirc {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return;
    }

    if let Some(result) = cli_tools::dispatch(&args[1], &args[2..]) {
        if let Err(err) = result {
            eprintln!("{err}");
            exit(1);
        }
        return;
    }

    let mut input_file: Option<PathBuf> = None;
    let mut output_file: Option<PathBuf> = None;
    let mut check_mode = false;
    let mut build_mode = false;
    let mut fmt_mode = false;
    let mut fmt_check = false;
    let mut fmt_stdout = false;
    let mut test_mode = false;
    let mut test_filter: Option<String> = None;
    let mut test_json = false;
    let mut run_mode = false;
    let mut watch_mode = false;
    let mut emit_c = false;
    let mut library_mode = false;
    let mut header_file: Option<PathBuf> = None;
    let mut target_profile = TargetProfile::Host;
    let mut fast_mode = false;
    let mut gui_mode = false;
    let mut locked_mode = false;
    let mut timings_json = false;
    let mut diagnostics_json = false;
    let mut caps = Capabilities::all();
    let mut fs_root: Option<String> = None;
    let mut cap_overridden = false;

    let mut i = 1;
    if args.len() > 1 && args[1] == "check" {
        check_mode = true;
        i = 2;
    } else if args.len() > 1 && args[1] == "build" {
        build_mode = true;
        i = 2;
    } else if args.len() > 1 && args[1] == "fmt" {
        fmt_mode = true;
        i = 2;
    } else if args.len() > 1 && args[1] == "test" {
        test_mode = true;
        i = 2;
    } else if args.len() > 1 && args[1] == "lsp" {
        if args.len() > 2 {
            eprintln!("Error: unknown argument '{}'", args[2]);
            exit(1);
        }
        exit(run_lsp_stdio());
    } else if args.len() > 1 && args[1] == "run" {
        run_mode = true;
        i = 2;
    } else if args.len() > 1 && args[1] == "watch" {
        watch_mode = true;
        i = 2;
    }

    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                if i + 1 < args.len() {
                    output_file = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: -o flag requires an output path");
                    exit(1);
                }
            }
            "--cap" => {
                if i + 1 < args.len() {
                    match Capabilities::parse(&args[i + 1]) {
                        Ok(c) => {
                            caps = c;
                            cap_overridden = true;
                        }
                        Err(e) => {
                            eprintln!("Error: {}", e);
                            exit(1);
                        }
                    }
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: --cap flag requires a comma-separated capability list");
                    exit(1);
                }
            }
            arg if arg.starts_with("--cap=") => {
                let spec = &arg["--cap=".len()..];
                match Capabilities::parse(spec) {
                    Ok(c) => {
                        caps = c;
                        cap_overridden = true;
                    }
                    Err(e) => {
                        eprintln!("Error: {}", e);
                        exit(1);
                    }
                }
            }
            "--fs-root" => {
                if i + 1 < args.len() {
                    fs_root = Some(args[i + 1].clone());
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: --fs-root flag requires a directory path");
                    exit(1);
                }
            }
            arg if arg.starts_with("--fs-root=") => {
                fs_root = Some(arg["--fs-root=".len()..].to_string());
            }
            "-r" | "--run" => {
                run_mode = true;
            }
            "-w" | "--watch" => {
                watch_mode = true;
            }
            "-c" | "--emit-c" => {
                emit_c = true;
            }
            "--library" => {
                library_mode = true;
            }
            "--header" => {
                if i + 1 < args.len() {
                    header_file = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: --header flag requires an output path");
                    exit(1);
                }
            }
            arg if arg.starts_with("--header=") => {
                header_file = Some(PathBuf::from(&arg["--header=".len()..]));
            }
            "--target" => {
                if i + 1 < args.len() {
                    target_profile = match args[i + 1].as_str() {
                        "host" => TargetProfile::Host,
                        "android" => TargetProfile::Android,
                        other => {
                            eprintln!(
                                "Error: unknown target '{other}' (expected 'host' or 'android')"
                            );
                            exit(1);
                        }
                    };
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: --target flag requires a profile ('host' or 'android')");
                    exit(1);
                }
            }
            arg if arg.starts_with("--target=") => {
                target_profile = match &arg["--target=".len()..] {
                    "host" => TargetProfile::Host,
                    "android" => TargetProfile::Android,
                    other => {
                        eprintln!("Error: unknown target '{other}' (expected 'host' or 'android')");
                        exit(1);
                    }
                };
            }
            "--fast" | "-O0" => {
                fast_mode = true;
            }
            "--gui" => {
                gui_mode = true;
            }
            "--locked" => {
                locked_mode = true;
            }
            "--timings=json" => {
                timings_json = true;
            }
            "--diagnostics=json" => {
                diagnostics_json = true;
            }
            "--check" if fmt_mode => {
                fmt_check = true;
            }
            "--stdout" if fmt_mode => {
                fmt_stdout = true;
            }
            "--json" if test_mode => {
                test_json = true;
            }
            "--filter" if test_mode => {
                if i + 1 < args.len() {
                    test_filter = Some(args[i + 1].clone());
                    i += 2;
                    continue;
                } else {
                    eprintln!("Error: --filter flag requires a substring");
                    exit(1);
                }
            }
            arg if test_mode && arg.starts_with("--filter=") => {
                test_filter = Some(arg["--filter=".len()..].to_string());
            }
            arg if !arg.starts_with('-') => {
                if input_file.replace(PathBuf::from(arg)).is_some() {
                    eprintln!("Error: unexpected extra input '{arg}'");
                    exit(1);
                }
            }
            unknown => {
                eprintln!("Error: unknown argument '{}'", unknown);
                exit(1);
            }
        }
        i += 1;
    }
    if target_profile == TargetProfile::Android && !cap_overridden {
        caps = Capabilities::none();
    }
    caps.fs_root = fs_root.clone();

    if library_mode && !emit_c {
        eprintln!("Error: --library requires -c or --emit-c");
        exit(1);
    }
    if library_mode && header_file.is_none() {
        eprintln!("Error: --library requires --header <output.h>");
        exit(1);
    }
    if !library_mode && header_file.is_some() {
        eprintln!("Error: --header is only valid with --library");
        exit(1);
    }
    if target_profile == TargetProfile::Android && (build_mode || run_mode) && !emit_c {
        run_android_gradle(run_mode);
        return;
    }
    if target_profile == TargetProfile::Android && !emit_c {
        eprintln!(
            "Error: --target=android requires -c / --emit-c (or build/run in an Android project)"
        );
        exit(1);
    }
    if target_profile == TargetProfile::Android && gui_mode {
        eprintln!("Error: --gui is not supported with --target=android");
        exit(1);
    }

    if test_mode {
        let target = input_file.unwrap_or_else(|| PathBuf::from("."));
        let exit_code = run_llir_tests(&target, test_filter.as_deref(), caps, test_json);
        exit(exit_code);
    }

    if input_file.is_none() && (build_mode || check_mode || run_mode) {
        let manifest_path = Path::new("llir.toml");
        if manifest_path.exists() {
            match load_manifest(manifest_path) {
                Ok(m) => {
                    if let Err(e) = sync_or_verify_lockfile(manifest_path, &m, locked_mode) {
                        eprintln!("Error: {}", e);
                        exit(1);
                    }
                    input_file = Some(m.entry);
                    if output_file.is_none() {
                        output_file = m.output.map(|mut p| {
                            if cfg!(windows) && p.extension().is_none() {
                                p.set_extension("exe");
                            }
                            p
                        });
                    }
                    if !cap_overridden {
                        if let Some(cap_spec) = m.cap {
                            match Capabilities::parse(&cap_spec) {
                                Ok(mut c) => {
                                    c.fs_root = fs_root.clone();
                                    caps = c;
                                }
                                Err(e) => {
                                    eprintln!("Error in llir.toml cap: {}", e);
                                    exit(1);
                                }
                            }
                        }
                    }
                    if m.fast {
                        fast_mode = true;
                    }
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    exit(1);
                }
            }
        }
    }

    let input_path = match input_file {
        Some(p) => p,
        None => {
            eprintln!("Error: No input file specified");
            print_usage();
            exit(1);
        }
    };

    let mode_label = if fmt_mode {
        "fmt"
    } else if check_mode {
        "check"
    } else if emit_c {
        "emit_c"
    } else if run_mode {
        "run"
    } else if watch_mode {
        "watch"
    } else {
        "compile"
    };

    if watch_mode {
        if timings_json {
            eprintln!("Error: --timings=json is not yet supported with watch mode");
            exit(2);
        }
        if diagnostics_json {
            print_diagnostics_json(
                mode_label,
                &input_path,
                &[DiagnosticRecord {
                    code: "E_CLI",
                    phase: "cli",
                    severity: "error",
                    file: input_path.display().to_string(),
                    line: None,
                    column: None,
                    message: "--diagnostics=json is not yet supported with watch mode".to_string(),
                }],
            );
            exit(2);
        }
        watch_and_run(&input_path, gui_mode, caps);
        return;
    }

    if fmt_mode {
        let raw = match fs::read_to_string(&input_path) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!("Error accessing input file {}: {}", input_path.display(), e);
                if diagnostics_json {
                    let diag = parse_diagnostic_record("io", &msg, &input_path);
                    print_diagnostics_json(mode_label, &input_path, &[diag]);
                } else {
                    eprintln!("{msg}");
                }
                exit(1);
            }
        };
        let is_llh = input_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("llh"))
            .unwrap_or(false);
        let formatted = match if is_llh {
            llir_syntax::convert::llh_to_llir(&raw)
                .and_then(|llir| llir_syntax::convert::llir_to_llh(&llir))
        } else {
            format_source(&raw)
        } {
            Ok(s) => s,
            Err(msg) => {
                if diagnostics_json {
                    let diag = parse_diagnostic_record("parse", &msg, &input_path);
                    print_diagnostics_json(mode_label, &input_path, &[diag]);
                } else {
                    eprintln!("Syntax Error: {msg}");
                }
                exit(1);
            }
        };
        if fmt_check {
            if raw != formatted {
                eprintln!("Needs formatting: {}", input_path.display());
                exit(1);
            }
            if diagnostics_json {
                print_diagnostics_json(mode_label, &input_path, &[]);
            }
            return;
        }
        if fmt_stdout {
            print!("{formatted}");
            if diagnostics_json {
                print_diagnostics_json(mode_label, &input_path, &[]);
            }
            return;
        }
        if raw != formatted {
            if let Err(e) = fs::write(&input_path, &formatted) {
                eprintln!("Error writing {}: {}", input_path.display(), e);
                exit(1);
            }
        }
        if diagnostics_json {
            print_diagnostics_json(mode_label, &input_path, &[]);
        }
        println!("Formatted {}", input_path.display());
        return;
    }

    let (program, spans, parse_measurements) = match if timings_json {
        read_and_parse_timed(&input_path)
    } else {
        read_and_parse(&input_path)
            .map(|(program, spans)| (program, spans, ParseMeasurements::default()))
    } {
        Ok(res) => res,
        Err(msg) => {
            if diagnostics_json {
                let diag = parse_diagnostic_record("parse", &msg, &input_path);
                print_diagnostics_json(mode_label, &input_path, &[diag]);
            } else {
                eprintln!("{}", msg);
            }
            exit(1);
        }
    };
    if check_mode {
        let codegen_started = timings_json.then(Instant::now);
        let check_result = if timings_json {
            Compiler::emit_thin_c_with_caps_timed(&program, Some(&spans), caps).map(
                |(source, phases)| {
                    (
                        source,
                        phases.analysis_ns,
                        phases.codegen_setup_ns,
                        phases.type_inference_ns,
                        phases.symbol_analysis_ns,
                        phases.lower_emit_ns,
                    )
                },
            )
        } else {
            Compiler::emit_thin_c_with_caps(&program, Some(&spans), caps)
                .map(|source| (source, 0, 0, 0, 0, 0))
        };
        match check_result {
            Ok((
                c_code,
                analysis_ns,
                codegen_setup_ns,
                type_inference_ns,
                symbol_analysis_ns,
                lower_emit_ns,
            )) => {
                if timings_json {
                    print_timings_json(CliTimings {
                        mode: "check",
                        measurements: parse_measurements,
                        codegen_ns: codegen_started
                            .map(|started| started.elapsed().as_nanos())
                            .unwrap_or(0),
                        analysis_ns,
                        codegen_setup_ns,
                        type_inference_ns,
                        symbol_analysis_ns,
                        lower_emit_ns,
                        runtime_cache_ns: 0,
                        runtime_cache_hit: None,
                        native_compile_link_ns: 0,
                        native_compiler: None,
                        native_linker: None,
                        generated_c_bytes: c_code.len(),
                        total_ns: total_started.elapsed().as_nanos(),
                    });
                }
                if diagnostics_json {
                    print_diagnostics_json(mode_label, &input_path, &[]);
                }
                println!("Checked {} successfully", input_path.display());
                return;
            }
            Err(e) => {
                if diagnostics_json {
                    let diag = parse_diagnostic_record("codegen", &e.to_string(), &input_path);
                    print_diagnostics_json(mode_label, &input_path, &[diag]);
                } else {
                    eprintln!("Compilation Error: {}", e);
                }
                exit(1);
            }
        }
    }

    let mut _run_guard: Option<TempRunGuard> = None;
    let out_path = if run_mode && output_file.is_none() && !emit_c {
        match create_unique_run_path() {
            Ok((p, g)) => {
                _run_guard = Some(g);
                p
            }
            Err(e) => {
                eprintln!("Error creating temporary run path: {}", e);
                exit(1);
            }
        }
    } else {
        output_file.unwrap_or_else(|| {
            let mut p = input_path.clone();
            if emit_c {
                p.set_extension("c");
            } else if cfg!(windows) {
                p.set_extension("exe");
            } else {
                p.set_extension("");
            }
            p
        })
    };

    if emit_c {
        let codegen_started = timings_json.then(Instant::now);
        let emit_result = if library_mode {
            Compiler::emit_library_c_with_target(&program, Some(&spans), caps, target_profile)
                .map(|(source, header)| (source, Some(header), 0, 0, 0, 0, 0))
        } else if timings_json {
            Compiler::emit_native_c_with_caps_timed(&program, Some(&spans), caps).map(
                |(source, phases)| {
                    (
                        source,
                        None,
                        phases.analysis_ns,
                        phases.codegen_setup_ns,
                        phases.type_inference_ns,
                        phases.symbol_analysis_ns,
                        phases.lower_emit_ns,
                    )
                },
            )
        } else {
            Compiler::emit_native_c_with_target(&program, Some(&spans), caps, target_profile)
                .map(|source| (source, None, 0, 0, 0, 0, 0))
        };
        match emit_result {
            Ok((
                c_code,
                header_code,
                analysis_ns,
                codegen_setup_ns,
                type_inference_ns,
                symbol_analysis_ns,
                lower_emit_ns,
            )) => {
                let generated_c_bytes = c_code.len();
                if let Err(e) = fs::write(&out_path, c_code) {
                    eprintln!("Error writing C output {}: {}", out_path.display(), e);
                    exit(1);
                }
                if let (Some(header), Some(path)) = (header_code, header_file.as_ref()) {
                    if let Err(e) = fs::write(path, header) {
                        eprintln!("Error writing ABI header {}: {}", path.display(), e);
                        exit(1);
                    }
                }
                if timings_json {
                    print_timings_json(CliTimings {
                        mode: "emit_c",
                        measurements: parse_measurements,
                        codegen_ns: codegen_started
                            .map(|started| started.elapsed().as_nanos())
                            .unwrap_or(0),
                        analysis_ns,
                        codegen_setup_ns,
                        type_inference_ns,
                        symbol_analysis_ns,
                        lower_emit_ns,
                        runtime_cache_ns: 0,
                        runtime_cache_hit: None,
                        native_compile_link_ns: 0,
                        native_compiler: None,
                        native_linker: None,
                        generated_c_bytes,
                        total_ns: total_started.elapsed().as_nanos(),
                    });
                }
                if diagnostics_json {
                    print_diagnostics_json(mode_label, &input_path, &[]);
                }
                if library_mode {
                    println!(
                        "Successfully emitted C library module -> {} and {}",
                        out_path.display(),
                        header_file.as_ref().unwrap().display()
                    );
                } else {
                    println!("Successfully emitted C code -> {}", out_path.display());
                }
                return;
            }
            Err(e) => {
                if diagnostics_json {
                    let diag = parse_diagnostic_record("codegen", &e.to_string(), &input_path);
                    print_diagnostics_json(mode_label, &input_path, &[diag]);
                } else {
                    eprintln!("Compilation Error: {}", e);
                }
                exit(1);
            }
        }
    }

    let opt = if run_mode || fast_mode {
        OptLevel::FastCompile
    } else {
        OptLevel::Release
    };
    let compile_result = if timings_json {
        Compiler::compile_to_binary_with_caps_timed(
            &program,
            Some(&spans),
            &out_path,
            opt,
            gui_mode,
            caps,
        )
        .map(Some)
    } else {
        Compiler::compile_to_binary_with_caps(
            &program,
            Some(&spans),
            &out_path,
            opt,
            gui_mode,
            caps,
        )
        .map(|()| None)
    };
    let compile_timings = match compile_result {
        Ok(timings) => timings,
        Err(e) => {
            if diagnostics_json {
                let diag = parse_diagnostic_record("codegen", &e.to_string(), &input_path);
                print_diagnostics_json(mode_label, &input_path, &[diag]);
            } else {
                eprintln!("Compilation Error: {}", e);
            }
            exit(1);
        }
    };
    if let Some(compile_timings) = compile_timings {
        print_timings_json(CliTimings {
            mode: if run_mode { "run" } else { "compile" },
            measurements: parse_measurements,
            codegen_ns: compile_timings.codegen_ns,
            analysis_ns: compile_timings.analysis_ns,
            codegen_setup_ns: compile_timings.codegen_setup_ns,
            type_inference_ns: compile_timings.type_inference_ns,
            symbol_analysis_ns: compile_timings.symbol_analysis_ns,
            lower_emit_ns: compile_timings.lower_emit_ns,
            runtime_cache_ns: compile_timings.runtime_cache_ns,
            runtime_cache_hit: compile_timings.runtime_cache_hit,
            native_compile_link_ns: compile_timings.native_compile_link_ns,
            native_compiler: compile_timings.native_compiler,
            native_linker: compile_timings.native_linker,
            generated_c_bytes: compile_timings.generated_c_bytes,
            total_ns: total_started.elapsed().as_nanos(),
        });
    }

    if run_mode {
        let status = Command::new(&out_path).status();
        drop(_run_guard);
        match status {
            Ok(s) => {
                exit(s.code().unwrap_or(1));
            }
            Err(e) => {
                eprintln!("Failed to execute: {}", e);
                exit(1);
            }
        }
    } else {
        println!(
            "Successfully compiled {} -> {}",
            input_path.display(),
            out_path.display()
        );
    }
    if diagnostics_json {
        print_diagnostics_json(mode_label, &input_path, &[]);
    }
}

struct DiagnosticRecord {
    code: &'static str,
    phase: &'static str,
    severity: &'static str,
    file: String,
    line: Option<usize>,
    column: Option<usize>,
    message: String,
}

fn strip_leading_location(msg: &str) -> (Option<usize>, Option<usize>, &str) {
    let mut parts = msg.splitn(3, ':');
    let (Some(line_str), Some(col_str), Some(rest)) = (parts.next(), parts.next(), parts.next())
    else {
        return (None, None, msg);
    };
    if let (Ok(line), Ok(col)) = (
        line_str.trim().parse::<usize>(),
        col_str.trim().parse::<usize>(),
    ) {
        (Some(line), Some(col), rest.trim_start())
    } else {
        (None, None, msg)
    }
}

fn classify_diagnostic_code(phase: &str, message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("disabled by --cap") || lower.contains("capability") {
        "E_CAPABILITY"
    } else if lower.contains("error accessing input file")
        || lower.contains("exceeds 16 mib limit")
        || lower.contains("error writing")
    {
        "E_IO"
    } else if phase == "parse" {
        "E_SYNTAX"
    } else if lower.contains("type")
        || lower.contains("cannot change type")
        || lower.contains("mismatch")
        || lower.contains("require numeric")
        || lower.contains("expected ")
    {
        "E_TYPE"
    } else if lower.contains("undefined")
        || lower.contains("unknown")
        || lower.contains("not found")
    {
        "E_UNBOUND"
    } else if lower.contains("expects") || lower.contains("arity") || lower.contains("argument") {
        "E_ARITY"
    } else if lower.contains("gcc")
        || lower.contains("clang")
        || lower.contains("linker")
        || lower.contains("native")
    {
        "E_NATIVE"
    } else {
        "E_CODEGEN"
    }
}

fn parse_diagnostic_record(
    default_phase: &'static str,
    raw_msg: &str,
    default_file: &Path,
) -> DiagnosticRecord {
    let trimmed = raw_msg
        .strip_prefix("Syntax Error: ")
        .or_else(|| raw_msg.strip_prefix("Compilation Error: "))
        .unwrap_or(raw_msg);
    let (line, column, msg_body) = strip_leading_location(trimmed);
    let code = classify_diagnostic_code(default_phase, msg_body);
    let phase = if code == "E_IO" {
        "io"
    } else if code == "E_CAPABILITY" {
        "capability"
    } else {
        default_phase
    };
    DiagnosticRecord {
        code,
        phase,
        severity: "error",
        file: default_file.display().to_string(),
        line,
        column,
        message: msg_body.to_string(),
    }
}

fn print_diagnostics_json(mode: &str, file: &Path, diagnostics: &[DiagnosticRecord]) {
    let status = if diagnostics.is_empty() {
        "ok"
    } else {
        "error"
    };
    let mut items = String::new();
    for (idx, d) in diagnostics.iter().enumerate() {
        if idx > 0 {
            items.push(',');
        }
        let line_json = d
            .line
            .map(|v| v.to_string())
            .unwrap_or_else(|| "null".to_string());
        let col_json = d
            .column
            .map(|v| v.to_string())
            .unwrap_or_else(|| "null".to_string());
        items.push_str(&format!(
            "{{\"code\":\"{}\",\"phase\":\"{}\",\"severity\":\"{}\",\"file\":\"{}\",\"line\":{},\"column\":{},\"message\":\"{}\"}}",
            d.code,
            d.phase,
            d.severity,
            json_escape(&d.file),
            line_json,
            col_json,
            json_escape(&d.message),
        ));
    }
    eprintln!(
        "{{\"schema_version\":1,\"status\":\"{}\",\"mode\":\"{}\",\"file\":\"{}\",\"diagnostics\":[{}]}}",
        status,
        mode,
        json_escape(&file.display().to_string()),
        items
    );
}

fn is_llir_test_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    (name.ends_with(".llir") || name.ends_with(".llh"))
        && (name.starts_with("test_")
            || name.ends_with("_test.llir")
            || name.ends_with("_test.llh"))
}

fn collect_llir_tests_recursive(
    dir: &Path,
    filter: Option<&str>,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Error reading directory {}: {}", dir.display(), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Error reading entry: {}", e))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|e| format!("Error inspecting {}: {e}", path.display()))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // Directory junctions can also point outside the test tree.
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            if entry
                .metadata()
                .map_err(|e| format!("Error inspecting {}: {e}", path.display()))?
                .file_attributes()
                & FILE_ATTRIBUTE_REPARSE_POINT
                != 0
            {
                continue;
            }
        }
        if kind.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == ".git" || name.starts_with("target") {
                continue;
            }
            collect_llir_tests_recursive(&path, filter, out)?;
        } else if kind.is_file() && is_llir_test_file(&path) {
            let matches_filter = match filter {
                Some(f) => path.to_string_lossy().contains(f),
                None => true,
            };
            if matches_filter {
                out.push(path);
            }
        }
    }
    Ok(())
}

fn discover_llir_tests(target: &Path, filter: Option<&str>) -> Result<Vec<PathBuf>, String> {
    if !target.exists() {
        return Err(format!("Error accessing test path {}", target.display()));
    }
    let mut files = Vec::new();
    if target.is_file() {
        let matches_filter = match filter {
            Some(f) => target.to_string_lossy().contains(f),
            None => true,
        };
        if matches_filter {
            files.push(target.to_path_buf());
        }
    } else if target.is_dir() {
        collect_llir_tests_recursive(target, filter, &mut files)?;
        files.sort();
    }
    Ok(files)
}

struct TestRunOutcome {
    name: String,
    passed: bool,
    duration_ms: u128,
    detail: Option<String>,
}

fn run_single_llir_test(path: &Path, caps: Capabilities) -> TestRunOutcome {
    let started = Instant::now();
    let name = path.display().to_string();
    let (program, spans) = match read_and_parse(path) {
        Ok(res) => res,
        Err(msg) => {
            return TestRunOutcome {
                name,
                passed: false,
                duration_ms: started.elapsed().as_millis(),
                detail: Some(msg),
            };
        }
    };
    let (bin_path, _guard) = match create_unique_run_path() {
        Ok(pair) => pair,
        Err(e) => {
            return TestRunOutcome {
                name,
                passed: false,
                duration_ms: started.elapsed().as_millis(),
                detail: Some(format!("Error creating temporary run path: {}", e)),
            };
        }
    };
    if let Err(e) = Compiler::compile_to_binary_with_caps(
        &program,
        Some(&spans),
        &bin_path,
        OptLevel::FastCompile,
        false,
        caps,
    ) {
        return TestRunOutcome {
            name,
            passed: false,
            duration_ms: started.elapsed().as_millis(),
            detail: Some(format!("Compilation Error: {}", e)),
        };
    }
    match Command::new(&bin_path).output() {
        Ok(out) if out.status.success() => TestRunOutcome {
            name,
            passed: true,
            duration_ms: started.elapsed().as_millis(),
            detail: None,
        },
        Ok(out) => {
            let code = out.status.code().unwrap_or(-1);
            let err_text = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let detail = if err_text.is_empty() {
                format!("exited with code {}", code)
            } else {
                format!("exited with code {}: {}", code, err_text)
            };
            TestRunOutcome {
                name,
                passed: false,
                duration_ms: started.elapsed().as_millis(),
                detail: Some(detail),
            }
        }
        Err(e) => TestRunOutcome {
            name,
            passed: false,
            duration_ms: started.elapsed().as_millis(),
            detail: Some(format!("Failed to execute: {}", e)),
        },
    }
}

fn run_llir_tests(target: &Path, filter: Option<&str>, caps: Capabilities, json_out: bool) -> i32 {
    let files = match discover_llir_tests(target, filter) {
        Ok(f) => f,
        Err(msg) => {
            if json_out {
                println!(
                    "{{\"schema_version\":1,\"status\":\"error\",\"passed\":0,\"failed\":1,\"tests\":[],\"error\":\"{}\"}}",
                    json_escape(&msg)
                );
            } else {
                eprintln!("{msg}");
            }
            return 1;
        }
    };

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut outcomes = Vec::with_capacity(files.len());
    for file in &files {
        let outcome = run_single_llir_test(file, caps.clone());
        if outcome.passed {
            passed += 1;
            if !json_out {
                println!("test {} ... ok ({}ms)", outcome.name, outcome.duration_ms);
            }
        } else {
            failed += 1;
            if !json_out {
                println!(
                    "test {} ... FAILED ({}ms)",
                    outcome.name, outcome.duration_ms
                );
                if let Some(detail) = &outcome.detail {
                    eprintln!("  {}", detail);
                }
            }
        }
        outcomes.push(outcome);
    }

    if json_out {
        let status = if failed == 0 { "ok" } else { "error" };
        let mut items = String::new();
        for (idx, o) in outcomes.iter().enumerate() {
            if idx > 0 {
                items.push(',');
            }
            let detail_json = o
                .detail
                .as_ref()
                .map(|d| format!("\"{}\"", json_escape(d)))
                .unwrap_or_else(|| "null".to_string());
            items.push_str(&format!(
                "{{\"name\":\"{}\",\"status\":\"{}\",\"duration_ms\":{},\"error\":{}}}",
                json_escape(&o.name),
                if o.passed { "ok" } else { "error" },
                o.duration_ms,
                detail_json
            ));
        }
        println!(
            "{{\"schema_version\":1,\"status\":\"{}\",\"passed\":{},\"failed\":{},\"tests\":[{}]}}",
            status, passed, failed, items
        );
    } else {
        let summary = if failed == 0 { "ok" } else { "FAILED" };
        println!(
            "\ntest result: {}. {} passed; {} failed",
            summary, passed, failed
        );
    }

    if failed == 0 {
        0
    } else {
        1
    }
}

fn print_timings_json(timings: CliTimings<'_>) {
    let peak_rss = peak_rss_bytes()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_string());
    let runtime_cache_hit = match timings.runtime_cache_hit {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    };
    let native_compiler = timings
        .native_compiler
        .map(|value| format!("\"{value}\""))
        .unwrap_or_else(|| "null".to_string());
    let native_linker = timings
        .native_linker
        .map(|value| format!("\"{value}\""))
        .unwrap_or_else(|| "null".to_string());
    eprintln!(
        "{{\"schema_version\":1,\"status\":\"ok\",\"mode\":\"{}\",\"phases_ns\":{{\"import\":{},\"lex\":{},\"parse\":{},\"codegen\":{},\"analysis\":{},\"codegen_setup\":{},\"type_inference\":{},\"symbol_analysis\":{},\"lower_emit\":{},\"runtime_cache\":{},\"native_compile_link\":{}}},\"runtime_cache_hit\":{},\"native_compiler\":{},\"native_linker\":{},\"counts\":{{\"source_bytes\":{},\"import_bytes\":{},\"tokens\":{},\"ast_nodes\":{},\"generated_c_bytes\":{}}},\"peak_rss_bytes\":{},\"total_ns\":{}}}",
        timings.mode,
        timings.measurements.import_ns,
        timings.measurements.lex_ns,
        timings.measurements.parse_ns,
        timings.codegen_ns,
        timings.analysis_ns,
        timings.codegen_setup_ns,
        timings.type_inference_ns,
        timings.symbol_analysis_ns,
        timings.lower_emit_ns,
        timings.runtime_cache_ns,
        timings.native_compile_link_ns,
        runtime_cache_hit,
        native_compiler,
        native_linker,
        timings.measurements.source_bytes,
        timings.measurements.import_bytes,
        timings.measurements.token_count,
        timings.measurements.ast_nodes,
        timings.generated_c_bytes,
        peak_rss,
        timings.total_ns
    );
}

#[cfg(target_os = "linux")]
fn peak_rss_bytes() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    kib.checked_mul(1024)
}

#[cfg(windows)]
fn peak_rss_bytes() -> Option<u64> {
    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
    }
    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }

    let mut counters = ProcessMemoryCountersEx {
        cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
    };
    // SAFETY: GetCurrentProcess returns a pseudo-handle, and counters is a valid writable struct.
    let ok = unsafe {
        let process = GetCurrentProcess();
        GetProcessMemoryInfo(process, &mut counters, counters.cb)
    };
    (ok != 0).then_some(counters.peak_working_set_size as u64)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn peak_rss_bytes() -> Option<u64> {
    None
}

fn read_and_parse(input_path: &Path) -> Result<(llir_syntax::ast::Program, Vec<SpanNode>), String> {
    let meta = fs::metadata(input_path)
        .map_err(|e| format!("Error accessing input file {}: {}", input_path.display(), e))?;
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "Error: Input file {} exceeds 16 MiB limit ({} bytes)",
            input_path.display(),
            meta.len()
        ));
    }
    parse_file_with_spans(input_path).map_err(|e| format!("Syntax Error: {}", e))
}

fn read_and_parse_timed(
    input_path: &Path,
) -> Result<(llir_syntax::ast::Program, Vec<SpanNode>, ParseMeasurements), String> {
    let meta = fs::metadata(input_path)
        .map_err(|e| format!("Error accessing input file {}: {}", input_path.display(), e))?;
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "Error: Input file {} exceeds 16 MiB limit ({} bytes)",
            input_path.display(),
            meta.len()
        ));
    }
    parse_file_with_spans_timed(input_path).map_err(|e| format!("Syntax Error: {}", e))
}

fn build_temp_watch_binary(
    input_path: &Path,
    gui_mode: bool,
    caps: Capabilities,
) -> Result<(PathBuf, TempRunGuard, u128), String> {
    let t0 = Instant::now();
    let (program, spans) = read_and_parse(input_path)?;
    let (bin_path, guard) = create_unique_run_path()
        .map_err(|e| format!("Error creating temporary run path: {}", e))?;
    Compiler::compile_to_binary_with_caps(
        &program,
        Some(&spans),
        &bin_path,
        OptLevel::FastCompile,
        gui_mode,
        caps,
    )
    .map_err(|e| format!("Compilation Error: {}", e))?;
    Ok((bin_path, guard, t0.elapsed().as_millis()))
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn stop_child(child: &mut Option<Child>, guard: &mut Option<TempRunGuard>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    drop(guard.take());
}

fn watch_and_run(input_path: &Path, gui_mode: bool, caps: Capabilities) {
    println!("[watch] watching {} (Ctrl-C to stop)", input_path.display());
    let mut last_mtime = file_mtime(input_path);
    let mut active_child: Option<Child> = None;
    let mut active_guard: Option<TempRunGuard> = None;
    let mut reported_exit = false;

    match build_temp_watch_binary(input_path, gui_mode, caps.clone()) {
        Ok((bin_path, guard, ms)) => {
            println!("[watch] rebuilt in {}ms -> starting", ms);
            match Command::new(&bin_path).spawn() {
                Ok(c) => {
                    active_child = Some(c);
                    active_guard = Some(guard);
                }
                Err(e) => eprintln!("[watch] failed to launch binary: {}", e),
            }
        }
        Err(err) => {
            eprintln!("[watch] {}", err);
        }
    }

    loop {
        thread::sleep(Duration::from_millis(400));

        if let Some(c) = active_child.as_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                if !reported_exit {
                    println!(
                        "[watch] process exited ({}), waiting for changes...",
                        status
                    );
                    reported_exit = true;
                }
            }
        }

        let cur_mtime = file_mtime(input_path);
        if cur_mtime.is_some() && cur_mtime != last_mtime {
            last_mtime = cur_mtime;
            thread::sleep(Duration::from_millis(60));
            match build_temp_watch_binary(input_path, gui_mode, caps.clone()) {
                Ok((bin_path, guard, ms)) => {
                    stop_child(&mut active_child, &mut active_guard);
                    reported_exit = false;
                    println!("[watch] rebuilt in {}ms -> restarting", ms);
                    match Command::new(&bin_path).spawn() {
                        Ok(c) => {
                            active_child = Some(c);
                            active_guard = Some(guard);
                        }
                        Err(e) => eprintln!("[watch] failed to launch binary: {}", e),
                    }
                }
                Err(err) => {
                    eprintln!("[watch] {} (keeping previous process)", err);
                }
            }
        }
    }
}

fn run_android_gradle(deploy: bool) {
    if !Path::new("app/build.gradle.kts").exists() {
        eprintln!(
            "Error: Android build/run requires an Android project (run 'llirc init --android' first)"
        );
        exit(1);
    }
    let wrapper = if cfg!(windows) {
        Path::new("gradlew.bat")
    } else {
        Path::new("./gradlew")
    };
    if !wrapper.exists() {
        eprintln!(
            "Error: Missing Gradle wrapper {} in current directory",
            wrapper.display()
        );
        exit(1);
    }
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("llirc"));
    let llirc_prop = format!("-PllircBin={}", self_exe.display());
    let status = Command::new(wrapper)
        .args([":app:assembleDebug", &llirc_prop, "--no-daemon"])
        .status()
        .unwrap_or_else(|e| {
            eprintln!("Error launching {}: {}", wrapper.display(), e);
            exit(1);
        });
    if !status.success() {
        exit(status.code().unwrap_or(1));
    }
    if deploy {
        let apk = Path::new("app/build/outputs/apk/debug/app-debug.apk");
        let install = Command::new("adb")
            .args(["install", "-r", &apk.to_string_lossy()])
            .status()
            .unwrap_or_else(|e| {
                eprintln!("Error running adb install: {}", e);
                exit(1);
            });
        if !install.success() {
            exit(install.code().unwrap_or(1));
        }
        let launch = Command::new("adb")
            .args([
                "shell",
                "am",
                "start",
                "-n",
                "dev.llir.template/.MainActivity",
            ])
            .status()
            .unwrap_or_else(|e| {
                eprintln!("Error launching Android activity via adb: {}", e);
                exit(1);
            });
        if !launch.success() {
            exit(launch.code().unwrap_or(1));
        }
    }
}

fn print_usage() {
    println!("LLIR Toolchain (llirc) v{}", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  llirc <input.llir> [-o <output>] [--fast] [--gui] [--cap=<caps>] [--timings=json] [--diagnostics=json]  Compile to native binary");
    println!("  llirc check [input.llir] [--cap=<caps>] [--fs-root=<path>] [--timings=json] [--diagnostics=json]  Validate LLIR without linking");
    println!("  llirc build [--target=host|android] [--fast] [--cap=<caps>] [--diagnostics=json]  Build project");
    println!("  llirc init --android [<dir>] [--llh] [--force]                    Scaffold an Android Gradle/CMake LLIR project");
    println!(
        "  llirc fmt <input.llir> [--check] [--stdout] [--diagnostics=json]    Format LLIR source"
    );
    println!("  llirc test [path] [--filter=<substr>] [--cap=<caps>] [--json]       Discover and run .llir tests");
    println!("  llirc inspect --ast <input.llir>                                     Print the parsed tree after resolving imports");
    println!("  llirc inspect --memory <input.llir> [--json]                        Count memory operations in the parsed tree");
    println!("  llirc explain <error-code>                                           Explain a compiler diagnostic");
    println!("  llirc verify [input.llir] [--cap=<caps>] [--json]                   Check and link without running (locked project by default)");
    println!("  llirc bench [input.llir] [--iterations=N] [--cap=<caps>] [--json]   Time repeated native process runs");
    println!("  llirc lsp                                                           Start stdio Language Server");
    println!(
        "  llirc run <input.llir> [--target=host|android] [--fast] [--cap=<caps>]  Run script or deploy Android APK"
    );
    println!("  llirc watch <input.llir> [--gui]                                    Auto-recompile & restart on edit");
    println!("  llirc <input.llir> -c [-o <output.c>] [--cap=<caps>]                Emit standalone POSIX/Win32 C code");
    println!("  llirc <module.llir> -c --library --target=android --header <module.h> -o <module.c>  Emit an ABI v1 module and C header");
    println!("  Capabilities (--cap): net,sqlite,gpu,sh,fs,ffi (or all, none)");
}
