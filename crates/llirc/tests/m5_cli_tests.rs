use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str, source: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("llirc-m5-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.llir"), source).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_llirc"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn explain_covers_diagnostic_codes_and_rejects_unknowns() {
    let f = Fixture::new("explain", "");
    for code in [
        "E_CAPABILITY",
        "E_IO",
        "E_SYNTAX",
        "E_TYPE",
        "E_UNBOUND",
        "E_ARITY",
        "E_NATIVE",
        "E_CODEGEN",
        "E_CLI",
    ] {
        assert!(success(f.run(&["explain", code])).starts_with(code));
    }
    assert!(!f.run(&["explain", "E_MISSING"]).status.success());
}

#[test]
fn inspect_counts_nested_imports_without_execution() {
    let f = Fixture::new(
        "inspect",
        r#"(Import "lib.llir") (Drop item) (FW "ran" "x")"#,
    );
    fs::write(
        f.0.join("lib.llir"),
        r#"(Set item (Shared (M "k" (V 1 2))))"#,
    )
    .unwrap();
    let report = success(f.run(&["inspect", "main.llir", "--memory", "--json"]));
    assert_eq!(
        report.trim(),
        r#"{"schema_version":1,"mode":"memory","static_counts":{"Drop":1,"M":1,"Shared":1,"V":1}}"#
    );
    assert!(success(f.run(&["inspect", "--ast", "main.llir"])).contains("Shared"));
    assert!(!f.0.join("ran").exists());
    assert!(!f
        .run(&["inspect", "--ast", "--memory", "main.llir"])
        .status
        .success());
}

#[test]
fn verify_links_without_running_and_honors_capabilities() {
    let f = Fixture::new("verify", r#"(FW "ran" "x") (Ret 0)"#);
    assert!(success(f.run(&["verify", "main.llir", "--json"])).contains(r#""status":"ok""#));
    assert!(!f.0.join("ran").exists());
    let out = f.run(&["verify", "main.llir", "--cap=none", "--json"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains(r#""status":"error""#));
}

#[test]
fn bench_counts_runs_isolates_stdout_and_propagates_failure() {
    let f = Fixture::new("bench", r#"(FA "runs" "x") (P "noise") (Ret 0)"#);
    for count in ["0", "10001", "two"] {
        assert!(!f
            .run(&["bench", "main.llir", "--iterations", count])
            .status
            .success());
    }
    let report = success(f.run(&["bench", "main.llir", "--iterations=2", "--json"]));
    assert_eq!(fs::read_to_string(f.0.join("runs")).unwrap(), "xx");
    assert!(report.contains(r#""iterations":2"#));
    assert!(report.contains(r#""samples_ns":["#));
    assert!(!report.contains("noise"));
    fs::write(f.0.join("main.llir"), "(Ret 7)").unwrap();
    let out = f.run(&["bench", "main.llir"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Run 1 failed"));
}
