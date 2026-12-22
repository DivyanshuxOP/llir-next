use super::{
    create_unique_run_path, json_escape, load_manifest, read_and_parse, sync_or_verify_lockfile,
    Capabilities, Compiler, OptLevel,
};
use llir_syntax::ast::{Expr, Opcode};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

pub(super) fn dispatch(command: &str, args: &[String]) -> Option<Result<(), String>> {
    Some(match command {
        "inspect" => inspect(args),
        "explain" => explain(args),
        "effects" => effects_cmd(args),
        "convert" => convert_cmd(args),
        "init" => init_cmd(args),
        "bench" | "verify" => native(command, args),
        _ => return None,
    })
}

fn init_cmd(args: &[String]) -> Result<(), String> {
    let usage = "Usage: llirc init --android [<dir>] [--llh] [--force]";
    let mut is_android = false;
    let mut use_llh = false;
    let mut force = false;
    let mut dir: Option<&str> = None;

    for arg in args {
        match arg.as_str() {
            "--android" => is_android = true,
            "--llh" => use_llh = true,
            "--force" => force = true,
            s if !s.starts_with('-') && dir.is_none() => dir = Some(s),
            _ => return Err(usage.into()),
        }
    }
    if !is_android {
        return Err(usage.into());
    }
    let root = Path::new(dir.unwrap_or("."));

    let mut files: Vec<(&str, String)> = vec![
        (
            ".gitignore",
            include_str!("../../../templates/android/.gitignore").to_string(),
        ),
        (
            "settings.gradle.kts",
            include_str!("../../../templates/android/settings.gradle.kts").to_string(),
        ),
        (
            "build.gradle.kts",
            include_str!("../../../templates/android/build.gradle.kts").to_string(),
        ),
        (
            "gradle.properties",
            include_str!("../../../templates/android/gradle.properties").to_string(),
        ),
        (
            "gradle/wrapper/gradle-wrapper.properties",
            include_str!("../../../templates/android/gradle/wrapper/gradle-wrapper.properties")
                .to_string(),
        ),
        (
            "app/src/main/AndroidManifest.xml",
            include_str!("../../../templates/android/app/src/main/AndroidManifest.xml").to_string(),
        ),
        (
            "app/src/main/java/dev/llir/template/MainActivity.java",
            include_str!(
                "../../../templates/android/app/src/main/java/dev/llir/template/MainActivity.java"
            )
            .to_string(),
        ),
        (
            "app/src/main/cpp/CMakeLists.txt",
            include_str!("../../../templates/android/app/src/main/cpp/CMakeLists.txt").to_string(),
        ),
        (
            "app/src/main/cpp/jni_bridge.c",
            include_str!("../../../templates/android/app/src/main/cpp/jni_bridge.c").to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_host.h",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_host.h")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_host.c",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_host.c")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_net.h",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_net.h")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_net.c",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_net.c")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_audio.h",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_audio.h")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_audio.c",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_audio.c")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_ui.h",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_ui.h")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_ui.c",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_ui.c")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_services.h",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_services.h")
                .to_string(),
        ),
        (
            "app/src/main/cpp/llir_android_services.c",
            include_str!("../../../templates/android/app/src/main/cpp/llir_android_services.c")
                .to_string(),
        ),
        (
            "app/proguard-rules.pro",
            include_str!("../../../templates/android/app/proguard-rules.pro").to_string(),
        ),
    ];

    let app_gradle = include_str!("../../../templates/android/app/build.gradle.kts");
    let mod_llir = include_str!("../../../templates/android/app/src/main/llir/module.llir");
    if use_llh {
        files.push((
            "app/build.gradle.kts",
            app_gradle.replace("src/main/llir/module.llir", "src/main/llir/module.llh"),
        ));
        let mod_llh = llir_syntax::convert::llir_to_llh(mod_llir)?;
        files.push(("app/src/main/llir/module.llh", mod_llh));
    } else {
        files.push(("app/build.gradle.kts", app_gradle.to_string()));
        files.push(("app/src/main/llir/module.llir", mod_llir.to_string()));
    }

    if !force {
        for (rel, _) in &files {
            let dest = root.join(rel);
            if dest.exists() {
                return Err(format!(
                    "Refusing to overwrite existing file {} (pass --force to overwrite)",
                    dest.display()
                ));
            }
        }
    }

    for (rel, content) in files {
        let dest = root.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
        }
        std::fs::write(&dest, content.as_bytes())
            .map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    }

    println!("Initialized LLIR Android project in {}", root.display());
    Ok(())
}

fn convert_cmd(args: &[String]) -> Result<(), String> {
    let usage =
        "Usage: llirc convert <input.llir|input.llh> --to <human|compact> (-o <output> | --stdout) [--force]";
    let mut input: Option<&str> = None;
    let mut to_mode: Option<&str> = None;
    let mut output: Option<&str> = None;
    let mut to_stdout = false;
    let mut force = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--to" => {
                i += 1;
                if i >= args.len() {
                    return Err(usage.into());
                }
                to_mode = Some(args[i].as_str());
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() {
                    return Err(usage.into());
                }
                output = Some(args[i].as_str());
            }
            "--stdout" => to_stdout = true,
            "--force" => force = true,
            s if !s.starts_with('-') && input.is_none() => input = Some(s),
            _ => return Err(usage.into()),
        }
        i += 1;
    }
    let (Some(in_str), Some(to)) = (input, to_mode) else {
        return Err(usage.into());
    };
    if output.is_some() == to_stdout {
        return Err(usage.into());
    }
    let in_path = Path::new(in_str);
    let out_path = output.map(Path::new);
    if let Some(op) = out_path {
        if op.exists() && !force {
            return Err(format!(
                "Refusing to overwrite existing file {} (pass --force to overwrite)",
                op.display()
            ));
        }
    }
    let src = std::fs::read_to_string(in_path)
        .map_err(|e| format!("Failed reading {}: {e}", in_path.display()))?;
    let in_is_llh = in_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("llh"))
        .unwrap_or(false);
    let converted = match to {
        "human" => {
            let llir = if in_is_llh {
                llir_syntax::convert::llh_to_llir(&src)?
            } else {
                src
            };
            let relocated = if let Some(op) = out_path {
                llir_syntax::convert::relocate_imports(&llir, in_path, op)?
            } else {
                llir
            };
            llir_syntax::convert::llir_to_llh(&relocated)?
        }
        "compact" => {
            let llir = if in_is_llh {
                llir_syntax::convert::llh_to_llir(&src)?
            } else {
                llir_syntax::formatter::format_source(&src)?
            };
            if let Some(op) = out_path {
                llir_syntax::convert::relocate_imports(&llir, in_path, op)?
            } else {
                llir
            }
        }
        _ => {
            return Err(format!(
                "Unsupported --to target '{to}'; use 'human' or 'compact'"
            ))
        }
    };
    if to_stdout {
        print!("{converted}");
        return Ok(());
    }
    let out_path = out_path.unwrap();
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
        }
    }
    let tmp_path = out_path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&tmp_path, converted.as_bytes())
        .map_err(|e| format!("Failed writing {}: {e}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, out_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("Failed committing {}: {e}", out_path.display())
    })?;
    println!("Converted {} -> {}", in_path.display(), out_path.display());
    Ok(())
}

fn explain(args: &[String]) -> Result<(), String> {
    let [code] = args else {
        return Err("Usage: llirc explain <error-code>".into());
    };
    let code = code.to_ascii_uppercase();
    let Some(hint) = llirc::diagnostic_next_action(&code) else {
        return Err(format!(
            "Unknown diagnostic code '{code}'. Use the code from llirc check --diagnostics=json."
        ));
    };
    println!("{code}: {hint}");
    Ok(())
}

fn inspect(args: &[String]) -> Result<(), String> {
    let usage =
        "Usage: llirc inspect --ast <input.llir> | llirc inspect --memory <input.llir> [--json] | llirc inspect --ownership <input.llir> [--json]";
    let mut mode = None;
    let mut file = None;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--ast" | "--memory" | "--ownership" if mode.is_none() => mode = Some(arg.as_str()),
            "--json" if !json => json = true,
            path if !path.starts_with('-') && file.is_none() => file = Some(path),
            _ => return Err(usage.into()),
        }
    }
    let (Some(mode), Some(file)) = (mode, file) else {
        return Err(usage.into());
    };
    if mode == "--ast" && json {
        return Err(usage.into());
    }
    let (program, spans) = read_and_parse(Path::new(file))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if mode == "--ownership" {
        let report = llirc::ownership::analyze_strbuf_ownership(&program, Some(&spans));
        if json {
            writeln!(out, "{}", report.to_json()).map_err(|e| e.to_string())?;
        } else {
            writeln!(
                out,
                "Ownership analysis (StrBuf, Mutex, Channel, FFI; advisory static pass, not a proof)"
            )
            .map_err(|e| e.to_string())?;
            if report.findings.is_empty() {
                writeln!(out, "No StrBuf ownership findings.").map_err(|e| e.to_string())?;
            } else {
                for f in &report.findings {
                    let loc = f
                        .line
                        .map(|l| format!("line {l}"))
                        .unwrap_or_else(|| "unknown line".into());
                    writeln!(
                        out,
                        "[{} / {}] {} ({}, {}, {}): {}\n  -> {}",
                        f.code,
                        f.certainty,
                        f.scope,
                        f.resource_id,
                        f.severity,
                        loc,
                        f.message,
                        f.next_action
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            if report.coverage_incomplete {
                writeln!(
                    out,
                    "Note: coverage_incomplete=true (loop iteration cap reached)"
                )
                .map_err(|e| e.to_string())?;
            }
        }
        return out.flush().map_err(|e| e.to_string());
    }
    if mode == "--ast" {
        for expr in program.exprs {
            writeln!(out, "{expr:?}").map_err(|e| e.to_string())?;
        }
    } else {
        let mut counts = BTreeMap::new();
        for expr in &program.exprs {
            count_memory(expr, &mut counts);
        }
        if json {
            let fields = counts
                .iter()
                .map(|(op, n)| format!(r#""{op}":{n}"#))
                .collect::<Vec<_>>()
                .join(",");
            let families = [
                ("strbuf", "SBNew", "SBFree"),
                ("ffi", "FFIOpen", "FFIClose"),
                ("mutex", "MutexNew", "MutexDrop"),
                ("channel", "ChanNew", "ChanDrop"),
            ];
            let balance_entries = families
                .iter()
                .filter_map(|(label, acq_key, rel_key)| {
                    let acq = counts.get(*acq_key).copied().unwrap_or(0);
                    let rel = counts.get(*rel_key).copied().unwrap_or(0);
                    (acq > 0 || rel > 0).then(|| {
                        format!(
                            r#""{label}":{{"acquires":{acq},"releases":{rel},"unbalanced":{}}}"#,
                            acq != rel
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join(",");
            if balance_entries.is_empty() {
                writeln!(
                    out,
                    r#"{{"schema_version":1,"mode":"memory","static_counts":{{{fields}}}}}"#
                )
                .map_err(|e| e.to_string())?;
            } else {
                writeln!(
                    out,
                    r#"{{"schema_version":1,"mode":"memory","static_counts":{{{fields}}},"handle_balance":{{{balance_entries}}},"note":"Static handle counts only; not an ownership proof."}}"#
                )
                .map_err(|e| e.to_string())?;
            }
        } else {
            writeln!(out, "Static memory operations (including imports)")
                .map_err(|e| e.to_string())?;
            for (op, n) in &counts {
                writeln!(out, "{op}: {n}").map_err(|e| e.to_string())?;
            }
            writeln!(out, "Handle balance (static only, not a proof):")
                .map_err(|e| e.to_string())?;
            for (label, acq_key, rel_key) in [
                ("strbuf", "SBNew", "SBFree"),
                ("ffi", "FFIOpen", "FFIClose"),
                ("mutex", "MutexNew", "MutexDrop"),
                ("channel", "ChanNew", "ChanDrop"),
            ] {
                let acq = counts.get(acq_key).copied().unwrap_or(0);
                let rel = counts.get(rel_key).copied().unwrap_or(0);
                if acq > 0 || rel > 0 {
                    let flag = if acq != rel { " [unbalanced]" } else { "" };
                    writeln!(out, "  {label}: {acq} acquire / {rel} release{flag}")
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    out.flush().map_err(|e| e.to_string())
}

fn count_memory(expr: &Expr, counts: &mut BTreeMap<String, usize>) {
    use Opcode::*;
    let Expr::List(items) = expr else { return };
    if let Some(Expr::Atom(op)) = items.first() {
        let name = match op {
            VecLit => Some("V".into()),
            MapLit => Some("M".into()),
            VecNew => Some("Vec".into()),
            MapNew => Some("Map".into()),
            Arr | New | Shared | Share | Weak | Upgrade | SharedGet | Drop | MutexNew
            | MutexDrop | ChanNew | ChanDrop | SBNew | SBFree | FFIOpen | FFIClose => {
                Some(format!("{op:?}"))
            }
            _ => None,
        };
        if let Some(name) = name {
            *counts.entry(name).or_default() += 1;
        }
    }
    for item in items {
        count_memory(item, counts);
    }
}

fn native(command: &str, args: &[String]) -> Result<(), String> {
    let json = args.iter().any(|s| s == "--json");
    native_inner(command, args, json).map_err(|message| {
        if json {
            format!(
                r#"{{"schema_version":1,"mode":"{command}","status":"error","message":"{}"}}"#,
                json_escape(&message)
            )
        } else {
            message
        }
    })
}

fn native_inner(command: &str, args: &[String], json: bool) -> Result<(), String> {
    let mut file = None;
    let mut caps = None;
    let mut iterations = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (key, inline) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
        let mut value = || {
            inline
                .or_else(|| args.next().map(String::as_str))
                .ok_or_else(|| format!("{key} requires a value"))
        };
        match key {
            "--json" if inline.is_none() => (),
            "--cap" if caps.is_none() => caps = Some(Capabilities::parse(value()?)?),
            "--iterations" if command == "bench" && iterations.is_none() => {
                iterations = Some(
                    value()?
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=10000).contains(n))
                        .ok_or("--iterations must be between 1 and 10000")?,
                );
            }
            _ if !arg.starts_with('-') && file.is_none() => file = Some(PathBuf::from(arg)),
            _ => return Err(format!("Unexpected argument '{arg}' for {command}")),
        }
    }
    let path = match file {
        Some(path) => path,
        None => {
            let path = Path::new("llir.toml");
            let manifest = load_manifest(path)?;
            sync_or_verify_lockfile(path, &manifest, true)?;
            if let (None, Some(spec)) = (&caps, manifest.cap) {
                caps = Some(Capabilities::parse(&spec)?);
            }
            manifest.entry
        }
    };
    let (program, spans) = read_and_parse(&path)?;
    let (binary, _guard) = create_unique_run_path().map_err(|e| e.to_string())?;
    Compiler::compile_to_binary_with_caps(
        &program,
        Some(&spans),
        &binary,
        OptLevel::Release,
        false,
        caps.unwrap_or_else(Capabilities::all),
    )
    .map_err(|e| e.to_string())?;
    if command == "verify" {
        if json {
            println!(
                r#"{{"schema_version":1,"mode":"verify","status":"ok","file":"{}"}}"#,
                json_escape(&path.display().to_string())
            );
        } else {
            println!("Verified {} (compiled and linked)", path.display());
        }
        return Ok(());
    }
    let iterations = iterations.unwrap_or(5);
    let mut samples = Vec::with_capacity(iterations);
    let mut child = Command::new(binary);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for i in 1..=iterations {
        let start = Instant::now();
        let status = child.status().map_err(|e| format!("Run {i} failed: {e}"))?;
        samples.push(start.elapsed().as_nanos());
        if !status.success() {
            return Err(format!("Run {i} failed: {status}"));
        }
    }
    let min = samples.iter().min().unwrap();
    let max = samples.iter().max().unwrap();
    let mean = samples.iter().sum::<u128>() / iterations as u128;
    if json {
        println!(
            r#"{{"schema_version":1,"mode":"bench","status":"ok","iterations":{iterations},"min_ns":{min},"mean_ns":{mean},"max_ns":{max},"samples_ns":{samples:?}}}"#
        );
    } else {
        println!(
            "{}: {iterations} process runs, min {min} ns, mean {mean} ns, max {max} ns",
            path.display()
        );
    }
    Ok(())
}

fn effects_cmd(args: &[String]) -> Result<(), String> {
    if args.len() != 1 || args[0].starts_with('-') {
        return Err("Usage: llirc effects <input.llir|input.llh>".to_string());
    }
    let path = Path::new(&args[0]);
    let (program, _spans) = read_and_parse(path)?;
    effects_report_for_program(&path.to_string_lossy(), &program)
}

fn collect_expr_effects(
    expr: &Expr,
    caps: &mut std::collections::BTreeSet<String>,
    callees: &mut std::collections::BTreeSet<String>,
    unknown: &mut std::collections::BTreeSet<String>,
) {
    match expr {
        Expr::Atom(op) => {
            if let Some(c) = Compiler::opcode_required_cap(op) {
                caps.insert(c.to_string());
            }
            match op {
                Opcode::Exec
                | Opcode::Sh
                | Opcode::FFIOpen
                | Opcode::FFISym
                | Opcode::FFICall0
                | Opcode::FFICall1
                | Opcode::FFICall2
                | Opcode::FFIClose => {
                    unknown.insert(format!("{op:?}"));
                }
                _ => {}
            }
        }
        Expr::List(items) => {
            if let (Some(Expr::Atom(Opcode::Call)), Some(Expr::Ident(callee))) =
                (items.first(), items.get(1))
            {
                callees.insert(callee.clone());
            }
            for item in items {
                collect_expr_effects(item, caps, callees, unknown);
            }
        }
        Expr::Ident(_) => {}
    }
}

fn fmt_str_set(set: &std::collections::BTreeSet<String>) -> String {
    let items: Vec<String> = set
        .iter()
        .map(|s| format!("\"{}\"", json_escape(s)))
        .collect();
    format!("[{}]", items.join(","))
}

#[allow(clippy::too_many_arguments)]
fn format_effects_json_report(
    file: &str,
    top_caps: &std::collections::BTreeSet<String>,
    top_callees: &std::collections::BTreeSet<String>,
    top_unknown: &std::collections::BTreeSet<String>,
    fn_names: &[String],
    trans_caps: &BTreeMap<String, std::collections::BTreeSet<String>>,
    direct_caps: &BTreeMap<String, std::collections::BTreeSet<String>>,
    callees: &BTreeMap<String, std::collections::BTreeSet<String>>,
    unknown_edges: &BTreeMap<String, std::collections::BTreeSet<String>>,
) -> String {
    let mut fn_entries = Vec::new();
    for name in fn_names {
        let dc = &direct_caps[name];
        let tc = &trans_caps[name];
        let cl = &callees[name];
        let un = &unknown_edges[name];
        fn_entries.push(format!(
            "\"{}\":{{\"direct_caps\":{},\"transitive_caps\":{},\"callees\":{},\"unknown_native_edges\":{}}}",
            json_escape(name),
            fmt_str_set(dc),
            fmt_str_set(tc),
            fmt_str_set(cl),
            fmt_str_set(un),
        ));
    }
    let mut top_trans = top_caps.clone();
    for c in top_callees {
        if let Some(tc) = trans_caps.get(c) {
            top_trans.extend(tc.iter().cloned());
        }
    }
    format!(
        "{{\"schema_version\":1,\"file\":\"{}\",\"note\":\"Static effect report only; never grants capabilities and is not a formal proof.\",\"top_level\":{{\"direct_caps\":{},\"transitive_caps\":{},\"callees\":{},\"unknown_native_edges\":{}}},\"functions\":{{{}}}}}",
        json_escape(file),
        fmt_str_set(top_caps),
        fmt_str_set(&top_trans),
        fmt_str_set(top_callees),
        fmt_str_set(top_unknown),
        fn_entries.join(","),
    )
}

fn effects_report_for_program(
    path_str: &str,
    program: &llir_syntax::ast::Program,
) -> Result<(), String> {
    let mut direct_top = std::collections::BTreeSet::new();
    let mut top_callees = std::collections::BTreeSet::new();
    let mut top_unknown = std::collections::BTreeSet::new();
    let mut direct_caps: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    let mut callees: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    let mut unknown_edges: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();

    for expr in &program.exprs {
        if let Expr::List(items) = expr {
            if let (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(fname))) =
                (items.first(), items.get(1))
            {
                let mut fc = std::collections::BTreeSet::new();
                let mut fcl = std::collections::BTreeSet::new();
                let mut fun = std::collections::BTreeSet::new();
                for item in items.iter().skip(3) {
                    collect_expr_effects(item, &mut fc, &mut fcl, &mut fun);
                }
                direct_caps.insert(fname.clone(), fc);
                callees.insert(fname.clone(), fcl);
                unknown_edges.insert(fname.clone(), fun);
                continue;
            }
        }
        collect_expr_effects(expr, &mut direct_top, &mut top_callees, &mut top_unknown);
    }

    let fn_names: Vec<String> = direct_caps.keys().cloned().collect();
    let mut trans_caps = direct_caps.clone();
    let mut changed = true;
    while changed {
        changed = false;
        for name in &fn_names {
            let mut next = trans_caps[name].clone();
            for c in &callees[name] {
                if let Some(cc) = trans_caps.get(c) {
                    next.extend(cc.iter().cloned());
                }
            }
            if next.len() > trans_caps[name].len() {
                trans_caps.insert(name.clone(), next);
                changed = true;
            }
        }
    }
    let out = format_effects_json_report(
        path_str,
        &direct_top,
        &top_callees,
        &top_unknown,
        &fn_names,
        &trans_caps,
        &direct_caps,
        &callees,
        &unknown_edges,
    );
    println!("{out}");
    Ok(())
}
