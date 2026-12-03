use std::env;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{exit, Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use llir_syntax::parser::{parse_file_with_spans, SpanNode};
use llirc::codegen::{Capabilities, Compiler, OptLevel};

const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
static RUN_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempRunGuard {
    path: PathBuf,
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

fn main() {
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

    let mut input_file: Option<PathBuf> = None;
    let mut output_file: Option<PathBuf> = None;
    let mut run_mode = false;
    let mut watch_mode = false;
    let mut emit_c = false;
    let mut fast_mode = false;
    let mut gui_mode = false;
    let mut caps = Capabilities::all();
    let mut fs_root: Option<String> = None;

    let mut i = 1;
    if args.len() > 1 && args[1] == "run" {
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
                        Ok(c) => caps = c,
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
                    Ok(c) => caps = c,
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
            "--fast" | "-O0" => {
                fast_mode = true;
            }
            "--gui" => {
                gui_mode = true;
            }
            arg if !arg.starts_with('-') => {
                if input_file.is_none() {
                    input_file = Some(PathBuf::from(arg));
                }
            }
            unknown => {
                eprintln!("Warning: ignoring unknown argument '{}'", unknown);
            }
        }
        i += 1;
    }
    caps.fs_root = fs_root;

    let input_path = match input_file {
        Some(p) => p,
        None => {
            eprintln!("Error: No input file specified");
            print_usage();
            exit(1);
        }
    };

    if watch_mode {
        watch_and_run(&input_path, gui_mode);
        return;
    }

    let (program, spans) = match read_and_parse(&input_path) {
        Ok(res) => res,
        Err(msg) => {
            eprintln!("{}", msg);
            exit(1);
        }
    };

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
        match Compiler::emit_native_c_with_caps(&program, Some(&spans), caps) {
            Ok(c_code) => {
                if let Err(e) = fs::write(&out_path, c_code) {
                    eprintln!("Error writing C output {}: {}", out_path.display(), e);
                    exit(1);
                }
                println!("Successfully emitted C code -> {}", out_path.display());
                return;
            }
            Err(e) => {
                eprintln!("Compilation Error: {}", e);
                exit(1);
            }
        }
    }

    let opt = if run_mode || fast_mode {
        OptLevel::FastCompile
    } else {
        OptLevel::Release
    };
    if let Err(e) = Compiler::compile_to_binary_with_caps(
        &program,
        Some(&spans),
        &out_path,
        opt,
        gui_mode,
        caps,
    ) {
        eprintln!("Compilation Error: {}", e);
        exit(1);
    }

    if run_mode {
        let status = Command::new(&out_path).status();
        drop(_run_guard);
        match status {
            Ok(s) => {
                if let Some(code) = s.code() {
                    exit(code);
                }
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

fn build_temp_watch_binary(
    input_path: &Path,
    gui_mode: bool,
) -> Result<(PathBuf, TempRunGuard, u128), String> {
    let t0 = Instant::now();
    let (program, spans) = read_and_parse(input_path)?;
    let (bin_path, guard) = create_unique_run_path()
        .map_err(|e| format!("Error creating temporary run path: {}", e))?;
    Compiler::compile_to_binary_spanned(
        &program,
        Some(&spans),
        &bin_path,
        OptLevel::FastCompile,
        gui_mode,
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

fn watch_and_run(input_path: &Path, gui_mode: bool) {
    println!("[watch] watching {} (Ctrl-C to stop)", input_path.display());
    let mut last_mtime = file_mtime(input_path);
    let mut active_child: Option<Child> = None;
    let mut active_guard: Option<TempRunGuard> = None;
    let mut reported_exit = false;

    match build_temp_watch_binary(input_path, gui_mode) {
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
            match build_temp_watch_binary(input_path, gui_mode) {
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

fn print_usage() {
    println!("LLIR Toolchain (llirc) v{}", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  llirc <input.llir> [-o <output>] [--fast] [--gui] [--cap=<caps>]  Compile to native binary");
    println!(
        "  llirc run <input.llir> [--fast] [--cap=<caps>]                      Run script directly"
    );
    println!("  llirc watch <input.llir> [--gui]                                    Auto-recompile & restart on edit");
    println!("  llirc <input.llir> -c [-o <output.c>] [--cap=<caps>]                Emit standalone POSIX/Win32 C code");
    println!("  Capabilities (--cap): net,sqlite,gpu,sh,fs (or all, none)");
}
