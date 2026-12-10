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
        "bench" | "verify" => native(command, args),
        _ => return None,
    })
}

fn explain(args: &[String]) -> Result<(), String> {
    let [code] = args else {
        return Err("Usage: llirc explain <error-code>".into());
    };
    let code = code.to_ascii_uppercase();
    let hint = match code.as_str() {
        "E_SYNTAX" => "Parsing failed. Check parentheses, string escapes and imported files at the reported location.",
        "E_TYPE" => "Types are incompatible. Check the original binding and argument types. Use (Str value) to convert a number to text.",
        "E_ARITY" => "An operation received the wrong number of arguments. Compare the call with its signature, for example (Len text).",
        "E_UNBOUND" => "A name could not be resolved. Check spelling, scope and imports, and bind variables with Set before reading them.",
        "E_CAPABILITY" => "An operation requires a disabled capability. Review the manifest and --cap settings. Enable only the permissions the program needs.",
        "E_IO" => "File access failed. Check the path, permissions, output directory and 16 MiB source limit.",
        "E_NATIVE" => "Native compilation or linking failed. Check the C compiler and required libraries. Run llirc check to isolate source errors.",
        "E_CODEGEN" => "The compiler could not lower the program. Inspect the reported expression with llirc inspect --ast and reduce it to a minimal example.",
        "E_CLI" => "The command or its options are incompatible. Run llirc --help to check supported combinations.",
        _ => return Err(format!("Unknown diagnostic code '{code}'. Use the code from llirc check --diagnostics=json.")),
    };
    println!("{code}: {hint}");
    Ok(())
}

fn inspect(args: &[String]) -> Result<(), String> {
    let usage =
        "Usage: llirc inspect --ast <input.llir> | llirc inspect --memory <input.llir> [--json]";
    let mut mode = None;
    let mut file = None;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--ast" | "--memory" if mode.is_none() => mode = Some(arg.as_str()),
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
    let (program, _) = read_and_parse(Path::new(file))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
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
            writeln!(
                out,
                r#"{{"schema_version":1,"mode":"memory","static_counts":{{{fields}}}}}"#
            )
            .map_err(|e| e.to_string())?;
        } else {
            writeln!(out, "Static memory operations (including imports)")
                .map_err(|e| e.to_string())?;
            for (op, n) in counts {
                writeln!(out, "{op}: {n}").map_err(|e| e.to_string())?;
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
            | MutexDrop | ChanNew | ChanDrop => Some(format!("{op:?}")),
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
